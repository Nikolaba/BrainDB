use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, BufWriter, Seek, SeekFrom, Write};
use std::path::Path;

use crate::core::value::Value;
use crate::parser::WhereCondition;

/// Accepts native `Value` JSON **or** legacy Debug strings like `"Int(5)"`.
fn deserialize_wal_value<'de, D>(deserializer: D) -> Result<Value, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = serde_json::Value::deserialize(deserializer)?;
    match raw {
        serde_json::Value::String(s) => Ok(parse_legacy_debug_value(&s)),
        other => serde_json::from_value(other).map_err(serde::de::Error::custom),
    }
}

fn deserialize_optional_wal_value<'de, D>(deserializer: D) -> Result<Option<Value>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<serde_json::Value>::deserialize(deserializer)?;
    match raw {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(s)) => Ok(Some(parse_legacy_debug_value(&s))),
        Some(other) => serde_json::from_value(other)
            .map(Some)
            .map_err(serde::de::Error::custom),
    }
}

fn parse_legacy_debug_value(s: &str) -> Value {
    let s = s.trim();
    if s == "Null" {
        return Value::Null;
    }
    if let Some(inner) = s.strip_prefix("Int(").and_then(|x| x.strip_suffix(')')) {
        return inner
            .parse::<i32>()
            .map(Value::Int)
            .unwrap_or(Value::Null);
    }
    if let Some(inner) = s.strip_prefix("Float(").and_then(|x| x.strip_suffix(')')) {
        return inner
            .parse::<f64>()
            .map(Value::Float)
            .unwrap_or(Value::Null);
    }
    if let Some(inner) = s.strip_prefix("Boolean(").and_then(|x| x.strip_suffix(')')) {
        return inner
            .parse::<bool>()
            .map(Value::Boolean)
            .unwrap_or(Value::Null);
    }
    if let Some(inner) = s.strip_prefix("Varchar(").and_then(|x| x.strip_suffix(')')) {
        let inner = inner.trim();
        if let Some(unquoted) = inner
            .strip_prefix('"')
            .and_then(|x| x.strip_suffix('"'))
        {
            return Value::Varchar(unquoted.to_string());
        }
        return Value::Varchar(inner.to_string());
    }
    // Fallback: try plain int / float / bool
    if let Ok(i) = s.parse::<i32>() {
        return Value::Int(i);
    }
    if let Ok(f) = s.parse::<f64>() {
        return Value::Float(f);
    }
    if let Ok(b) = s.parse::<bool>() {
        return Value::Boolean(b);
    }
    Value::Varchar(s.to_string())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum WalEntry {
    CreateTable {
        database: String,
        name: String,
        schema_json: String,
    },
    CreateGraph {
        database: String,
        name: String,
    },
    CreateVector {
        database: String,
        name: String,
        dimension: usize,
    },
    InsertRow {
        database: String,
        table_name: String,
        values: Vec<String>,
    },
    InsertEdge {
        database: String,
        graph_name: String,
        from_table: String,
        #[serde(deserialize_with = "deserialize_wal_value")]
        from_id: Value,
        relationship: String,
        to_table: String,
        #[serde(deserialize_with = "deserialize_wal_value")]
        to_id: Value,
    },
    InsertVector {
        database: String,
        collection_name: String,
        table_ref: Option<String>,
        #[serde(default, deserialize_with = "deserialize_optional_wal_value")]
        row_id: Option<Value>,
        vector: Vec<f32>,
    },
    DropTable {
        database: String,
        name: String,
    },
    TruncateTable {
        database: String,
        name: String,
    },
    DeleteRows {
        database: String,
        table_name: String,
        #[serde(default)]
        where_clause: Option<WhereCondition>,
    },
    CreateProcedure {
        database: String,
        name: String,
        parameters_json: String,
        body: String,
    },
    CreateFunction {
        database: String,
        name: String,
        parameters_json: String,
        return_type_json: String,
        body: String,
    },
    Checkpoint {
        database: String,
    },
}

pub struct WalWriter {
    writer: BufWriter<File>,
}

impl WalWriter {
    pub fn open(path: &str) -> io::Result<Self> {
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        Ok(Self {
            writer: BufWriter::new(file),
        })
    }

    pub fn append(&mut self, entry: &WalEntry) -> io::Result<()> {
        let line =
            serde_json::to_string(entry).map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;
        writeln!(self.writer, "{}", line)?;
        self.writer.flush()?;
        Ok(())
    }

    pub fn sync(&mut self) -> io::Result<()> {
        self.writer.flush()?;
        self.writer.get_ref().sync_all()
    }
}

pub fn walpos_path(wal_path: &str) -> String {
    Path::new(wal_path)
        .with_extension("walpos")
        .to_string_lossy()
        .to_string()
}

pub fn read_walpos(wal_path: &str) -> u64 {
    let path = walpos_path(wal_path);
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0)
}

pub fn write_walpos(wal_path: &str, offset: u64) -> io::Result<()> {
    std::fs::write(walpos_path(wal_path), offset.to_string())
}

