use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

use crate::core::value::Value;
use crate::graph::model::Graph;
use crate::programmability::model::{Function, Procedure};
use crate::table::model::Table;
use crate::vector::model::VectorCollection;

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Database {
    pub name: String,
    pub tables: HashMap<String, Table>,
    pub graphs: HashMap<String, Graph>,
    pub vectors: HashMap<String, VectorCollection>,
    pub procedures: HashMap<String, Procedure>,
    pub functions: HashMap<String, Function>,
    #[serde(skip)]
    pub wal_path: Option<String>,
    /// Temporary PK index used during WAL replay for O(1) FK checks.
    #[serde(skip)]
    pub pk_index: Option<HashMap<String, HashSet<Value>>>,
}

impl Database {
    pub fn new(name: String) -> Self {
        Self {
            name,
            tables: HashMap::new(),
            graphs: HashMap::new(),
            vectors: HashMap::new(),
            procedures: HashMap::new(),
            functions: HashMap::new(),
            wal_path: None,
            pk_index: None,
        }
    }
}
