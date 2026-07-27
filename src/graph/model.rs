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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Graph {
    pub name: String,
    pub edges: Vec<Edge>,
}

impl Graph {
    pub fn new(name: String) -> Self {
        Self {
            name,
            edges: Vec::new(),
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
