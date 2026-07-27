use BrainDB_NEW::core::value::{DataType, Value};
use BrainDB_NEW::database::state::Database;
use BrainDB_NEW::storage::wal::{self, WalEntry};
use BrainDB_NEW::table::model::{Column, TableSchema};
use criterion::{criterion_group, criterion_main, Criterion};

fn build_replay_db_and_entries(rows: usize, edges: usize) -> (Database, Vec<WalEntry>) {
    let mut db = Database::new("bench_wal".to_string());
    let schema = TableSchema {
        name: "test.data".to_string(),
        columns: vec![
            Column {
                name: "id".to_string(),
                data_type: DataType::Int,
                is_primary_key: true,
            },
            Column {
                name: "name".to_string(),
                data_type: DataType::Varchar(50),
                is_primary_key: false,
            },
        ],
    };
    db.create_table_no_wal("test.data".to_string(), schema)
        .unwrap();
    db.create_graph_no_wal("test.edges".to_string()).unwrap();
    db.create_vector_collection_no_wal("test.vectors".to_string(), 4)
        .unwrap();

    // Snapshot already has the rows; WAL only contains edge/vector ops (post-checkpoint style).
    for i in 0..rows {
        db.insert_row_no_wal("test.data", vec![i.to_string(), format!("row_{}", i)])
            .unwrap();
    }

    let mut entries = Vec::with_capacity(edges * 2);
    for i in 0..edges {
        let from = Value::Int((i % rows) as i32);
        let to = Value::Int(((i + 1) % rows) as i32);
        entries.push(WalEntry::InsertEdge {
            database: "bench_wal".to_string(),
            graph_name: "test.edges".to_string(),
            from_table: "test.data".to_string(),
            from_id: from.clone(),
            relationship: "related".to_string(),
            to_table: "test.data".to_string(),
            to_id: to,
        });
        entries.push(WalEntry::InsertVector {
            database: "bench_wal".to_string(),
            collection_name: "test.vectors".to_string(),
            table_ref: Some("test.data".to_string()),
            row_id: Some(from),
            vector: vec![1.0, 2.0, 3.0, 4.0],
        });
    }

    (db, entries)
}

fn bench_wal_replay(c: &mut Criterion) {
    let (base_db, entries) = build_replay_db_and_entries(100_000, 100_000);

    let mut group = c.benchmark_group("wal_replay");
    group.sample_size(10);
    group.bench_function("replay_100k_rows_plus_100k_ops", |b| {
        b.iter_with_setup(
            || base_db.clone(),
            |mut db| {
                wal::replay_wal(&mut db, &entries);
                assert_eq!(
                    db.graphs.get("test.edges").map(|g| g.edges.len()),
                    Some(100_000)
                );
            },
        )
    });
    group.finish();
}

criterion_group!(benches, bench_wal_replay);
criterion_main!(benches);
