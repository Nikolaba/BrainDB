use BrainDB_NEW::distributed::shard::ShardRouter;

#[test]
fn hash_sharding_two_nodes() {
    let router = ShardRouter::new(2, vec![101, 202]);

    let mut seen_shards = std::collections::HashSet::new();
    for pk in 0..50 {
        let sql = format!("SELECT * FROM demo.users WHERE id = {pk}");
        let (shard, node) = router.route_sql(&sql).unwrap();
        assert!(shard < 2);
        assert!(node == 101 || node == 202);
        assert_eq!(node, router.owners[shard as usize]);
        seen_shards.insert(shard);
    }
    assert_eq!(seen_shards.len(), 2, "expected both shards to be used");
}
