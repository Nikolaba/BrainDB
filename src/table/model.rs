use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ops::Range;

use crate::core::value::{DataType, Value};
use crate::parser::WhereCondition;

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

/// How the executor should read rows for a WHERE clause.
#[derive(Debug, Clone)]
pub enum ScanStrategy {
    /// No usable index — scan every row.
    FullTable,
    /// Equality on the primary-key column → O(1) lookup.
    PrimaryKeyLookup(Value),
    /// Reserved for future BTree / secondary indexes.
    #[allow(dead_code)]
    IndexRange(Range<Value>),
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

    /// Choose an access path for a WHERE predicate (index-aware SELECT).
    pub fn scan_strategy(&self, where_cond: Option<&WhereCondition>) -> ScanStrategy {
        let Some(cond) = where_cond else {
            return ScanStrategy::FullTable;
        };
        if cond.operator != "=" {
            return ScanStrategy::FullTable;
        }

        let Some(col_idx) = self
            .schema
            .columns
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case(&cond.column))
        else {
            return ScanStrategy::FullTable;
        };

        if col_idx != self.pk_column_index() {
            return ScanStrategy::FullTable;
        }

        let col_type = &self.schema.columns[col_idx].data_type;
        let key = Value::from_string(&cond.value, col_type);
        ScanStrategy::PrimaryKeyLookup(key)
    }

    /// Materialize rows for a chosen scan strategy (+ optional residual filter).
    pub fn collect_rows_for_scan(
        &self,
        strategy: &ScanStrategy,
        where_cond: Option<&WhereCondition>,
    ) -> Vec<Vec<String>> {
        match strategy {
            ScanStrategy::PrimaryKeyLookup(key) => {
                if let Some(row_idx) = self.lookup_by_pk(key) {
                    self.rows
                        .get(row_idx)
                        .map(|row| {
                            vec![row
                                .values
                                .iter()
                                .map(|v| format!("{:?}", v))
                                .collect::<Vec<_>>()]
                        })
                        .unwrap_or_default()
                } else {
                    vec![]
                }
            }
            ScanStrategy::FullTable | ScanStrategy::IndexRange(_) => {
                let Some(cond) = where_cond else {
                    return self
                        .rows
                        .iter()
                        .map(|row| row.values.iter().map(|v| format!("{:?}", v)).collect())
                        .collect();
                };
                let Some(col_idx) = self
                    .schema
                    .columns
                    .iter()
                    .position(|c| c.name.eq_ignore_ascii_case(&cond.column))
                else {
                    return self
                        .rows
                        .iter()
                        .map(|row| row.values.iter().map(|v| format!("{:?}", v)).collect())
                        .collect();
                };
                let col_type = &self.schema.columns[col_idx].data_type;
                let target = Value::from_string(&cond.value, col_type);
                self.rows
                    .iter()
                    .filter(|row| {
                        row.values
                            .get(col_idx)
                            .map(|val| val.compare(&cond.operator, &target))
                            .unwrap_or(false)
                    })
                    .map(|row| row.values.iter().map(|v| format!("{:?}", v)).collect())
                    .collect()
            }
        }
    }
}
