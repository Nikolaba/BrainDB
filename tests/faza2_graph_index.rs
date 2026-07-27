use std::time::Instant;

use BrainDB_NEW::core::value::{DataType, Value};
use BrainDB_NEW::database::state::Database;
use BrainDB_NEW::table::model::{Column, TableSchema};

#[test]
fn graph_traversal_under_10ms_on_100k_edges() {
    let mut db = Database::new("perf".into());
    let schema = TableSchema {
        name: "nodes".into(),
        columns: vec![Column {
            name: "id".into(),
            data_type: DataType::Int,
            is_primary_key: true,
        }],
    };
    db.create_table_no_wal("nodes".into(), schema).unwrap();
    for i in 0..100_000i32 {
        db.insert_row_no_wal("nodes", vec![i.to_string()]).unwrap();
    }
    db.create_graph_no_wal("g".into()).unwrap();

    for i in 0..100_000i32 {
        let to = (i + 1) % 100_000;
        db.insert_edge_no_wal(
            "g",
            "nodes",
            Value::Int(i),
            "next",
            "nodes",
            Value::Int(to),
        )
        .unwrap();
    }

    let graph = db.get_graph("g").unwrap();
    assert_eq!(graph.edges.len(), 100_000);
    assert!(!graph.fwd_index.is_empty());

    // Warmup
    let _ = db
        .find_related_nodes("g", "next", &Value::Int(42))
        .unwrap();

    let start = Instant::now();
    const N: u32 = 1000;
    for i in 0..N {
        let related = db
            .find_related_nodes("g", "next", &Value::Int((i % 100_000) as i32))
            .unwrap();
        assert_eq!(related.len(), 2); // one fwd + one rev (cycle)
    }
    let avg = start.elapsed() / N;
    eprintln!(
        "graph traversal avg over {N} runs on 100k edges: {:?} ({:.3} ms)",
        avg,
        avg.as_secs_f64() * 1000.0
    );

    #[cfg(not(debug_assertions))]
    assert!(
        avg.as_secs_f64() * 1000.0 < 10.0,
        "expected < 10ms, got {:?}",
        avg
    );
}
