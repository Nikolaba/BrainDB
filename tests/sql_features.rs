use BrainDB_NEW::core::value::{DataType, Value};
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

#[test]
fn date_datetime_create_insert_filter() {
    let mut mgr = DatabaseManager::new();
    let mut db = Database::new("dates".into());
    db.create_table_no_wal(
        "events.logs".into(),
        TableSchema {
            name: "events.logs".into(),
            columns: vec![
                Column {
                    name: "id".into(),
                    data_type: DataType::Int,
                    is_primary_key: true,
                },
                Column {
                    name: "created_at".into(),
                    data_type: DataType::Datetime,
                    is_primary_key: false,
                },
            ],
        },
    )
    .unwrap();
    db.insert_row_no_wal(
        "events.logs",
        vec!["1".into(), "2024-06-15 14:30:00".into()],
    )
    .unwrap();
    db.insert_row_no_wal(
        "events.logs",
        vec!["2".into(), "2023-01-01 00:00:00".into()],
    )
    .unwrap();
    mgr.databases.insert("dates".into(), db);
    mgr.config.current_database = "dates".into();

    let result = execute_sql(
        &mut mgr,
        "SELECT * FROM events.logs WHERE created_at > '2024-01-01'",
    );
    assert!(result.success, "{}", result.message);
    assert_eq!(result.rows.as_ref().unwrap().len(), 1);
}

#[test]
fn date_snapshot_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dates.mdf");
    let path_str = path.to_string_lossy().to_string();

    let mut db = Database::new("snapdates".into());
    db.create_table_no_wal(
        "t.d".into(),
        TableSchema {
            name: "t.d".into(),
            columns: vec![
                Column {
                    name: "id".into(),
                    data_type: DataType::Int,
                    is_primary_key: true,
                },
                Column {
                    name: "datum".into(),
                    data_type: DataType::Date,
                    is_primary_key: false,
                },
            ],
        },
    )
    .unwrap();
    db.insert_row_no_wal("t.d", vec!["1".into(), "2024-06-15".into()])
        .unwrap();
    db.save_to_file(&path_str).unwrap();
    let loaded = Database::load_from_file(&path_str).unwrap();
    let row = &loaded.get_table("t.d").unwrap().rows[0];
    assert_eq!(row.values[1], Value::Date("2024-06-15".into()));
}

#[test]
fn cast_operations() {
    let mut mgr = seed();
    let result = execute_sql(&mut mgr, "SELECT CAST(age AS FLOAT) FROM demo.users");
    assert!(result.success, "{}", result.message);
    let rows = result.rows.unwrap();
    assert_eq!(rows.len(), 10);
    assert!(rows[0][0].contains("Float"));

    let result = execute_sql(&mut mgr, "SELECT CAST('2024-06-15' AS DATE) FROM demo.users LIMIT 1");
    assert!(result.success, "{}", result.message);
    assert!(result.rows.as_ref().unwrap()[0][0].contains("2024-06-15"));
}

#[test]
fn date_functions() {
    let mut mgr = DatabaseManager::new();
    let mut db = Database::new("fn".into());
    db.create_table_no_wal(
        "test.dates".into(),
        TableSchema {
            name: "test.dates".into(),
            columns: vec![
                Column {
                    name: "id".into(),
                    data_type: DataType::Int,
                    is_primary_key: true,
                },
                Column {
                    name: "datum".into(),
                    data_type: DataType::Date,
                    is_primary_key: false,
                },
                Column {
                    name: "vreme".into(),
                    data_type: DataType::Datetime,
                    is_primary_key: false,
                },
            ],
        },
    )
    .unwrap();
    db.insert_row_no_wal(
        "test.dates",
        vec![
            "1".into(),
            "2024-06-15".into(),
            "2024-06-15 14:30:00".into(),
        ],
    )
    .unwrap();
    mgr.databases.insert("fn".into(), db);
    mgr.config.current_database = "fn".into();

    let year = execute_sql(&mut mgr, "SELECT YEAR(datum) FROM test.dates");
    assert!(year.success, "{}", year.message);
    assert!(year.rows.as_ref().unwrap()[0][0].contains("2024"));

    let month = execute_sql(&mut mgr, "SELECT MONTH(datum) FROM test.dates");
    assert!(month.rows.as_ref().unwrap()[0][0].contains("6"));

    let now = execute_sql(&mut mgr, "SELECT NOW() FROM test.dates");
    assert!(now.success, "{}", now.message);

    let upper2 = execute_sql(&mut mgr, "SELECT UPPER('ada') FROM test.dates");
    assert!(upper2.success, "{}", upper2.message);
    assert!(upper2.rows.as_ref().unwrap()[0][0].to_uppercase().contains("ADA"));
}

#[test]
fn arithmetic_expressions() {
    let mut mgr = seed();
    let result = execute_sql(&mut mgr, "SELECT age * 2 FROM demo.users LIMIT 1");
    assert!(result.success, "{}", result.message);
    // age for id=1 is 21 → 42
    assert!(result.rows.as_ref().unwrap()[0][0].contains("42"));

    let div = execute_sql(&mut mgr, "SELECT 100 / 0 FROM demo.users LIMIT 1");
    assert!(div.success, "{}", div.message);
    assert!(div.rows.as_ref().unwrap()[0][0].contains("Null"));

    let combo = execute_sql(&mut mgr, "SELECT TOP 5 age * 2 + 1 FROM demo.users");
    assert!(combo.success, "{}", combo.message);
    assert_eq!(combo.rows.as_ref().unwrap().len(), 5);
}

#[test]
fn all_datatypes_roundtrip_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("alltypes.mdf");
    let path_str = path.to_string_lossy().to_string();

    let mut db = Database::new("alltypes".into());
    db.create_table_no_wal(
        "t.all".into(),
        TableSchema {
            name: "t.all".into(),
            columns: vec![
                Column {
                    name: "id".into(),
                    data_type: DataType::Int,
                    is_primary_key: true,
                },
                Column {
                    name: "f".into(),
                    data_type: DataType::Float,
                    is_primary_key: false,
                },
                Column {
                    name: "b".into(),
                    data_type: DataType::Boolean,
                    is_primary_key: false,
                },
                Column {
                    name: "s".into(),
                    data_type: DataType::Varchar(50),
                    is_primary_key: false,
                },
                Column {
                    name: "d".into(),
                    data_type: DataType::Date,
                    is_primary_key: false,
                },
                Column {
                    name: "dt".into(),
                    data_type: DataType::Datetime,
                    is_primary_key: false,
                },
            ],
        },
    )
    .unwrap();
    db.insert_row_no_wal(
        "t.all",
        vec![
            "1".into(),
            "1.5".into(),
            "true".into(),
            "hi".into(),
            "2024-06-15".into(),
            "2024-06-15 14:30:00".into(),
        ],
    )
    .unwrap();
    db.save_to_file(&path_str).unwrap();
    let loaded = Database::load_from_file(&path_str).unwrap();
    let row = &loaded.get_table("t.all").unwrap().rows[0];
    assert_eq!(row.values[0], Value::Int(1));
    assert_eq!(row.values[4], Value::Date("2024-06-15".into()));
    assert_eq!(
        row.values[5],
        Value::Datetime("2024-06-15 14:30:00".into())
    );
}
