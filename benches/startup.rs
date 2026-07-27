use std::path::PathBuf;

use BrainDB_NEW::core::value::{DataType, Value};
use BrainDB_NEW::database::config::{DatabaseConfig, DatabaseInfo};
use BrainDB_NEW::database::manager::DatabaseManager;
use BrainDB_NEW::database::state::Database;
use BrainDB_NEW::table::model::{Column, TableSchema};
use criterion::{criterion_group, criterion_main, Criterion};

fn build_large_snapshot(dir: &std::path::Path, rows: usize) -> PathBuf {
    let data_file = dir.join("bench_startup.mdf");
    let config_path = dir.join("bench_startup.json");

    let mut db = Database::new("bench_startup".to_string());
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

    for i in 0..rows {
        db.insert_row_no_wal(
            "test.data",
            vec![i.to_string(), format!("row_{}", i)],
        )
        .unwrap();
    }

    db.save_to_file(data_file.to_str().unwrap()).unwrap();

    let mut config = DatabaseConfig {
        databases: vec![],
        current_database: "bench_startup".to_string(),
        ..DatabaseConfig::new()
    };
    config.databases.push(DatabaseInfo::new(
        "bench_startup".to_string(),
        data_file.to_string_lossy().to_string(),
    ));
    if let Some(info) = config.databases.last_mut() {
        info.size_bytes = std::fs::metadata(&data_file).map(|m| m.len()).unwrap_or(0);
    }
    config.save_to_file(config_path.to_str().unwrap()).unwrap();

    config_path
}

fn bench_startup(c: &mut Criterion) {
    let dir = tempfile::tempdir().unwrap();
    // ~100k rows keeps the bench practical; scale up for a true 100MB profile.
    let config_path = build_large_snapshot(dir.path(), 100_000);
    let config_str = config_path.to_string_lossy().to_string();

    let mut group = c.benchmark_group("startup");
    group.sample_size(10);
    group.bench_function("load_from_config_100k_rows", |b| {
        b.iter(|| {
            let mgr = DatabaseManager::load_from_config(&config_str).unwrap();
            assert!(mgr.databases.contains_key("bench_startup"));
        })
    });
    group.finish();
}

fn bench_value_roundtrip_sanity(c: &mut Criterion) {
    c.bench_function("value_serde_roundtrip", |b| {
        let v = Value::Int(42);
        b.iter(|| {
            let s = serde_json::to_string(&v).unwrap();
            let back: Value = serde_json::from_str(&s).unwrap();
            assert_eq!(back, Value::Int(42));
        })
    });
}

criterion_group!(benches, bench_startup, bench_value_roundtrip_sanity);
criterion_main!(benches);
