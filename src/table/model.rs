use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::core::value::{DataType, Value};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Column {
    pub name: String,
    pub data_type: DataType,
    pub is_primary_key: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TableSchema {
    pub name: String,
    pub columns: Vec<Column>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Row {
    pub values: Vec<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Table {
    pub schema: TableSchema,
    pub rows: Vec<Row>,
    /// Primary-key lookup: column 0 value → row index. Rebuilt after load.
    #[serde(skip)]
    pub pk_index: HashMap<Value, usize>,
}

impl Table {
    pub fn new(schema: TableSchema) -> Self {
        Self {
            schema,
            rows: Vec::new(),
            pk_index: HashMap::new(),
        }
    }

    pub fn pk_column_index(&self) -> usize {
        self.schema
            .columns
            .iter()
            .position(|c| c.is_primary_key)
            .unwrap_or(0)
    }

    pub fn rebuild_pk_index(&mut self) {
        self.pk_index.clear();
        let pk_idx = self.pk_column_index();
        for (row_idx, row) in self.rows.iter().enumerate() {
            if let Some(pk) = row.values.get(pk_idx) {
                self.pk_index.insert(pk.clone(), row_idx);
            }
        }
    }

    pub fn index_inserted_row(&mut self, row_idx: usize) {
        let pk_idx = self.pk_column_index();
        if let Some(row) = self.rows.get(row_idx) {
            if let Some(pk) = row.values.get(pk_idx) {
                self.pk_index.insert(pk.clone(), row_idx);
            }
        }
    }

    pub fn lookup_by_pk(&self, pk: &Value) -> Option<usize> {
        self.pk_index.get(pk).copied()
    }
}
