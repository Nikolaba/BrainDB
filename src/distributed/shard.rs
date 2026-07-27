//! Hash sharding (Task D.4).
//!
//! MVP: single-shard queries only (distributed JOIN is out of scope).

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use regex::Regex;
use std::sync::LazyLock;

use crate::distributed::cluster::NodeId;

static PK_EQ_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:where\s+)?(?:[\w.]+\.)?id\s*=\s*('?[\w\-]+'?)").unwrap()
});

#[derive(Debug, Clone)]
pub struct ShardRouter {
    pub num_shards: u64,
    /// shard_id → owning node
    pub owners: Vec<NodeId>,
}

impl ShardRouter {
    pub fn new(num_shards: u64, owners: Vec<NodeId>) -> Self {
        assert!(num_shards >= 1, "num_shards must be >= 1");
        assert_eq!(
            owners.len() as u64,
            num_shards,
            "owners length must equal num_shards"
        );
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

    /// Route a single-shard SQL query by extracting `id = <pk>`.
    /// Returns `None` when the query cannot be proven single-shard (e.g. full scan / JOIN).
    pub fn route_sql(&self, sql: &str) -> Result<(u64, NodeId), String> {
        let lower = sql.to_ascii_lowercase();
        if lower.contains(" join ") {
            return Err("distributed JOIN is out of scope for MVP sharding".into());
        }
        let pk = extract_pk_literal(sql)
            .ok_or_else(|| "single-shard routing requires WHERE id = <literal>".to_string())?;
        let shard = self.shard_for_pk(&pk);
        Ok((shard, self.owners[shard as usize]))
    }
}

fn extract_pk_literal(sql: &str) -> Option<String> {
    let caps = PK_EQ_RE.captures(sql)?;
    let raw = caps.get(1)?.as_str().trim().trim_matches('\'');
    Some(raw.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_shards_route_to_correct_owners() {
        let router = ShardRouter::new(2, vec![10, 20]);
        let (s1, n1) = router.route_sql("SELECT * FROM t WHERE id = 1").unwrap();
        let (s2, n2) = router.route_sql("SELECT * FROM t WHERE id = 2").unwrap();
        assert!(s1 < 2 && s2 < 2);
        assert!(n1 == 10 || n1 == 20);
        assert!(n2 == 10 || n2 == 20);
        // Stable hashing: same pk → same shard.
        assert_eq!(
            router.route_sql("select * from t where id = 1").unwrap().0,
            s1
        );
    }

    #[test]
    fn join_rejected() {
        let router = ShardRouter::new(2, vec![1, 2]);
        assert!(router
            .route_sql("SELECT * FROM a JOIN b ON a.id = b.a_id WHERE a.id = 1")
            .is_err());
    }
}
