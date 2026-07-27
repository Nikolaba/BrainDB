use std::time::Instant;

use BrainDB_NEW::core::value::DataType;
use BrainDB_NEW::database::manager::DatabaseManager;
use BrainDB_NEW::database::state::Database;
use BrainDB_NEW::execution::executor::execute_sql;
use BrainDB_NEW::table::model::{Column, TableSchema};

#[test]
fn pk_lookup_under_1ms_on_100k_rows() {
    let mut db = Database::new("perf".into());
    let schema = TableSchema {
        name: "demo.users".into(),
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
    };
    db.create_table_no_wal("demo.users".into(), schema).unwrap();
    for i in 0..100_000u32 {
        db.insert_row_no_wal("demo.users", vec![i.to_string(), format!("u{i}")])
            .unwrap();
    }
    assert_eq!(db.get_table("demo.users").unwrap().pk_index.len(), 100_000);

    let mut mgr = DatabaseManager::new();
    mgr.databases.insert("perf".into(), db);
    mgr.config.current_database = "perf".into();

    let _ = execute_sql(&mut mgr, "select * from demo.users where id = 99999");

    let start = Instant::now();
    const N: u32 = 1000;
    for _ in 0..N {
        let r = execute_sql(&mut mgr, "select * from demo.users where id = 99999");
        assert!(r.success, "{}", r.message);
        assert_eq!(r.rows.as_ref().map(|x| x.len()), Some(1));
    }
    let avg = start.elapsed() / N;
    eprintln!(
        "PK lookup avg over {N} runs on 100k rows: {:?} ({:.3} ms)",
        avg,
        avg.as_secs_f64() * 1000.0
    );
    // Timing acceptance is for optimized builds; debug retains correctness checks above.
    #[cfg(not(debug_assertions))]
    assert!(
        avg.as_secs_f64() * 1000.0 < 1.0,
        "expected < 1ms, got {:?}",
        avg
    );
}
