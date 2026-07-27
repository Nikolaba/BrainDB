use std::io::{self, Read, Write};
use std::net::TcpStream as StdTcpStream;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::database::state::Database;
use crate::distributed::cluster::NodeId;
use crate::distributed::raft::RaftNode;
use crate::distributed::transport::{InMemoryBus, RaftRpc};

pub const SNAPSHOT_CHUNK_SIZE: usize = 64 * 1024;
const BINARY_MAGIC: &[u8; 8] = b"BRAINMDB";

/// One chunk of a binary snapshot stream (InstallSnapshot RPC).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallSnapshotChunk {
    pub term: u64,
    pub leader_id: NodeId,
    pub last_included_index: u64,
    pub last_included_term: u64,
    pub offset: u64,
    pub data: Vec<u8>,
    pub done: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallSnapshotAck {
    pub term: u64,
    pub from: NodeId,
    pub offset: u64,
    pub success: bool,
}

/// Reassembles InstallSnapshot chunks into a full binary snapshot.
#[derive(Debug, Default)]
pub struct SnapshotReceiver {
    pub buffer: Vec<u8>,
    pub last_included_index: u64,
    pub last_included_term: u64,
    pub expected_offset: u64,
}

impl SnapshotReceiver {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn accept(&mut self, chunk: &InstallSnapshotChunk) -> Result<bool, String> {
        if chunk.offset != self.expected_offset {
            return Err(format!(
                "snapshot offset mismatch: expected {}, got {}",
                self.expected_offset, chunk.offset
            ));
        }
        if chunk.offset == 0 {
            self.buffer.clear();
            self.last_included_index = chunk.last_included_index;
            self.last_included_term = chunk.last_included_term;
        }
        self.buffer.extend_from_slice(&chunk.data);
        self.expected_offset += chunk.data.len() as u64;
        Ok(chunk.done)
    }

    pub fn into_database(self) -> io::Result<Database> {
        decode_snapshot_bytes(&self.buffer)
    }
}

/// Encode a Database the same way as `.mdb` files (magic + zstd(bincode)).
pub fn encode_database_snapshot(db: &Database) -> io::Result<Vec<u8>> {
    let encoded =
        bincode::serialize(db).map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;
    let compressed = zstd::encode_all(&encoded[..], 3)
        .map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;
    let mut out = Vec::with_capacity(8 + compressed.len());
    out.extend_from_slice(BINARY_MAGIC);
    out.extend_from_slice(&compressed);
    Ok(out)
}

pub fn decode_snapshot_bytes(bytes: &[u8]) -> io::Result<Database> {
    if bytes.len() < 8 || &bytes[..8] != BINARY_MAGIC {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid snapshot magic",
        ));
    }
    let encoded = zstd::decode_all(&bytes[8..])
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let mut db: Database = bincode::deserialize(&encoded)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    db.rebuild_runtime_indexes();
    Ok(db)
}

pub fn chunk_snapshot(
    bytes: &[u8],
    term: u64,
    leader_id: NodeId,
    last_included_index: u64,
    last_included_term: u64,
) -> Vec<InstallSnapshotChunk> {
    let mut chunks = Vec::new();
    let mut offset = 0u64;
    if bytes.is_empty() {
        chunks.push(InstallSnapshotChunk {
            term,
            leader_id,
            last_included_index,
            last_included_term,
            offset: 0,
            data: Vec::new(),
            done: true,
        });
        return chunks;
    }
    for piece in bytes.chunks(SNAPSHOT_CHUNK_SIZE) {
        offset += piece.len() as u64;
        let done = offset as usize >= bytes.len();
        chunks.push(InstallSnapshotChunk {
            term,
            leader_id,
            last_included_index,
            last_included_term,
            offset: offset - piece.len() as u64,
            data: piece.to_vec(),
            done,
        });
    }
    chunks
}

/// Stream snapshot from leader to a follower over the in-memory Raft bus.
pub fn transfer_snapshot_in_memory(
    leader: &RaftNode,
    follower_id: NodeId,
    db: &Database,
    bus: &InMemoryBus,
    receivers: &mut std::collections::HashMap<NodeId, SnapshotReceiver>,
) -> Result<Database, String> {
    let bytes = encode_database_snapshot(db).map_err(|e| e.to_string())?;
    let last_index = leader.last_log_index();
    let last_term = leader.last_log_term();
    let chunks = chunk_snapshot(
        &bytes,
        leader.current_term,
        leader.id,
        last_index,
        last_term,
    );

    let receiver = receivers.entry(follower_id).or_default();
    *receiver = SnapshotReceiver::new();

    for chunk in chunks {
        bus.send(leader.id, follower_id, RaftRpc::InstallSnapshot(chunk.clone()));
        // Deliver immediately for deterministic tests.
        let done = receiver.accept(&chunk)?;
        bus.send(
            follower_id,
            leader.id,
            RaftRpc::InstallSnapshotAck(InstallSnapshotAck {
                term: leader.current_term,
                from: follower_id,
                offset: chunk.offset + chunk.data.len() as u64,
                success: true,
            }),
        );
        if done {
            break;
        }
    }

    let finished = std::mem::take(receiver);
    finished.into_database().map_err(|e| e.to_string())
}

