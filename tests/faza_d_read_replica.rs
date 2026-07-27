use std::thread;
use std::time::{Duration, Instant};

use BrainDB_NEW::distributed::cluster::ClusterConfig;
use BrainDB_NEW::distributed::raft::{find_leader, step_cluster, RaftNode};
use BrainDB_NEW::distributed::read_replica::{
    classify_sql, follower_caught_up, QueryKind, QueryRouter,
};
use BrainDB_NEW::distributed::transport::InMemoryBus;

#[test]
fn read_on_follower_sees_committed_entry() {
    let configs = ClusterConfig::three_node_local(21100);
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
    let leader_id = find_leader(&nodes).unwrap();
    {
        let leader = nodes.iter_mut().find(|n| n.id == leader_id).unwrap();
        leader
            .propose(b"SELECT * FROM demo.users".to_vec())
            .unwrap();
    }

    let commit_deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < commit_deadline {
        step_cluster(&mut nodes, &bus);
        if nodes.iter().filter(|n| n.commit_index >= 1).count() >= 2 {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }

    let mut router = QueryRouter::new();
    assert_eq!(classify_sql("select 1"), QueryKind::Read);
    let follower = router.pick_node(QueryKind::Read, &nodes).unwrap();
    assert_ne!(follower, leader_id);
    assert!(follower_caught_up(&nodes, follower, 1));

    let leader_cmd = nodes
        .iter()
        .find(|n| n.id == leader_id)
        .unwrap()
        .log
        .iter()
        .find(|e| e.index == 1)
        .map(|e| e.command.clone());
    let follower_cmd = nodes
        .iter()
        .find(|n| n.id == follower)
        .unwrap()
        .log
        .iter()
        .find(|e| e.index == 1)
        .map(|e| e.command.clone());
    assert_eq!(leader_cmd, follower_cmd);
}
