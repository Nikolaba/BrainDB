//! Read-replica routing (Task D.3).

use crate::distributed::cluster::NodeId;
use crate::distributed::raft::{RaftNode, RaftRole};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryKind {
    Read,
    Write,
}

/// Routes writes to the Raft leader and reads to followers (round-robin).
#[derive(Debug, Default)]
pub struct QueryRouter {
    rr: usize,
}

impl QueryRouter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn pick_node(&mut self, kind: QueryKind, nodes: &[RaftNode]) -> Option<NodeId> {
        match kind {
            QueryKind::Write => nodes
                .iter()
                .find(|n| n.alive && n.role == RaftRole::Leader)
                .map(|n| n.id),
            QueryKind::Read => {
                let followers: Vec<_> = nodes
                    .iter()
                    .filter(|n| n.alive && n.role == RaftRole::Follower)
                    .collect();
                if followers.is_empty() {
                    return nodes
                        .iter()
                        .find(|n| n.alive && n.role == RaftRole::Leader)
                        .map(|n| n.id);
                }
                let idx = self.rr % followers.len();
                self.rr = self.rr.wrapping_add(1);
                Some(followers[idx].id)
            }
        }
    }
}