/// Apply a transferred snapshot onto a Raft follower (truncate log prefix).
pub fn install_snapshot_on_raft(node: &mut RaftNode, last_index: u64, last_term: u64) {
    node.log.retain(|e| e.index > last_index);
    if last_index > 0 && !node.log.iter().any(|e| e.index == last_index) {
        // Snapshot covers up to last_index; commit/apply catch up.
    }
    node.commit_index = node.commit_index.max(last_index);
    node.last_applied = node.last_applied.max(last_index);
    let _ = last_term;
}

/// Blocking TCP helper: write length-prefixed chunks.
pub fn send_snapshot_over_tcp(stream: &mut StdTcpStream, bytes: &[u8]) -> io::Result<()> {
    for chunk in bytes.chunks(SNAPSHOT_CHUNK_SIZE) {
        let len = chunk.len() as u32;
        stream.write_all(&len.to_be_bytes())?;
        stream.write_all(chunk)?;
    }
    stream.write_all(&0u32.to_be_bytes())?; // EOF marker
    stream.flush()?;
    Ok(())
}

pub fn recv_snapshot_over_tcp(stream: &mut StdTcpStream) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let mut len_buf = [0u8; 4];
        stream.read_exact(&mut len_buf)?;
        let len = u32::from_be_bytes(len_buf) as usize;
        if len == 0 {
            break;
        }
        let mut chunk = vec![0u8; len];
        stream.read_exact(&mut chunk)?;
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

/// Async TCP variant used by cluster runtime.
pub async fn send_snapshot_over_tokio(stream: &mut TcpStream, bytes: &[u8]) -> io::Result<()> {
    for chunk in bytes.chunks(SNAPSHOT_CHUNK_SIZE) {
        let len = chunk.len() as u32;
        stream.write_all(&len.to_be_bytes()).await?;
        stream.write_all(chunk).await?;
    }
    stream.write_all(&0u32.to_be_bytes()).await?;
    stream.flush().await?;
    Ok(())
}

pub async fn recv_snapshot_over_tokio(stream: &mut TcpStream) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let mut len_buf = [0u8; 4];
        stream.read_exact(&mut len_buf).await?;
        let len = u32::from_be_bytes(len_buf) as usize;
        if len == 0 {
            break;
        }
        let mut chunk = vec![0u8; len];
        stream.read_exact(&mut chunk).await?;
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::value::DataType;
    use crate::database::state::Database;
    use crate::distributed::cluster::ClusterConfig;
    use crate::distributed::raft::RaftNode;
    use crate::table::model::{Column, TableSchema};

    fn sample_db() -> Database {
        let mut db = Database::new("snap".into());
        db.create_table_no_wal(
            "demo.users".into(),
            TableSchema {
                name: "demo.users".into(),
                columns: vec![
                    Column {
                        name: "id".into(),
                        data_type: DataType::Int,
                        is_primary_key: true,
                    },
                    Column {
                        name: "name".into(),
                        data_type: DataType::Varchar(50),
                        is_primary_key: false,
                    },
                ],
            },
        )
        .unwrap();
        db.insert_row_no_wal("demo.users", vec!["1".into(), "Ada".into()])
            .unwrap();
        db.insert_row_no_wal("demo.users", vec!["2".into(), "Bob".into()])
            .unwrap();
        db
    }

    #[test]
    fn roundtrip_encode_decode() {
        let db = sample_db();
        let bytes = encode_database_snapshot(&db).unwrap();
        let restored = decode_snapshot_bytes(&bytes).unwrap();
        assert_eq!(restored.tables["demo.users"].rows.len(), 2);
    }

    #[test]
    fn transfer_to_new_node_matches() {
        let configs = ClusterConfig::three_node_local(20000);
        let leader_cfg = &configs[0];
        let mut leader = RaftNode::new(leader_cfg);
        leader.role = crate::distributed::raft::RaftRole::Leader;
        leader.current_term = 1;
        leader.propose(b"noop".to_vec()).unwrap();

        let ids: Vec<_> = configs.iter().map(|c| c.node_id).collect();
        let bus = InMemoryBus::new(&ids);
        let mut receivers = std::collections::HashMap::new();
        let db = sample_db();
        let restored =
            transfer_snapshot_in_memory(&leader, 3, &db, &bus, &mut receivers).unwrap();
        assert_eq!(
            restored.get_table("demo.users").unwrap().rows.len(),
            db.get_table("demo.users").unwrap().rows.len()
        );
        assert_eq!(
            restored.get_table("demo.users").unwrap().rows[0].values,
            db.get_table("demo.users").unwrap().rows[0].values
        );
    }
}
