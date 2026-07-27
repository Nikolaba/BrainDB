//! Distributed BrainDB layer (Phase D).
//!
//! Raft / replication / sharding sit **above** local WAL & snapshots —
//! they replicate logical commands and binary state without changing
//! `storage::` internals.

pub mod cluster;
pub mod health;
pub mod raft;
pub mod read_replica;
pub mod shard;
pub mod snapshot_transfer;
pub mod transport;

pub use cluster::{ClusterConfig, NodeId};
pub use raft::{RaftNode, RaftRole};
