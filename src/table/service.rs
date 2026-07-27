use crate::core::value::Value;
use crate::database::state::Database;
use crate::storage::wal::{WalEntry, WalWriter};
use crate::table::model::{Row, Table, TableSchema};

impl Database {
    pub(crate) fn wal_append(&self, entry: &WalEntry) {
        if let Some(ref path) = self.wal_path {
            match WalWriter::open(path) {
                Ok(mut w) => {
                    if let Err(e) = w.append(entry) {
                        eprintln!("[WAL] Failed to append entry: {}", e);
                    }
                }
                Err(e) => eprintln!("[WAL] Failed to open WAL '{}': {}", path, e),
            }
        }
    }

    /// Rebuild runtime indexes after snapshot load (serde skips them).
    pub fn rebuild_runtime_indexes(&mut self) {
        for table in self.tables.values_mut() {
            table.rebuild_pk_index();
        }
        for graph in self.graphs.values_mut() {
            graph.rebuild_adjacency_index();
        }
        for collection in self.vectors.values_mut() {
            collection.rebuild_hnsw();
        }
    }

    pub fn create_table(&mut self, name: String, schema: TableSchema) -> Result<(), String> {
        let schema_json = serde_json::to_string(&schema)
            .map_err(|e| format!("Failed to serialise schema: {}", e))?;
        self.wal_append(&WalEntry::CreateTable {
            database: self.name.clone(),
            name: name.clone(),
            schema_json,
        });
        self.create_table_no_wal(name, schema)
    }

    pub fn create_table_no_wal(&mut self, name: String, schema: TableSchema) -> Result<(), String> {
        if self.tables.contains_key(&name) {
            return Err(format!("Table '{}' already exists", name));
        }
        self.tables.insert(name.clone(), Table::new(schema));
        Ok(())
    }

    pub fn insert_row(&mut self, table_name: &str, values: Vec<String>) -> Result<(), String> {
        self.wal_append(&WalEntry::InsertRow {
            database: self.name.clone(),
            table_name: table_name.to_string(),
            values: values.clone(),
        });
        self.insert_row_no_wal(table_name, values)
    }

    pub fn insert_row_no_wal(
        &mut self,
        table_name: &str,
        values: Vec<String>,
    ) -> Result<(), String> {
        let table = self
            .tables
            .get_mut(table_name)
            .ok_or_else(|| format!("Table '{}' not found", table_name))?;

        if values.len() != table.schema.columns.len() {
            return Err(format!(
                "Value count mismatch: expected {} values, got {}",
                table.schema.columns.len(),
                values.len()
            ));
        }

        let mut row_values = Vec::new();
        for (i, value_str) in values.iter().enumerate() {
            let col_type = &table.schema.columns[i].data_type;
            let value = Value::from_string(value_str, col_type);
            row_values.push(value);
        }

        table.rows.push(Row { values: row_values });
        let row_idx = table.rows.len() - 1;
        table.index_inserted_row(row_idx);
        Ok(())
    }

    pub fn drop_table(&mut self, table_name: &str) -> Result<(), String> {
        self.wal_append(&WalEntry::DropTable {
            database: self.name.clone(),
            name: table_name.to_string(),
        });
        self.drop_table_no_wal(table_name)
    }

    pub fn drop_table_no_wal(&mut self, table_name: &str) -> Result<(), String> {
        if self.tables.remove(table_name).is_some() {
            Ok(())
        } else {
            Err(format!("Table '{}' not found", table_name))
        }
    }

    pub fn truncate_table(&mut self, table_name: &str) -> Result<(), String> {
        self.wal_append(&WalEntry::TruncateTable {
            database: self.name.clone(),
            name: table_name.to_string(),
        });
        self.truncate_table_no_wal(table_name)
    }

    pub fn truncate_table_no_wal(&mut self, table_name: &str) -> Result<(), String> {
        let table = self
            .tables
            .get_mut(table_name)
            .ok_or_else(|| format!("Table '{}' not found", table_name))?;
        table.rows.clear();
        table.pk_index.clear();
        Ok(())
    }

    pub fn delete_rows(
        &mut self,
        table_name: &str,
        where_clause: Option<&crate::parser::WhereCondition>,
    ) -> Result<usize, String> {
        self.wal_append(&WalEntry::DeleteRows {
            database: self.name.clone(),
            table_name: table_name.to_string(),
            where_clause: where_clause.cloned(),
        });
        self.delete_rows_no_wal(table_name, where_clause)
    }

    pub fn delete_rows_no_wal(
        &mut self,
        table_name: &str,
        where_clause: Option<&crate::parser::WhereCondition>,
    ) -> Result<usize, String> {
        let table = self
            .tables
            .get_mut(table_name)
            .ok_or_else(|| format!("Table '{}' not found", table_name))?;

        let initial_len = table.rows.len();

        if let Some(cond) = where_clause {
            let col_idx = table
                .schema
                .columns
                .iter()
                .position(|c| c.name == cond.column)
                .ok_or_else(|| {
                    format!(
                        "Column '{}' not found in table '{}'",
                        cond.column, table.schema.name
                    )
                })?;

            let col_type = &table.schema.columns[col_idx].data_type;
            let target_val = Value::from_string(&cond.value, col_type);

            table.rows.retain(|row| {
                if let Some(val) = row.values.get(col_idx) {
                    !val.compare(&cond.operator, &target_val)
                } else {
                    true
                }
            });
            // Row indices change after retain — rebuild PK map.
            table.rebuild_pk_index();
        } else {
            table.rows.clear();
            table.pk_index.clear();
        }

        Ok(initial_len - table.rows.len())
    }

    pub fn get_table(&self, name: &str) -> Result<&Table, String> {
        self.tables
            .get(name)
            .ok_or_else(|| format!("Table '{}' not found", name))
    }

    pub fn get_table_mut(&mut self, name: &str) -> Result<&mut Table, String> {
        self.tables
            .get_mut(name)
            .ok_or_else(|| format!("Table '{}' not found", name))
    }

    pub(crate) fn validate_foreign_key(
        &self,
        table_name: &str,
        row_id: &Value,
    ) -> Result<(), String> {
        // Prefer ephemeral WAL-replay index when present (legacy path).
        if let Some(ref index) = self.pk_index {
            let exists = index
                .get(table_name)
                .map(|pks| pks.contains(row_id))
                .unwrap_or(false);
            return if exists {
                Ok(())
            } else {
                Err(format!(
                    "Foreign key violation: Row with id {:?} not found in table '{}'",
                    row_id, table_name
                ))
            };
        }

        let table = self.get_table(table_name)?;
        if table.lookup_by_pk(row_id).is_some() {
            Ok(())
        } else {
            Err(format!(
                "Foreign key violation: Row with id {:?} not found in table '{}'",
                row_id, table_name
            ))
        }
    }
}
