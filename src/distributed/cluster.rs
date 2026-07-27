use serde::{Deserialize, Serialize};

pub type NodeId = u64;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PeerAddress {
    pub id: NodeId,
    pub host: String,
    pub raft_port: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClusterConfig {
    pub node_id: NodeId,
    pub peers: Vec<PeerAddress>,
    /// Election timeout range in milliseconds (randomized).
    pub election_timeout_ms: (u64, u64),
    /// Leader heartbeat interval in milliseconds.
    pub heartbeat_interval_ms: u64,
    /// Number of shards for hash routing (1 = no sharding).
    pub num_shards: u64,
    /// Shard id owned by this node (0..num_shards).
    pub shard_id: u64,
}

impl Default for ClusterConfig {
    fn default() -> Self {
        Self {
            node_id: 1,
            peers: vec![PeerAddress {
                id: 1,
                host: "127.0.0.1".into(),
                raft_port: 17001,
            }],
            election_timeout_ms: (150, 300),
            heartbeat_interval_ms: 50,
            num_shards: 1,
            shard_id: 0,
        }
    }
}

impl ClusterConfig {
    pub fn peer_ids(&self) -> Vec<NodeId> {
        self.peers.iter().map(|p| p.id).collect()
    }

    pub fn majority(&self) -> usize {
        self.peers.len() / 2 + 1
    }

    pub fn three_node_local(base_port: u16) -> Vec<ClusterConfig> {
        let peers = vec![
            PeerAddress {
                id: 1,
                host: "127.0.0.1".into(),
                raft_port: base_port,
            },
            PeerAddress {
                id: 2,
                host: "127.0.0.1".into(),
                raft_port: base_port + 1,
            },
            PeerAddress {
                id: 3,
                host: "127.0.0.1".into(),
                raft_port: base_port + 2,
            },
        ];
        (1..=3)
            .map(|id| ClusterConfig {
                node_id: id,
                peers: peers.clone(),
                election_timeout_ms: (80, 160),
                heartbeat_interval_ms: 30,
                num_shards: 1,
                shard_id: 0,
            })
            .collect()
    }
}
