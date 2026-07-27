//! Hash sharding (Task D.4).

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use crate::distributed::cluster::NodeId;

#[derive(Debug, Clone)]
pub struct ShardRouter {
    pub num_shards: u64,
    /// shard_id → owning node
    pub owners: Vec<NodeId>,
}

impl ShardRouter {
    pub fn new(num_shards: u64, owners: Vec<NodeId>) -> Self {
        assert!(num_shards >= 1);
        assert_eq!(owners.len() as u64, num_shards);
        Self {
            num_shards,
            owners,
        }
    }

    pub fn shard_for_pk<T: Hash>(&self, pk: &T) -> u64 {
        let mut hasher = DefaultHasher::new();
        pk.hash(&mut hasher);
        hasher.finish() % self.num_shards
    }

    pub fn node_for_pk<T: Hash>(&self, pk: &T) -> NodeId {
        let shard = self.shard_for_pk(pk);
        self.owners[shard as usize]
    }
}
