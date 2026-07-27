use serde::{Deserialize, Serialize};

use crate::distributed::cluster::NodeId;
use crate::distributed::raft::{AppendEntriesRequest, AppendEntriesResponse, RequestVoteRequest, RequestVoteResponse};
use crate::distributed::snapshot_transfer::{InstallSnapshotChunk, InstallSnapshotAck};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum RaftRpc {
    AppendEntries(AppendEntriesRequest),
    AppendEntriesReply(AppendEntriesResponse),
    RequestVote(RequestVoteRequest),
    RequestVoteReply(RequestVoteResponse),
    InstallSnapshot(InstallSnapshotChunk),
    InstallSnapshotAck(InstallSnapshotAck),
    HeartbeatPing { from: NodeId, term: u64 },
    HeartbeatPong { from: NodeId, term: u64, role: String },
}

/// In-process message bus for multi-node tests (no real TCP needed).
#[derive(Default)]
pub struct InMemoryBus {
    /// Mailboxes: node_id → inbox
    inboxes: std::sync::Mutex<std::collections::HashMap<NodeId, Vec<(NodeId, RaftRpc)>>>,
}

impl InMemoryBus {
    pub fn new(node_ids: &[NodeId]) -> Self {
        let mut inboxes = std::collections::HashMap::new();
        for id in node_ids {
            inboxes.insert(*id, Vec::new());
        }
        Self {
            inboxes: std::sync::Mutex::new(inboxes),
        }
    }

    pub fn send(&self, from: NodeId, to: NodeId, msg: RaftRpc) {
        let mut guard = self.inboxes.lock().unwrap();
        if let Some(inbox) = guard.get_mut(&to) {
            inbox.push((from, msg));
        }
    }

    pub fn drain(&self, node: NodeId) -> Vec<(NodeId, RaftRpc)> {
        let mut guard = self.inboxes.lock().unwrap();
        guard.get_mut(&node).map(std::mem::take).unwrap_or_default()
    }

    pub fn broadcast(&self, from: NodeId, peers: &[NodeId], msg: RaftRpc) {
        for peer in peers {
            if *peer != from {
                self.send(from, *peer, msg.clone());
            }
        }
    }
}
