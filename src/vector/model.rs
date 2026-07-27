use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::core::value::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VectorEntry {
    pub table_ref: Option<String>,
    pub row_id: Option<Value>,
    pub vector: Vec<f32>,
    pub metadata: HashMap<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VectorCollection {
    pub name: String,
    pub dimension: usize,
    pub entries: Vec<VectorEntry>,
}

impl VectorCollection {
    pub fn new(name: String, dimension: usize) -> Self {
        Self {
            name,
            dimension,
            entries: Vec::new(),
        }
    }
}
