use std::collections::BTreeMap;
use std::fmt;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

pub type MemoryState = BTreeMap<String, JsonValue>;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SchemaObject {
    pub schema_id: String,
    pub entity_id: String,
    pub schema_version: u64,
    pub canonical_state: MemoryState,
    pub confidence_score: f64,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum DeltaOperation {
    Set { key: String, value: JsonValue },
    Remove { key: String },
}

impl DeltaOperation {
    pub fn set(key: impl Into<String>, value: JsonValue) -> Self {
        Self::Set {
            key: key.into(),
            value,
        }
    }

    pub fn remove(key: impl Into<String>) -> Self {
        Self::Remove { key: key.into() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DeltaEvent {
    pub delta_id: String,
    pub entity_id: String,
    pub schema_version_base: u64,
    pub sequence_number: u64,
    pub operations: Vec<DeltaOperation>,
    pub created_at: DateTime<Utc>,
    pub importance_score: f64,
    pub confidence_score: f64,
    pub source_ref: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReconstructedState {
    pub entity_id: String,
    pub schema_version: u64,
    pub state: MemoryState,
    pub applied_delta_ids: Vec<String>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchemaDeltaError {
    EntityMismatch {
        expected_entity_id: String,
        actual_entity_id: String,
        delta_id: String,
    },
}

impl fmt::Display for SchemaDeltaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SchemaDeltaError::EntityMismatch {
                expected_entity_id,
                actual_entity_id,
                delta_id,
            } => write!(
                f,
                "Delta '{}' targets entity '{}' but schema belongs to '{}'.",
                delta_id, actual_entity_id, expected_entity_id
            ),
        }
    }
}

impl std::error::Error for SchemaDeltaError {}
