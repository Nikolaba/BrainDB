use BrainDB_NEW::core::value::DataType;
use BrainDB_NEW::database::state::Database;
use BrainDB_NEW::distributed::cluster::ClusterConfig;
use BrainDB_NEW::distributed::raft::{RaftNode, RaftRole};
use BrainDB_NEW::distributed::snapshot_transfer::{
    decode_snapshot_bytes, encode_database_snapshot, install_snapshot_on_raft,
    transfer_snapshot_in_memory,
};
use BrainDB_NEW::distributed::transport::InMemoryBus;
use BrainDB_NEW::table::model::{Column, TableSchema};

fn seed_db() -> Database {
    let mut db = Database::new("join".into());
    db.create_table_no_wal(
        "t.a".into(),
        TableSchema {
            name: "t.a".into(),
            columns: vec![Column {
                name: "id".into(),
                data_type: DataType::Int,
                is_primary_key: true,
            }],
        },
    )
    .unwrap();
    for i in 0..10 {
        db.insert_row_no_wal("t.a", vec![i.to_string()]).unwrap();
    }
    db
}

#[test]
fn new_node_receives_identical_snapshot() {
    let configs = ClusterConfig::three_node_local(20100);
    let mut leader = RaftNode::new(&configs[0]);
    leader.role = RaftRole::Leader;
    leader.current_term = 3;
    leader.propose(b"boot".to_vec()).unwrap();

    let mut follower = RaftNode::new(&configs[2]);
    let ids: Vec<_> = configs.iter().map(|c| c.node_id).collect();
    let bus = InMemoryBus::new(&ids);
    let mut receivers = Default::default();
    let source = seed_db();

    let restored =
        transfer_snapshot_in_memory(&leader, follower.id, &source, &bus, &mut receivers)
            .unwrap();

    install_snapshot_on_raft(
        &mut follower,
        leader.last_log_index(),
        leader.last_log_term(),
    );

    assert_eq!(
        restored.get_table("t.a").unwrap().rows.len(),
        source.get_table("t.a").unwrap().rows.len()
    );
    let again = encode_database_snapshot(&restored).unwrap();
    let roundtrip = decode_snapshot_bytes(&again).unwrap();
    assert_eq!(roundtrip.get_table("t.a").unwrap().rows.len(), 10);
    assert!(follower.commit_index >= 1);
}
