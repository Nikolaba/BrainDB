use BrainDB_NEW::core::value::DataType;
use BrainDB_NEW::database::manager::DatabaseManager;
use BrainDB_NEW::database::state::Database;
use BrainDB_NEW::execution::executor::execute_sql;
use BrainDB_NEW::parser::{parse_command, Command};
use BrainDB_NEW::table::model::{Column, TableSchema};

fn seed() -> DatabaseManager {
    let mut mgr = DatabaseManager::new();
    let mut db = Database::new("sqlfeat".into());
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
                Column {
                    name: "age".into(),
                    data_type: DataType::Int,
                    is_primary_key: false,
                },
            ],
        },
    )
    .unwrap();
    for i in 1..=10 {
        db.insert_row_no_wal(
            "demo.users",
            vec![i.to_string(), format!("u{i}"), (20 + i).to_string()],
        )
        .unwrap();
    }
    mgr.databases.insert("sqlfeat".into(), db);
    mgr.config.current_database = "sqlfeat".into();
    mgr
}

#[test]
fn top_returns_exact_count() {
    let mut mgr = seed();
    let result = execute_sql(&mut mgr, "SELECT TOP 3 * FROM demo.users");
    assert!(result.success);
    assert_eq!(result.rows.as_ref().unwrap().len(), 3);
}

#[test]
fn limit_returns_exact_count() {
    let mut mgr = seed();
    let result = execute_sql(&mut mgr, "SELECT * FROM demo.users LIMIT 5");
    assert!(result.success);
    assert_eq!(result.rows.as_ref().unwrap().len(), 5);
}

#[test]
fn top_with_where() {
    let mut mgr = seed();
    let result = execute_sql(&mut mgr, "SELECT TOP 10 * FROM demo.users WHERE age > 25");
    assert!(result.success);
    let rows = result.rows.unwrap();
    assert!(rows.len() <= 10);
    assert!(!rows.is_empty());
}

#[test]
fn parser_top_and_limit() {
    match parse_command("SELECT TOP 3 * FROM demo.users") {
        Command::SelectTable {
            limit: Some(3), ..
        } => {}
        other => panic!("expected SelectTable TOP 3"),
    }
    match parse_command("SELECT * FROM demo.users LIMIT 5") {
        Command::SelectTable {
            limit: Some(5), ..
        } => {}
        _ => panic!("expected LIMIT 5"),
    }
}
