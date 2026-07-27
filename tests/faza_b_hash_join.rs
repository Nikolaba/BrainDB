use std::time::Instant;

use BrainDB_NEW::core::value::DataType;
use BrainDB_NEW::database::manager::DatabaseManager;
use BrainDB_NEW::database::state::Database;
use BrainDB_NEW::execution::executor::{choose_join_strategy, execute_sql, JoinStrategy};
use BrainDB_NEW::table::model::{Column, TableSchema};

fn build_join_db(n: usize) -> DatabaseManager {
    let mut db = Database::new("bench".into());
    db.create_table_no_wal(
        "bench.a".into(),
        TableSchema {
            name: "bench.a".into(),
            columns: vec![
                Column {
                    name: "id".into(),
                    data_type: DataType::Int,
                    is_primary_key: true,
                },
                Column {
                    name: "name".into(),
                    data_type: DataType::Varchar(50),
                    is_primary_key: false,
                },
            ],
        },
    )
    .unwrap();
    db.create_table_no_wal(
        "bench.b".into(),
        TableSchema {
            name: "bench.b".into(),
            columns: vec![
                Column {
                    name: "id".into(),
                    data_type: DataType::Int,
                    is_primary_key: true,
                },
                Column {
                    name: "a_id".into(),
                    data_type: DataType::Int,
                    is_primary_key: false,
                },
            ],
        },
    )
    .unwrap();

    for i in 0..n {
        db.insert_row_no_wal("bench.a", vec![i.to_string(), format!("a{i}")])
            .unwrap();
        db.insert_row_no_wal("bench.b", vec![i.to_string(), i.to_string()])
            .unwrap();
    }

    let mut mgr = DatabaseManager::new();
    mgr.databases.insert("bench".into(), db);
    mgr.config.current_database = "bench".into();
    mgr
}

#[test]
fn chooses_hash_join_for_large_tables() {
    assert_eq!(choose_join_strategy(101, 101), JoinStrategy::HashJoin);
    assert_eq!(choose_join_strategy(50, 200), JoinStrategy::NestedLoop);
}

#[test]
fn hash_join_10k_under_100ms() {
    #[cfg(debug_assertions)]
    let n = 2_000usize;
    #[cfg(not(debug_assertions))]
    let n = 10_000usize;

    let mut mgr = build_join_db(n);
    let sql =
        "select * from bench.a inner join bench.b on bench.a.id = bench.b.a_id";

    let _ = execute_sql(&mut mgr, sql); // warmup
    let start = Instant::now();
    let result = execute_sql(&mut mgr, sql);
    let elapsed = start.elapsed();

    assert!(result.success, "{}", result.message);
    assert_eq!(result.rows.as_ref().map(|r| r.len()), Some(n));
    eprintln!("JOIN {n}x{n} took {:?} ({:.3} ms)", elapsed, elapsed.as_secs_f64() * 1000.0);

    #[cfg(not(debug_assertions))]
    assert!(
        elapsed.as_secs_f64() * 1000.0 < 100.0,
        "expected < 100ms, got {:?}",
        elapsed
    );
}
