//! Cluster health / heartbeat (Task D.5).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::distributed::cluster::{ClusterConfig, NodeId};
use crate::distributed::raft::{find_leader, step_cluster, RaftNode, RaftRole};
use crate::distributed::transport::{InMemoryBus, RaftRpc};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum NodeHealthStatus {
    Up,
    Down,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct NodeHealth {
    pub id: NodeId,
    pub status: NodeHealthStatus,
    pub role: String,
    pub term: u64,
    pub commit_index: u64,
    pub last_seen_ms_ago: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ClusterHealth {
    pub nodes: Vec<NodeHealth>,
    pub leader_id: Option<NodeId>,
    pub healthy_majority: bool,
    pub heartbeat_interval_secs: u64,
}

/// Shared runtime view for `/api/health` (single-process cluster MVP).
pub struct ClusterRuntime {
    pub config: ClusterConfig,
    pub nodes: Vec<RaftNode>,
    pub bus: InMemoryBus,
    pub monitor: HealthMonitor,
}

impl ClusterRuntime {
    pub fn single_node(node_id: NodeId) -> Self {
        let config = ClusterConfig {
            node_id,
            peers: vec![crate::distributed::cluster::PeerAddress {
                id: node_id,
                host: "127.0.0.1".into(),
                raft_port: 17001,
            }],
            election_timeout_ms: (150, 300),
            heartbeat_interval_ms: 50,
            num_shards: 1,
            shard_id: 0,
        };
        let bus = InMemoryBus::new(&[node_id]);
        let mut nodes = vec![RaftNode::new(&config)];
        step_cluster(&mut nodes, &bus);
        let mut monitor = HealthMonitor::new();
        monitor.mark_seen(node_id);
        Self {
            config,
            nodes,
            bus,
            monitor,
        }
    }

    pub fn three_node_local(base_port: u16) -> Self {
        let configs = ClusterConfig::three_node_local(base_port);
        let ids: Vec<_> = configs.iter().map(|c| c.node_id).collect();
        let bus = InMemoryBus::new(&ids);
        let mut nodes: Vec<_> = configs.iter().map(RaftNode::new).collect();
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            step_cluster(&mut nodes, &bus);
            if find_leader(&nodes).is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let mut monitor = HealthMonitor::new();
        for id in &ids {
            monitor.mark_seen(*id);
        }
        Self {
            config: configs[0].clone(),
            nodes,
            bus,
            monitor,
        }
    }

    pub fn tick(&mut self) {
        // Heartbeats every ~5s in production; tests call tick explicitly.
        let leader = find_leader(&self.nodes);
        if let Some(lid) = leader {
            let term = self
                .nodes
                .iter()
                .find(|n| n.id == lid)
                .map(|n| n.current_term)
                .unwrap_or(0);
            for peer in self.config.peer_ids() {
                if peer != lid {
                    self.bus.send(
                        lid,
                        peer,
                        RaftRpc::HeartbeatPing {
                            from: lid,
                            term,
                        },
                    );
                }
            }
            self.monitor.mark_seen(lid);
        }
        step_cluster(&mut self.nodes, &self.bus);
        for node in &self.nodes {
            if node.alive {
                self.monitor.mark_seen(node.id);
            }
        }
    }

    pub fn health(&self) -> ClusterHealth {
        let snapshot: Vec<_> = self
            .nodes
            .iter()
            .map(|n| (n.id, n.alive, n.role, n.current_term, n.commit_index))
            .collect();
        self.monitor.snapshot(
            &snapshot,
            self.monitor.heartbeat_interval.as_secs().max(5),
        )
    }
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
        heartbeat_interval_secs: u64,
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
            heartbeat_interval_secs,
        }
    }
}

impl Default for HealthMonitor {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn failover_updates_health_leader() {
        let mut runtime = ClusterRuntime::three_node_local(22000);
        assert!(runtime.health().leader_id.is_some());
        let old = runtime.health().leader_id.unwrap();
        runtime.nodes.iter_mut().find(|n| n.id == old).unwrap().kill();

        let start = Instant::now();
        loop {
            runtime.tick();
            if let Some(id) = runtime.health().leader_id {
                if id != old {
                    break;
                }
            }
            assert!(start.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(10));
        }
        let health = runtime.health();
        assert!(health.healthy_majority);
        assert_ne!(health.leader_id, Some(old));
    }
}
