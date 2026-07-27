//! Read-replica routing (Task D.3).

use crate::distributed::cluster::NodeId;
use crate::distributed::raft::{RaftNode, RaftRole};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryKind {
    Read,
    Write,
}

/// Classify SQL as read vs write for replica routing.
pub fn classify_sql(sql: &str) -> QueryKind {
    let trimmed = sql.trim_start();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("select")
        || lower.starts_with("explain")
        || lower.starts_with("show")
        || lower.starts_with("describe")
        || lower.starts_with("find ")
    {
        QueryKind::Read
    } else {
        QueryKind::Write
    }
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

    /// Honor an explicit preferred node when it is alive; otherwise fall back.
    pub fn pick_with_preference(
        &mut self,
        kind: QueryKind,
        nodes: &[RaftNode],
        preferred: Option<NodeId>,
    ) -> Option<NodeId> {
        if let Some(pref) = preferred {
            if let Some(node) = nodes.iter().find(|n| n.id == pref && n.alive) {
                // Writes still require leader.
                if kind == QueryKind::Write && node.role != RaftRole::Leader {
                    return self.pick_node(kind, nodes);
                }
                return Some(pref);
            }
        }
        self.pick_node(kind, nodes)
    }
}

/// Parse `X-BrainDB-Preferred-Node` / `preferred_node` header value.
pub fn parse_preferred_node(raw: Option<&str>) -> Option<NodeId> {
    raw.and_then(|s| s.trim().parse::<NodeId>().ok())
}

/// Eventual-consistency check: follower has caught up to at least `index`.
pub fn follower_caught_up(nodes: &[RaftNode], follower_id: NodeId, index: u64) -> bool {
    nodes
        .iter()
        .find(|n| n.id == follower_id)
        .map(|n| n.alive && n.commit_index >= index)
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::distributed::cluster::ClusterConfig;
    use crate::distributed::raft::{find_leader, step_cluster, RaftNode};
    use crate::distributed::transport::InMemoryBus;
    use std::thread;
    use std::time::{Duration, Instant};

    #[test]
    fn classify_select_is_read() {
        assert_eq!(classify_sql("SELECT * FROM t"), QueryKind::Read);
        assert_eq!(classify_sql("insert into t values (1)"), QueryKind::Write);
    }

    #[test]
    fn router_sends_writes_to_leader_reads_to_follower() {
        let configs = ClusterConfig::three_node_local(21000);
        let ids: Vec<_> = configs.iter().map(|c| c.node_id).collect();
        let bus = InMemoryBus::new(&ids);
        let mut nodes: Vec<_> = configs.iter().map(RaftNode::new).collect();
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            step_cluster(&mut nodes, &bus);
            if find_leader(&nodes).is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let leader = find_leader(&nodes).unwrap();
        let mut router = QueryRouter::new();
        assert_eq!(router.pick_node(QueryKind::Write, &nodes), Some(leader));
        let read_target = router.pick_node(QueryKind::Read, &nodes).unwrap();
        assert_ne!(read_target, leader);
    }
}
