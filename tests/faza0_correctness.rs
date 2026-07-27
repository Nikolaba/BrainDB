//! Correctness tests for FAZA 0 WAL / snapshot fixes.

use std::fs;
use std::path::PathBuf;

use BrainDB_NEW::core::value::{DataType, Value};
use BrainDB_NEW::database::manager::DatabaseManager;
use BrainDB_NEW::database::state::Database;
use BrainDB_NEW::parser::WhereCondition;
use BrainDB_NEW::storage::wal::{self, WalEntry};
use BrainDB_NEW::table::model::{Column, TableSchema};

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("braindb_faza0_{}_{}", name, std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn wal_graph_vector_ids_survive_roundtrip_as_value_not_null() {
    let dir = temp_dir("value_serde");
    let wal_path = dir.join("test.wal");
    let wal_str = wal_path.to_string_lossy().to_string();

    let mut db = Database::new("t".to_string());
    db.wal_path = Some(wal_str.clone());

    let schema = TableSchema {
        name: "people".to_string(),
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
    db.create_table("people".to_string(), schema).unwrap();
    db.insert_row("people", vec!["1".into(), "Alice".into()])
        .unwrap();
    db.insert_row("people", vec!["2".into(), "Bob".into()])
        .unwrap();
    db.create_graph("knows".to_string()).unwrap();
    db.insert_edge(
        "knows",
        "people",
        Value::Int(1),
        "FRIEND",
        "people",
        Value::Int(2),
    )
    .unwrap();
    db.create_vector_collection("emb".to_string(), 2).unwrap();
    db.insert_vector(
        "emb",
        Some("people".into()),
        Some(Value::Int(1)),
        vec![0.1, 0.2],
    )
    .unwrap();

    // Simulate crash before checkpoint: fresh DB + WAL replay
    let mut db2 = Database::new("t".to_string());
    let entries = wal::read_wal(&wal_str).unwrap();
    wal::replay_wal(&mut db2, &entries);

    let edge = &db2.graphs.get("knows").unwrap().edges[0];
    assert_eq!(edge.from_id, Value::Int(1));
    assert_eq!(edge.to_id, Value::Int(2));
    assert_ne!(edge.from_id, Value::Null);

    let entry = &db2.vectors.get("emb").unwrap().entries[0];
    assert_eq!(entry.row_id, Some(Value::Int(1)));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn delete_rows_where_clause_survives_wal_replay() {
    let dir = temp_dir("delete_where");
    let wal_path = dir.join("test.wal");
    let wal_str = wal_path.to_string_lossy().to_string();

    let mut db = Database::new("t".to_string());
    db.wal_path = Some(wal_str.clone());

    let schema = TableSchema {
        name: "items".to_string(),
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
    db.create_table("items".to_string(), schema).unwrap();
    db.insert_row("items", vec!["1".into(), "keep".into()])
        .unwrap();
    db.insert_row("items", vec!["2".into(), "drop".into()])
        .unwrap();
    db.insert_row("items", vec!["3".into(), "keep".into()])
        .unwrap();

    let cond = WhereCondition {
        column: "id".to_string(),
        operator: "=".to_string(),
        value: "2".to_string(),
    };
    let deleted = db.delete_rows("items", Some(&cond)).unwrap();
    assert_eq!(deleted, 1);
    assert_eq!(db.tables.get("items").unwrap().rows.len(), 2);

    let mut db2 = Database::new("t".to_string());
    let entries = wal::read_wal(&wal_str).unwrap();
    wal::replay_wal(&mut db2, &entries);

    let rows = &db2.tables.get("items").unwrap().rows;
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|r| r.values[0] != Value::Int(2)));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn corrupted_snapshot_does_not_create_empty_database() {
    let dir = temp_dir("corrupt_mdf");
    let config_path = dir.join("config.json");
    let data_file = dir.join("corrupt.mdf");

    fs::write(&data_file, b"{not valid json").unwrap();

    let mut mgr = DatabaseManager::new_with_config_path(config_path.to_str().unwrap());
    mgr.create_database(
        "corrupt_db".to_string(),
        Some(data_file.to_string_lossy().to_string()),
    )
    .unwrap();
    // Force data_file path in config to the corrupt file
    if let Some(info) = mgr.config.databases.iter_mut().find(|d| d.name == "corrupt_db") {
        info.data_file = data_file.to_string_lossy().to_string();
    }
    mgr.save_config().unwrap();

    let result = DatabaseManager::load_from_config(config_path.to_str().unwrap());
    assert!(result.is_err(), "corrupt snapshot must fail load, not invent empty DB");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn checkpoint_truncates_wal() {
    let dir = temp_dir("truncate");
    let config_path = dir.join("config.json");
    let data_file = dir.join("db.mdf");

    let mut mgr = DatabaseManager::new_with_config_path(config_path.to_str().unwrap());
    mgr.create_database(
        "trunc_db".to_string(),
        Some(data_file.to_string_lossy().to_string()),
    )
    .unwrap();
    mgr.use_database("trunc_db".to_string()).unwrap();
    mgr.save_config().unwrap();

    {
        let db = mgr.get_current_database_mut().unwrap();
        let schema = TableSchema {
            name: "t".to_string(),
            columns: vec![Column {
                name: "id".to_string(),
                data_type: DataType::Int,
                is_primary_key: true,
            }],
        };
        db.create_table("t".to_string(), schema).unwrap();
        db.insert_row("t", vec!["1".into()]).unwrap();
    }

    let wal_path = data_file.with_extension("wal");
    let before = fs::metadata(&wal_path).map(|m| m.len()).unwrap_or(0);
    assert!(before > 0, "WAL should have entries before checkpoint");

    mgr.save_current_database().unwrap();

    let after = fs::metadata(&wal_path).map(|m| m.len()).unwrap_or(0);
    assert_eq!(after, 0, "WAL must be empty after successful checkpoint");

    let walpos = wal::read_walpos(wal_path.to_str().unwrap());
    assert_eq!(walpos, 0);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn wal_entry_serializes_value_not_debug_string() {
    let entry = WalEntry::InsertEdge {
        database: "d".into(),
        graph_name: "g".into(),
        from_table: "t".into(),
        from_id: Value::Int(5),
        relationship: "r".into(),
        to_table: "t".into(),
        to_id: Value::Int(6),
    };
    let json = serde_json::to_string(&entry).unwrap();
    assert!(!json.contains("Int(5)"), "must not use Debug formatting");
    assert!(json.contains("\"Int\"") || json.contains("5"));
    let back: WalEntry = serde_json::from_str(&json).unwrap();
    match back {
        WalEntry::InsertEdge { from_id, to_id, .. } => {
            assert_eq!(from_id, Value::Int(5));
            assert_eq!(to_id, Value::Int(6));
        }
        _ => panic!("wrong variant"),
    }
}
