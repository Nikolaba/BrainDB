use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::core::value::Value;
use crate::vector::hnsw_index::HnswIndex;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VectorEntry {
    pub table_ref: Option<String>,
    pub row_id: Option<Value>,
    pub vector: Vec<f32>,
    pub metadata: HashMap<String, Value>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct VectorCollection {
    pub name: String,
    pub dimension: usize,
    pub entries: Vec<VectorEntry>,
    /// Approximate NN index; rebuilt after load / clone.
    #[serde(skip)]
    pub hnsw: Option<HnswIndex>,
}

impl Clone for VectorCollection {
    fn clone(&self) -> Self {
        let mut cloned = Self {
            name: self.name.clone(),
            dimension: self.dimension,
            entries: self.entries.clone(),
            hnsw: None,
        };
        cloned.rebuild_hnsw();
        cloned
    }
}

impl VectorCollection {
    pub fn new(name: String, dimension: usize) -> Self {
        Self {
            name,
            dimension,
            entries: Vec::new(),
            hnsw: Some(HnswIndex::new(64)),
        }
    }

    pub fn rebuild_hnsw(&mut self) {
        let index = HnswIndex::new(self.entries.len().max(64));
        for (id, entry) in self.entries.iter().enumerate() {
            index.insert(&entry.vector, id);
        }
        self.hnsw = Some(index);
    }

    pub fn index_inserted_vector(&mut self, entry_idx: usize) {
        if self.hnsw.is_none() {
            self.rebuild_hnsw();
            return;
        }
        if let (Some(index), Some(entry)) = (self.hnsw.as_ref(), self.entries.get(entry_idx)) {
            index.insert(&entry.vector, entry_idx);
        }
    }
}
