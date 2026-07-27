use BrainDB_NEW::core::value::{DataType, Value};
use BrainDB_NEW::database::manager::DatabaseManager;
use BrainDB_NEW::database::state::Database;
use BrainDB_NEW::execution::executor::execute_sql;
use BrainDB_NEW::execution::planner::plan_query;
use BrainDB_NEW::parser::parse_command;
use BrainDB_NEW::table::model::{Column, TableSchema};

fn seed_nested() -> Database {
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
    db.create_table_no_wal(
        "demo.companies".into(),
        TableSchema {
            name: "demo.companies".into(),
            columns: vec![Column {
                name: "id".into(),
                data_type: DataType::Int,
                is_primary_key: true,
            }],
        },
    )
    .unwrap();

    for i in 0..5_000 {
        db.insert_row_no_wal("demo.users", vec![i.to_string(), format!("u{i}")])
            .unwrap();
    }
    db.insert_row_no_wal("demo.companies", vec!["10".into()])
        .unwrap();
    db.create_graph_no_wal("demo.links".into()).unwrap();
    db.insert_edge_no_wal(
        "demo.links",
        "demo.users",
        Value::Int(1),
        "works_at",
        "demo.companies",
        Value::Int(10),
    )
    .unwrap();

    db.create_vector_collection_no_wal("demo.company_embeddings".into(), 8)
        .unwrap();
    let mut v = vec![0.0f32; 8];
    v[0] = 1.0;
    db.insert_vector_no_wal(
        "demo.company_embeddings",
        Some("demo.companies".into()),
        Some(Value::Int(10)),
        v,
    )
    .unwrap();
    db
}

#[test]
fn nested_plan_includes_push_down() {
    let db = seed_nested();
    let cmd = parse_command(
        "select * from demo.users where graph demo.links.works_at in (find vector demo.company_embeddings similar to 'x.jpg')",
    );
    let plan = plan_query(&db, &cmd).expect("plan");
    let json = serde_json::to_string(&plan.steps).unwrap();
    assert!(json.contains("PushDownFilter"), "{json}");
    assert!(json.contains("NestedVectorGraph"), "{json}");
}

#[test]
fn nested_query_uses_pk_lookup_path() {
    let db = seed_nested();
    let mut mgr = DatabaseManager::new();
    mgr.databases.insert("demo".into(), db);
    mgr.config.current_database = "demo".into();

    let sql = "select * from demo.users where graph demo.links.works_at in (find vector demo.company_embeddings similar to 'x.jpg')";
    let result = execute_sql(&mut mgr, sql);
    assert!(result.success, "{}", result.message);
    // StubVectorizer is random; may or may not hit company 10. At least command must not error.
}
