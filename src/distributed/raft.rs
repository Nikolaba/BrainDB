use std::collections::HashMap;
use std::time::{Duration, Instant};

use rand::{thread_rng, Rng};
use serde::{Deserialize, Serialize};

use crate::distributed::cluster::{ClusterConfig, NodeId};
use crate::distributed::transport::{InMemoryBus, RaftRpc};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RaftRole {
    Follower,
    Candidate,
    Leader,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LogEntry {
    pub term: u64,
    pub index: u64,
    /// Opaque command bytes (typically UTF-8 SQL).
    pub command: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppendEntriesRequest {
    pub term: u64,
    pub leader_id: NodeId,
    pub prev_log_index: u64,
    pub prev_log_term: u64,
    pub entries: Vec<LogEntry>,
    pub leader_commit: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppendEntriesResponse {
    pub term: u64,
    pub success: bool,
    pub from: NodeId,
    /// Highest log index known to match (for leader match_index update).
    pub match_index: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequestVoteRequest {
    pub term: u64,
    pub candidate_id: NodeId,
    pub last_log_index: u64,
    pub last_log_term: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequestVoteResponse {
    pub term: u64,
    pub vote_granted: bool,
    pub from: NodeId,
}

/// Raft consensus node wrapping BrainDB command replication.
///
/// Does **not** touch WAL internals: committed commands are applied by the
/// caller via [`RaftNode::take_committed`] / apply callbacks.
pub struct RaftNode {
    pub id: NodeId,
    pub role: RaftRole,
    pub current_term: u64,
    pub voted_for: Option<NodeId>,
    pub log: Vec<LogEntry>,
    pub commit_index: u64,
    pub last_applied: u64,
    pub peers: Vec<NodeId>,
    pub leader_id: Option<NodeId>,
    pub election_timeout: Duration,
    pub heartbeat_interval: Duration,
    last_heartbeat: Instant,
    election_deadline: Instant,
    votes_received: usize,
    next_index: HashMap<NodeId, u64>,
    match_index: HashMap<NodeId, u64>,
    /// Commands committed but not yet consumed by the application layer.
    pending_apply: Vec<LogEntry>,
    election_timeout_range: (u64, u64),
    /// When false, node ignores RPCs / ticks (simulate crash).
    pub alive: bool,
}

impl RaftNode {
    pub fn new(config: &ClusterConfig) -> Self {
        let now = Instant::now();
        let timeout = random_election_timeout(config.election_timeout_ms);
        Self {
            id: config.node_id,
            role: RaftRole::Follower,
            current_term: 0,
            voted_for: None,
            log: Vec::new(),
            commit_index: 0,
            last_applied: 0,
            peers: config.peer_ids(),
            leader_id: None,
            election_timeout: timeout,
            heartbeat_interval: Duration::from_millis(config.heartbeat_interval_ms),
            last_heartbeat: now,
            election_deadline: now + timeout,
            votes_received: 0,
            next_index: HashMap::new(),
            match_index: HashMap::new(),
            pending_apply: Vec::new(),
            election_timeout_range: config.election_timeout_ms,
            alive: true,
        }
    }

    pub fn majority(&self) -> usize {
        self.peers.len() / 2 + 1
    }

    pub fn is_leader(&self) -> bool {
        self.role == RaftRole::Leader
    }

    pub fn last_log_index(&self) -> u64 {
        self.log.last().map(|e| e.index).unwrap_or(0)
    }

    pub fn last_log_term(&self) -> u64 {
        self.log.last().map(|e| e.term).unwrap_or(0)
    }

    fn entry_term(&self, index: u64) -> u64 {
        if index == 0 {
            return 0;
        }
        self.log
            .iter()
            .find(|e| e.index == index)
            .map(|e| e.term)
            .unwrap_or(0)
    }

    /// Leader proposes a command. Returns log index when appended locally
    /// (still needs quorum before commit).
    pub fn propose(&mut self, command: Vec<u8>) -> Result<u64, String> {
        if !self.alive {
            return Err("node is down".into());
        }
        if self.role != RaftRole::Leader {
            return Err(format!(
                "not leader (role={:?}, leader={:?})",
                self.role, self.leader_id
            ));
        }
        let index = self.last_log_index() + 1;
        self.log.push(LogEntry {
            term: self.current_term,
            index,
            command,
        });
        self.match_index.insert(self.id, index);
        Ok(index)
    }

    /// Drive elections / heartbeats. Caller should also broadcast resulting RPCs.
    pub fn tick(&mut self, bus: &InMemoryBus) {
        if !self.alive {
            return;
        }
        let now = Instant::now();
        match self.role {
            RaftRole::Leader => {
                let unreplicated = self.peers.iter().any(|p| {
                    *p != self.id
                        && self.match_index.get(p).copied().unwrap_or(0) < self.last_log_index()
                });
                if unreplicated
                    || now.duration_since(self.last_heartbeat) >= self.heartbeat_interval
                {
                    self.broadcast_append_entries(bus);
                    self.last_heartbeat = now;
                }
            }
            RaftRole::Follower | RaftRole::Candidate => {
                if now >= self.election_deadline {
                    self.start_election(bus);
                }
            }
        }
        self.maybe_advance_commit();
        self.collect_applies();
    }

    pub fn start_election(&mut self, bus: &InMemoryBus) {
        self.role = RaftRole::Candidate;
        self.current_term += 1;
        self.voted_for = Some(self.id);
        self.votes_received = 1;
        self.leader_id = None;
        self.reset_election_deadline();

        let req = RequestVoteRequest {
            term: self.current_term,
            candidate_id: self.id,
            last_log_index: self.last_log_index(),
            last_log_term: self.last_log_term(),
        };
        bus.broadcast(self.id, &self.peers, RaftRpc::RequestVote(req));

        // Single-node cluster wins immediately.
        if self.votes_received >= self.majority() {
            self.become_leader(bus);
        }
    }

    fn become_leader(&mut self, bus: &InMemoryBus) {
        self.role = RaftRole::Leader;
        self.leader_id = Some(self.id);
        let next = self.last_log_index() + 1;
        for peer in &self.peers {
            self.next_index.insert(*peer, next);
            self.match_index.insert(*peer, 0);
        }
        self.match_index.insert(self.id, self.last_log_index());
        self.last_heartbeat = Instant::now();
        self.broadcast_append_entries(bus);
    }

    fn broadcast_append_entries(&self, bus: &InMemoryBus) {
        for peer in &self.peers {
            if *peer == self.id {
                continue;
            }
            let next = self.next_index.get(peer).copied().unwrap_or(1);
            let prev_log_index = next.saturating_sub(1);
            let prev_log_term = self.entry_term(prev_log_index);
            let entries: Vec<LogEntry> = self
                .log
                .iter()
                .filter(|e| e.index >= next)
                .cloned()
                .collect();
            let req = AppendEntriesRequest {
                term: self.current_term,
                leader_id: self.id,
                prev_log_index,
                prev_log_term,
                entries,
                leader_commit: self.commit_index,
            };
            bus.send(self.id, *peer, RaftRpc::AppendEntries(req));
        }
    }

    pub fn handle_rpc(&mut self, from: NodeId, msg: RaftRpc, bus: &InMemoryBus) {
        if !self.alive {
            return;
        }
        match msg {
            RaftRpc::AppendEntries(req) => {
                let resp = self.handle_append_entries(req);
                bus.send(self.id, from, RaftRpc::AppendEntriesReply(resp));
            }
            RaftRpc::AppendEntriesReply(resp) => self.handle_append_entries_reply(resp),
            RaftRpc::RequestVote(req) => {
                let resp = self.handle_request_vote(req);
                bus.send(self.id, from, RaftRpc::RequestVoteReply(resp));
            }
            RaftRpc::RequestVoteReply(resp) => self.handle_request_vote_reply(resp, bus),
            RaftRpc::HeartbeatPing { from: _, term } => {
                if term >= self.current_term {
                    self.current_term = term;
                    if self.role != RaftRole::Leader {
                        self.role = RaftRole::Follower;
                    }
                    self.reset_election_deadline();
                }
                bus.send(
                    self.id,
                    from,
                    RaftRpc::HeartbeatPong {
                        from: self.id,
                        term: self.current_term,
                        role: format!("{:?}", self.role),
                    },
                );
            }
            RaftRpc::HeartbeatPong { .. }
            | RaftRpc::InstallSnapshot(_)
            | RaftRpc::InstallSnapshotAck(_) => {
                // Handled by higher-level modules / health.
            }
        }
        self.maybe_advance_commit();
        self.collect_applies();
    }

    fn handle_append_entries(&mut self, req: AppendEntriesRequest) -> AppendEntriesResponse {
        if req.term < self.current_term {
            return AppendEntriesResponse {
                term: self.current_term,
                success: false,
                from: self.id,
                match_index: self.last_log_index(),
            };
        }
        if req.term > self.current_term {
            self.current_term = req.term;
            self.voted_for = None;
        }
        self.role = RaftRole::Follower;
        self.leader_id = Some(req.leader_id);
        self.reset_election_deadline();

        if req.prev_log_index > 0 {
            let ok = self.last_log_index() >= req.prev_log_index
                && self.entry_term(req.prev_log_index) == req.prev_log_term;
            if !ok {
                return AppendEntriesResponse {
                    term: self.current_term,
                    success: false,
                    from: self.id,
                    match_index: self.last_log_index(),
                };
            }
        }

        // Truncate conflicting suffix then append.
        for entry in &req.entries {
            if let Some(pos) = self.log.iter().position(|e| e.index == entry.index) {
                if self.log[pos].term != entry.term {
                    self.log.truncate(pos);
                    self.log.push(entry.clone());
                }
            } else {
                self.log.push(entry.clone());
            }
        }
        self.log.sort_by_key(|e| e.index);
        self.log.dedup_by_key(|e| e.index);

        if req.leader_commit > self.commit_index {
            self.commit_index = req.leader_commit.min(self.last_log_index());
        }

        AppendEntriesResponse {
            term: self.current_term,
            success: true,
            from: self.id,
            match_index: self.last_log_index(),
        }
    }

    fn handle_append_entries_reply(&mut self, resp: AppendEntriesResponse) {
        if resp.term > self.current_term {
            self.current_term = resp.term;
            self.role = RaftRole::Follower;
            self.voted_for = None;
            self.leader_id = None;
            self.reset_election_deadline();
            return;
        }
        if self.role != RaftRole::Leader {
            return;
        }
        if resp.success {
            self.match_index.insert(resp.from, resp.match_index);
            self.next_index.insert(resp.from, resp.match_index + 1);
        } else {
            let next = self.next_index.entry(resp.from).or_insert(1);
            *next = (*next).saturating_sub(1).max(1);
        }
    }

    fn handle_request_vote(&mut self, req: RequestVoteRequest) -> RequestVoteResponse {
        if req.term < self.current_term {
            return RequestVoteResponse {
                term: self.current_term,
                vote_granted: false,
                from: self.id,
            };
        }
        if req.term > self.current_term {
            self.current_term = req.term;
            self.voted_for = None;
            self.role = RaftRole::Follower;
            self.leader_id = None;
        }

        let log_ok = req.last_log_term > self.last_log_term()
            || (req.last_log_term == self.last_log_term()
                && req.last_log_index >= self.last_log_index());
        let can_vote = self.voted_for.is_none() || self.voted_for == Some(req.candidate_id);

        let vote_granted = log_ok && can_vote;
        if vote_granted {
            self.voted_for = Some(req.candidate_id);
            self.reset_election_deadline();
        }
        RequestVoteResponse {
            term: self.current_term,
            vote_granted,
            from: self.id,
        }
    }

    fn handle_request_vote_reply(&mut self, resp: RequestVoteResponse, bus: &InMemoryBus) {
        if resp.term > self.current_term {
            self.current_term = resp.term;
            self.role = RaftRole::Follower;
            self.voted_for = None;
            self.reset_election_deadline();
            return;
        }
        if self.role != RaftRole::Candidate || resp.term != self.current_term {
            return;
        }
        if resp.vote_granted {
            self.votes_received += 1;
            if self.votes_received >= self.majority() {
                self.become_leader(bus);
            }
        }
    }

    fn maybe_advance_commit(&mut self) {
        if self.role != RaftRole::Leader {
            return;
        }
        self.match_index.insert(self.id, self.last_log_index());
        let mut indexes: Vec<u64> = self
            .peers
            .iter()
            .map(|p| self.match_index.get(p).copied().unwrap_or(0))
            .collect();
        indexes.sort_unstable_by(|a, b| b.cmp(a));
        let majority = self.majority();
        if indexes.len() < majority {
            return;
        }
        let candidate = indexes[majority - 1];
        if candidate > self.commit_index
            && self
                .log
                .iter()
                .any(|e| e.index == candidate && e.term == self.current_term)
        {
            self.commit_index = candidate;
        }
    }

    fn collect_applies(&mut self) {
        while self.last_applied < self.commit_index {
            self.last_applied += 1;
            if let Some(entry) = self.log.iter().find(|e| e.index == self.last_applied).cloned() {
                self.pending_apply.push(entry);
            }
        }
    }

    pub fn take_committed(&mut self) -> Vec<LogEntry> {
        std::mem::take(&mut self.pending_apply)
    }

    pub fn reset_election_deadline(&mut self) {
        self.election_timeout = random_election_timeout(self.election_timeout_range);
        self.election_deadline = Instant::now() + self.election_timeout;
    }

    pub fn kill(&mut self) {
        self.alive = false;
        self.role = RaftRole::Follower;
        self.leader_id = None;
    }

    pub fn revive(&mut self) {
        self.alive = true;
        self.role = RaftRole::Follower;
        self.reset_election_deadline();
    }
}

fn random_election_timeout(range: (u64, u64)) -> Duration {
    let mut rng = thread_rng();
    let ms = rng.gen_range(range.0..=range.1);
    Duration::from_millis(ms)
}

/// Drive a set of in-process Raft nodes for one step: tick + deliver all messages.
pub fn step_cluster(nodes: &mut [RaftNode], bus: &InMemoryBus) {
    for node in nodes.iter_mut() {
        node.tick(bus);
    }
    // Deliver until quiescent (bounded).
    for _ in 0..64 {
        let mut progressed = false;
        let ids: Vec<NodeId> = nodes.iter().map(|n| n.id).collect();
        for id in ids {
            let messages = bus.drain(id);
            if messages.is_empty() {
                continue;
            }
            progressed = true;
            if let Some(node) = nodes.iter_mut().find(|n| n.id == id) {
                for (from, msg) in messages {
                    node.handle_rpc(from, msg, bus);
                }
            }
        }
        if !progressed {
            break;
        }
    }
}

pub fn find_leader(nodes: &[RaftNode]) -> Option<NodeId> {
    nodes
        .iter()
        .filter(|n| n.alive && n.is_leader())
        .map(|n| n.id)
        .next()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::distributed::cluster::ClusterConfig;
    use std::thread;
    use std::time::Duration;

    fn three_nodes() -> (Vec<RaftNode>, InMemoryBus) {
        let configs = ClusterConfig::three_node_local(18000);
        let ids: Vec<NodeId> = configs.iter().map(|c| c.node_id).collect();
        let bus = InMemoryBus::new(&ids);
        let nodes = configs.iter().map(RaftNode::new).collect();
        (nodes, bus)
    }

    #[test]
    fn elects_leader_and_commits_with_quorum() {
        let (mut nodes, bus) = three_nodes();
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            step_cluster(&mut nodes, &bus);
            if find_leader(&nodes).is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let leader_id = find_leader(&nodes).expect("leader elected");
        let leader = nodes.iter_mut().find(|n| n.id == leader_id).unwrap();
        let idx = leader
            .propose(b"CREATE TABLE demo.t (id int)".to_vec())
            .unwrap();
        assert_eq!(idx, 1);

        let commit_deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < commit_deadline {
            step_cluster(&mut nodes, &bus);
            let committed = nodes
                .iter()
                .filter(|n| n.alive && n.commit_index >= 1)
                .count();
            if committed >= 2 {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let committed = nodes
            .iter()
            .filter(|n| n.alive && n.commit_index >= 1)
            .count();
        assert!(
            committed >= 2,
            "expected quorum commit (2/3), got {committed}"
        );
    }

    #[test]
    fn leader_failover_under_five_seconds() {
        let (mut nodes, bus) = three_nodes();
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            step_cluster(&mut nodes, &bus);
            if find_leader(&nodes).is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let old_leader = find_leader(&nodes).expect("initial leader");
        {
            let leader = nodes.iter_mut().find(|n| n.id == old_leader).unwrap();
            leader.kill();
        }

        let start = Instant::now();
        let mut new_leader = None;
        while start.elapsed() < Duration::from_secs(5) {
            step_cluster(&mut nodes, &bus);
            if let Some(id) = find_leader(&nodes) {
                if id != old_leader {
                    new_leader = Some(id);
                    break;
                }
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(
            new_leader.is_some(),
            "failover did not complete within 5s"
        );
        assert!(start.elapsed() < Duration::from_secs(5));
    }
}
