use serde::{Deserialize, Serialize};

use crate::distributed::cluster::NodeId;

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

/// Placeholder — fully implemented in Task D.2.
pub struct SnapshotTransfer;
