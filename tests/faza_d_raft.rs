use std::thread;
use std::time::{Duration, Instant};

use BrainDB_NEW::distributed::cluster::ClusterConfig;
use BrainDB_NEW::distributed::raft::{find_leader, step_cluster, RaftNode};
use BrainDB_NEW::distributed::transport::InMemoryBus;

#[test]
fn raft_three_node_quorum_commit() {
    let configs = ClusterConfig::three_node_local(19000);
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
    let leader_id = find_leader(&nodes).expect("leader");
    {
        let leader = nodes.iter_mut().find(|n| n.id == leader_id).unwrap();
        leader.propose(b"INSERT INTO demo.x VALUES (1)".to_vec()).unwrap();
    }

    let commit_deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < commit_deadline {
        step_cluster(&mut nodes, &bus);
        if nodes.iter().filter(|n| n.commit_index >= 1).count() >= 2 {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert!(
        nodes.iter().filter(|n| n.commit_index >= 1).count() >= 2,
        "quorum 2/3 required"
    );
}

#[test]
fn raft_failover_under_5s() {
    let configs = ClusterConfig::three_node_local(19100);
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
    let old = find_leader(&nodes).unwrap();
    nodes.iter_mut().find(|n| n.id == old).unwrap().kill();

    let start = Instant::now();
    loop {
        step_cluster(&mut nodes, &bus);
        if let Some(id) = find_leader(&nodes) {
            if id != old {
                break;
            }
        }
        assert!(start.elapsed() < Duration::from_secs(5), "failover > 5s");
        thread::sleep(Duration::from_millis(10));
    }
}
