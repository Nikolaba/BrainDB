//! Cluster health / heartbeat (Task D.5).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::distributed::cluster::NodeId;
use crate::distributed::raft::RaftRole;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum NodeHealthStatus {
    Up,
    Down,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeHealth {
    pub id: NodeId,
    pub status: NodeHealthStatus,
    pub role: String,
    pub term: u64,
    pub commit_index: u64,
    pub last_seen_ms_ago: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClusterHealth {
    pub nodes: Vec<NodeHealth>,
    pub leader_id: Option<NodeId>,
    pub healthy_majority: bool,
}

#[derive(Debug)]
pub struct HealthMonitor {
    last_seen: HashMap<NodeId, Instant>,
    pub heartbeat_interval: Duration,
    pub down_after: Duration,
}

impl HealthMonitor {
    pub fn new() -> Self {
        Self {
            last_seen: HashMap::new(),
            heartbeat_interval: Duration::from_secs(5),
            down_after: Duration::from_secs(15),
        }
    }

    pub fn mark_seen(&mut self, id: NodeId) {
        self.last_seen.insert(id, Instant::now());
    }

    pub fn snapshot(
        &self,
        nodes: &[(NodeId, bool, RaftRole, u64, u64)],
    ) -> ClusterHealth {
        let now = Instant::now();
        let mut out = Vec::new();
        let mut leader_id = None;
        for (id, alive, role, term, commit) in nodes {
            let last = self.last_seen.get(id).copied();
            let status = if !alive {
                NodeHealthStatus::Down
            } else if let Some(ts) = last {
                if now.duration_since(ts) > self.down_after {
                    NodeHealthStatus::Down
                } else {
                    NodeHealthStatus::Up
                }
            } else {
                NodeHealthStatus::Unknown
            };
            if *role == RaftRole::Leader && *alive {
                leader_id = Some(*id);
            }
            out.push(NodeHealth {
                id: *id,
                status,
                role: format!("{role:?}"),
                term: *term,
                commit_index: *commit,
                last_seen_ms_ago: last
                    .map(|t| now.duration_since(t).as_millis() as u64)
                    .unwrap_or(u64::MAX),
            });
        }
        let up = out
            .iter()
            .filter(|n| n.status == NodeHealthStatus::Up)
            .count();
        let majority = nodes.len() / 2 + 1;
        ClusterHealth {
            nodes: out,
            leader_id,
            healthy_majority: up >= majority,
        }
    }
}

impl Default for HealthMonitor {
    fn default() -> Self {
        Self::new()
    }
}