pub fn truncate_wal(path: &str) -> io::Result<()> {
    match OpenOptions::new().write(true).open(path) {
        Ok(file) => {
            file.set_len(0)?;
            file.sync_all()?;
            Ok(())
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

pub fn wal_file_len(path: &str) -> io::Result<u64> {
    match std::fs::metadata(path) {
        Ok(meta) => Ok(meta.len()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(0),
        Err(e) => Err(e),
    }
}

/// Append a checkpoint, fsync, then truncate WAL and reset .walpos.
pub fn checkpoint_and_truncate(wal_path: &str, database: &str) -> io::Result<()> {
    {
        let mut w = WalWriter::open(wal_path)?;
        w.append(&WalEntry::Checkpoint {
            database: database.to_string(),
        })?;
        w.sync()?;
    }

    let end = wal_file_len(wal_path)?;
    write_walpos(wal_path, end)?;
    truncate_wal(wal_path)?;
    write_walpos(wal_path, 0)?;
    Ok(())
}

pub fn read_wal(path: &str) -> io::Result<Vec<WalEntry>> {
    let file = match File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e),
    };

    let offset = read_walpos(path);
    let mut file = file;
    let file_len = file.seek(SeekFrom::End(0))?;
    let seek_to = if offset <= file_len { offset } else { 0 };
    file.seek(SeekFrom::Start(seek_to))?;

    let reader = BufReader::new(file);
    let mut entries = Vec::new();

    for line in reader.lines() {
        let line = line?;
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        match serde_json::from_str::<WalEntry>(line) {
            Ok(entry) => entries.push(entry),
            Err(e) => eprintln!("[WAL] Skipping unreadable entry: {} — {}", line, e),
        }
    }

    Ok(entries)
}

pub fn entries_to_replay(entries: &[WalEntry], db_name: &str) -> Vec<WalEntry> {
    let last_checkpoint = entries
        .iter()
        .enumerate()
        .rev()
        .find(|(_, e)| matches!(e, WalEntry::Checkpoint { database } if database == db_name))
        .map(|(idx, _)| idx);

    let start = match last_checkpoint {
        Some(idx) => idx + 1,
        None => 0,
    };

    entries[start..].to_vec()
}

fn build_pk_index(db: &crate::database::state::Database) -> HashMap<String, HashSet<Value>> {
    let mut index = HashMap::new();
    for (table_name, table) in &db.tables {
        let mut pks = HashSet::new();
        for row in &table.rows {
            if let Some(pk) = row.values.first() {
                pks.insert(pk.clone());
            }
        }
        index.insert(table_name.clone(), pks);
    }
    index
}

pub fn replay_wal(db: &mut crate::database::state::Database, entries: &[WalEntry]) {
    db.pk_index = Some(build_pk_index(db));

    for entry in entries {
        match entry {
            WalEntry::CreateTable {
                name, schema_json, ..
            } => match serde_json::from_str::<crate::table::model::TableSchema>(schema_json) {
                Ok(schema) => {
                    let _ = db.create_table_no_wal(name.clone(), schema);
                    if let Some(ref mut index) = db.pk_index {
                        index.insert(name.clone(), HashSet::new());
                    }
                }
                Err(e) => eprintln!("[WAL replay] Bad schema JSON for '{}': {}", name, e),
            },
            WalEntry::CreateGraph { name, .. } => {
                let _ = db.create_graph_no_wal(name.clone());
            }
            WalEntry::CreateVector {
                name, dimension, ..
            } => {
                let _ = db.create_vector_collection_no_wal(name.clone(), *dimension);
            }
            WalEntry::InsertRow {
                table_name, values, ..
            } => {
                let pk = db.tables.get(table_name).and_then(|table| {
                    let col = table.schema.columns.first()?;
                    let raw = values.first()?;
                    Some(Value::from_string(raw, &col.data_type))
                });
                if db.insert_row_no_wal(table_name, values.clone()).is_ok() {
                    if let (Some(pk), Some(ref mut index)) = (pk, &mut db.pk_index) {
                        index.entry(table_name.clone()).or_default().insert(pk);
                    }
                }
            }
            WalEntry::InsertEdge {
                graph_name,
                from_table,
                from_id,
                relationship,
                to_table,
                to_id,
                ..
            } => {
                let _ = db.insert_edge_no_wal(
                    graph_name,
                    from_table,
                    from_id.clone(),
                    relationship,
                    to_table,
                    to_id.clone(),
                );
            }
            WalEntry::InsertVector {
                collection_name,
                table_ref,
                row_id,
                vector,
                ..
            } => {
                let _ = db.insert_vector_no_wal(
                    collection_name,
                    table_ref.clone(),
                    row_id.clone(),
                    vector.clone(),
                );
            }
            WalEntry::DropTable { name, .. } => {
                let _ = db.drop_table_no_wal(name);
                if let Some(ref mut index) = db.pk_index {
                    index.remove(name);
                }
            }
            WalEntry::TruncateTable { name, .. } => {
                let _ = db.truncate_table_no_wal(name);
                if let Some(ref mut index) = db.pk_index {
                    if let Some(pks) = index.get_mut(name) {
                        pks.clear();
                    }
                }
            }
            WalEntry::DeleteRows {
                table_name,
                where_clause,
                ..
            } => {
                let _ = db.delete_rows_no_wal(table_name, where_clause.as_ref());
                let rebuilt = {
                    let mut pks = HashSet::new();
                    if let Some(table) = db.tables.get(table_name) {
                        for row in &table.rows {
                            if let Some(pk) = row.values.first() {
                                pks.insert(pk.clone());
                            }
                        }
                    }
                    pks
                };
                if let Some(ref mut index) = db.pk_index {
                    index.insert(table_name.clone(), rebuilt);
                }
            }
            WalEntry::CreateProcedure {
                name,
                parameters_json,
                body,
                ..
            } => {
                let params = serde_json::from_str(parameters_json).unwrap_or_default();
                let _ = db.create_procedure_no_wal(name.clone(), params, body.clone());
            }
            WalEntry::CreateFunction {
                name,
                parameters_json,
                return_type_json,
                body,
                ..
            } => {
                let params = serde_json::from_str(parameters_json).unwrap_or_default();
                if let Ok(ret_type) = serde_json::from_str(return_type_json) {
                    let _ = db.create_function_no_wal(name.clone(), params, ret_type, body.clone());
                }
            }
            WalEntry::Checkpoint { .. } => {}
        }
    }

    db.pk_index = None;
}
