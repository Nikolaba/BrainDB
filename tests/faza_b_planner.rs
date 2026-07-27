use BrainDB_NEW::core::value::DataType;
use BrainDB_NEW::database::state::Database;
use BrainDB_NEW::execution::executor::execute_sql;
use BrainDB_NEW::execution::planner::plan_query;
use BrainDB_NEW::parser::parse_command;
use BrainDB_NEW::table::model::{Column, TableSchema};

fn seed_db() -> Database {
    let mut db = Database::new("demo".into());
    db.create_table_no_wal(
        "demo.users".into(),
        TableSchema {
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
        },
    )
    .unwrap();
    for i in 0..150 {
        db.insert_row_no_wal("demo.users", vec![i.to_string(), format!("u{i}")])
            .unwrap();
    }
    db.create_table_no_wal(
        "demo.orders".into(),
        TableSchema {
            name: "demo.orders".into(),
            columns: vec![
                Column {
                    name: "id".into(),
                    data_type: DataType::Int,
                    is_primary_key: true,
                },
                Column {
                    name: "user_id".into(),
                    data_type: DataType::Int,
                    is_primary_key: false,
                },
            ],
        },
    )
    .unwrap();
    for i in 0..150 {
        db.insert_row_no_wal("demo.orders", vec![i.to_string(), i.to_string()])
            .unwrap();
    }
    db
}

#[test]
fn explain_pk_lookup_is_index_scan() {
    let db = seed_db();
    let cmd = parse_command("select * from demo.users where id = 5");
    let plan = plan_query(&db, &cmd).expect("plan");
    let json = serde_json::to_string(&plan.steps).unwrap();
    assert!(json.contains("IndexScan"), "plan steps: {json}");
    assert_eq!(plan.estimated_cost, 1);
}

#[test]
fn explain_join_large_tables_is_hash_join() {
    let db = seed_db();
    let cmd = parse_command(
        "select * from demo.users inner join demo.orders on demo.users.id = demo.orders.user_id",
    );
    let plan = plan_query(&db, &cmd).expect("plan");
    let json = serde_json::to_string(&plan.steps).unwrap();
    assert!(json.contains("HashJoin"), "plan steps: {json}");
}

#[test]
fn explain_sql_command_returns_rows() {
    use BrainDB_NEW::database::manager::DatabaseManager;
    let db = seed_db();
    let mut mgr = DatabaseManager::new();
    mgr.databases.insert("demo".into(), db);
    mgr.config.current_database = "demo".into();

    let result = execute_sql(&mut mgr, "explain select * from demo.users where id = 5");
    assert!(result.success, "{}", result.message);
    let rows = result.rows.unwrap();
    assert!(
        rows.iter().any(|r| r[0] == "IndexScan"),
        "rows={:?}",
        rows
    );
}
