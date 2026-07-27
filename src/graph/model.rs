use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

use crate::core::value::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    pub properties: HashMap<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Edge {
    pub from_table: String,
    pub from_id: Value,
    pub relationship: String,
    pub to_table: String,
    pub to_id: Value,
    pub properties: HashMap<String, Value>,
}

/// Adjacency key: (node id, relationship type) → edge indices.
pub type AdjKey = (Value, String);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Graph {
    pub name: String,
    pub edges: Vec<Edge>,
    /// Outgoing edges: (from_id, relationship) → edge indices.
    #[serde(skip)]
    pub fwd_index: HashMap<AdjKey, Vec<usize>>,
    /// Incoming edges: (to_id, relationship) → edge indices.
    #[serde(skip)]
    pub rev_index: HashMap<AdjKey, Vec<usize>>,
}

impl Graph {
    pub fn new(name: String) -> Self {
        Self {
            name,
            edges: Vec::new(),
            fwd_index: HashMap::new(),
            rev_index: HashMap::new(),
        }
    }

    pub fn rebuild_adjacency_index(&mut self) {
        self.fwd_index.clear();
        self.rev_index.clear();
        for (idx, edge) in self.edges.iter().enumerate() {
            self.fwd_index
                .entry((edge.from_id.clone(), edge.relationship.clone()))
                .or_default()
                .push(idx);
            self.rev_index
                .entry((edge.to_id.clone(), edge.relationship.clone()))
                .or_default()
                .push(idx);
        }
    }

    pub fn index_inserted_edge(&mut self, edge_idx: usize) {
        if let Some(edge) = self.edges.get(edge_idx) {
            let from_key = (edge.from_id.clone(), edge.relationship.clone());
            let to_key = (edge.to_id.clone(), edge.relationship.clone());
            self.fwd_index.entry(from_key).or_default().push(edge_idx);
            self.rev_index.entry(to_key).or_default().push(edge_idx);
        }
    }

    pub fn node_count(&self) -> usize {
        let mut nodes = HashSet::new();
        for edge in &self.edges {
            nodes.insert(format!("{}::{:?}", edge.from_table, edge.from_id));
            nodes.insert(format!("{}::{:?}", edge.to_table, edge.to_id));
        }
        nodes.len()
    }
}
