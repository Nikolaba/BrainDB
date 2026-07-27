use std::fs;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::time::Instant;

use BrainDB_NEW::core::value::DataType;
use BrainDB_NEW::database::state::Database;
use BrainDB_NEW::table::model::{Column, TableSchema};

fn sample_db(rows: usize) -> Database {
    let mut db = Database::new("snap".into());
    let schema = TableSchema {
        name: "t".into(),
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
    db.create_table_no_wal("t".into(), schema).unwrap();
    for i in 0..rows {
        db.insert_row_no_wal("t", vec![i.to_string(), format!("row_{i}")])
            .unwrap();
    }
    db
}

fn temp_paths(tag: &str) -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!(
        "braindb_snap_{}_{}",
        tag,
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let mdf = dir.join("db.mdf");
    let mdb = dir.join("db.mdb");
    (mdf, mdb)
}

#[test]
fn binary_snapshot_smaller_and_loads_faster_than_json() {
    let db = sample_db(50_000);
    let (mdf, _mdb) = temp_paths("cmp");

    // Legacy JSON baseline (write directly, mimicking old format).
    {
        let file = fs::File::create(&mdf).unwrap();
        let mut w = BufWriter::new(file);
        serde_json::to_writer(&mut w, &db).unwrap();
        w.flush().unwrap();
    }
    let json_size = fs::metadata(&mdf).unwrap().len();

    // New binary path via save_to_file → .mdb
    db.save_to_file(mdf.to_str().unwrap()).unwrap();
    let mdb = Database::binary_snapshot_path(mdf.to_str().unwrap());
    let bin_size = fs::metadata(&mdb).unwrap().len();

    let ratio = json_size as f64 / bin_size as f64;
    eprintln!("JSON={json_size} bytes, binary={bin_size} bytes, ratio={ratio:.2}x");
    assert!(
        ratio >= 5.0,
        "expected binary to be at least ~5x smaller, got {ratio:.2}x"
    );

    let start = Instant::now();
    for _ in 0..5 {
        let loaded = Database::load_from_file(mdf.to_str().unwrap()).unwrap();
        assert_eq!(loaded.tables.get("t").unwrap().rows.len(), 50_000);
    }
    let bin_load = start.elapsed() / 5;

    let start = Instant::now();
    for _ in 0..5 {
        let file = fs::File::open(&mdf).unwrap();
        let _: Database = serde_json::from_reader(file).unwrap();
    }
    let json_load = start.elapsed() / 5;

    let speedup = json_load.as_secs_f64() / bin_load.as_secs_f64().max(1e-9);
    eprintln!(
        "JSON load={:?}, binary load={:?}, speedup={speedup:.2}x",
        json_load, bin_load
    );

    #[cfg(not(debug_assertions))]
    assert!(
        speedup >= 2.0,
        "expected binary load >=2x faster, got {speedup:.2}x"
    );

    let _ = fs::remove_dir_all(mdf.parent().unwrap());
}

#[test]
fn legacy_json_mdf_still_loads() {
    let db = sample_db(100);
    let (mdf, _) = temp_paths("legacy");
    {
        let file = fs::File::create(&mdf).unwrap();
        serde_json::to_writer(file, &db).unwrap();
    }
    // No .mdb present — must load JSON.
    let loaded = Database::load_from_file(mdf.to_str().unwrap()).unwrap();
    assert_eq!(loaded.tables.get("t").unwrap().rows.len(), 100);
    assert_eq!(loaded.tables.get("t").unwrap().pk_index.len(), 100);
    let _ = fs::remove_dir_all(mdf.parent().unwrap());
}
