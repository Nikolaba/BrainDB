use std::collections::{BTreeMap, HashMap};

use chrono::{Duration, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as JsonValue};

use crate::core::value::Value;
use crate::database::state::Database;
use crate::graph::model::Edge;
use crate::memory::model::{DeltaEvent, DeltaOperation, MemoryState, SchemaObject};
use crate::memory::retrieval::{evaluate_confidence_gate, ConfidenceGateConfig, RetrievalPath};
use crate::memory::scoring::{
    admit_retrieval_candidates_to_working_memory, rank_retrieval_candidates,
    RetrievalAdmissionConfig, RetrievalCandidate, RetrievalScoreInputs,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MemoryRuntimePlanRow {
    pub entity_id: String,
    pub memory_card: String,
    pub gate_path: String,
    pub top_retrieval_score: f64,
    pub admitted_ref_count: usize,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum MemoryTaskFocus {
    Company,
    Visited,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemoryTaskContext {
    pub account_id: String,
    pub focus: MemoryTaskFocus,
}

pub fn build_account_memory_runtime_rows(
    db: &Database,
    top_k: Option<usize>,
    task_context: Option<&MemoryTaskContext>,
) -> Result<Vec<MemoryRuntimePlanRow>, String> {
    let accounts = db.tables.get("users.accounts").ok_or_else(|| {
        "sys.memory_accounts requires table 'users.accounts' in the current database.".to_string()
    })?;
    let account_id_idx = find_column_index(accounts, "id")?;
    let account_name_idx = find_column_index(accounts, "name")?;
    let account_age_idx = find_column_index(accounts, "age")?;

    let companies_by_id = build_value_lookup(db, "companies.list", "id", "name");
    let locations_by_id = build_value_lookup(db, "places.locations", "id", "name");
    let graph = db.graphs.get("social.relationships");
    let base_time = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();

    let mut rows = Vec::new();
    for (row_index, row) in accounts.rows.iter().enumerate() {
        let account_id_value = row
            .values
            .get(account_id_idx)
            .cloned()
            .ok_or_else(|| "users.accounts row is missing the 'id' value.".to_string())?;
        let account_id = value_key(&account_id_value);
        let account_name = row
            .values
            .get(account_name_idx)
            .map(value_text)
            .ok_or_else(|| "users.accounts row is missing the 'name' value.".to_string())?;
        let account_age_value = row
            .values
            .get(account_age_idx)
            .cloned()
            .ok_or_else(|| "users.accounts row is missing the 'age' value.".to_string())?;
        let entity_id = format!("users.accounts:{}", account_id);

        if task_context
            .map(|context| context.account_id != account_id)
            .unwrap_or(false)
        {
            continue;
        }

        let related_edges = graph
            .map(|graph| {
                graph
                    .edges
                    .iter()
                    .filter(|edge| {
                        edge.from_table.eq_ignore_ascii_case("users.accounts")
                            && value_key(&edge.from_id) == account_id
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let relevant_edges = filter_edges_for_task(&related_edges, task_context);
        if task_context.is_some() && relevant_edges.is_empty() {
            continue;
        }

        let schema_confidence = match task_context {
            Some(_) => 0.42,
            None if related_edges.len() > 1 => 0.72,
            None => 0.90,
        };
        let mut canonical_state: MemoryState = BTreeMap::new();
        canonical_state.insert("id".to_string(), value_to_json(&account_id_value));
        canonical_state.insert("name".to_string(), json!(account_name.clone()));
        canonical_state.insert("age".to_string(), value_to_json(&account_age_value));

        let schema = SchemaObject {
            schema_id: format!("schema:{}", entity_id),
            entity_id: entity_id.clone(),
            schema_version: 1,
            canonical_state,
            confidence_score: schema_confidence,
            updated_at: base_time + Duration::minutes(row_index as i64),
        };

        let deltas = relevant_edges
            .iter()
            .enumerate()
            .map(|(index, edge)| {
                edge_to_delta_event(
                    edge,
                    &entity_id,
                    schema.schema_version,
                    schema.updated_at,
                    index,
                    &companies_by_id,
                    &locations_by_id,
                )
            })
            .collect::<Vec<_>>();

        let chunk_refs = build_chunk_refs(&entity_id, &relevant_edges);
        let reconstructed = crate::memory::schema_delta::reconstruct_schema_state(&schema, &deltas)
            .map_err(|error| error.to_string())?;
        let gate = evaluate_confidence_gate(
            &schema,
            &deltas,
            &chunk_refs,
            &ConfidenceGateConfig::default(),
        );

        let candidates =
            build_retrieval_candidates(&schema, &deltas, &chunk_refs, &account_name, task_context);
        let ranked_candidates = rank_retrieval_candidates(&candidates);
        let top_retrieval_score = ranked_candidates
            .first()
            .map(|candidate| candidate.breakdown.total_score)
            .unwrap_or(0.0);
        let working_memory = admit_retrieval_candidates_to_working_memory(
            format!("session:{}", entity_id),
            &candidates,
            &RetrievalAdmissionConfig {
                min_score_threshold: 0.20,
                pointer_limit: 3,
            },
            schema.updated_at + Duration::minutes(1),
        )
        .map_err(|error| error.to_string())?;

        rows.push(MemoryRuntimePlanRow {
            entity_id,
            memory_card: build_memory_card(&reconstructed.state, task_context),
            gate_path: retrieval_path_label(&gate.path).to_string(),
            top_retrieval_score,
            admitted_ref_count: working_memory.pointers.len(),
        });
    }

    if top_k.is_some() || task_context.is_some() {
        rows.sort_by(|left, right| {
            right
                .top_retrieval_score
                .total_cmp(&left.top_retrieval_score)
                .then_with(|| left.entity_id.cmp(&right.entity_id))
        });
    }

    if let Some(limit) = top_k {
        rows.truncate(limit);
    }

    Ok(rows)
}

fn build_retrieval_candidates(
    schema: &SchemaObject,
    deltas: &[DeltaEvent],
    chunk_refs: &[String],
    account_name: &str,
    task_context: Option<&MemoryTaskContext>,
) -> Vec<RetrievalCandidate> {
    let mut candidates = vec![RetrievalCandidate::new(
        format!("schema:{}", schema.entity_id),
        format!("{} base profile", account_name),
        schema.updated_at,
        RetrievalScoreInputs {
            importance: 0.95,
            freshness: 0.88,
            recency_access: 0.85,
            confidence: schema.confidence_score,
            task_relevance: schema_task_relevance(task_context),
        },
    )];

    for delta in deltas {
        candidates.push(RetrievalCandidate::new(
            format!("delta:{}", delta.delta_id),
            delta_hint(delta),
            delta.created_at,
            RetrievalScoreInputs {
                importance: delta.importance_score,
                freshness: 0.72 + ((delta.sequence_number as f64 - 1.0) * 0.05),
                recency_access: 0.70 + ((delta.sequence_number as f64 - 1.0) * 0.04),
                confidence: delta.confidence_score,
                task_relevance: delta_task_relevance(delta, task_context),
            },
        ));
    }

    for chunk_ref in chunk_refs {
        candidates.push(RetrievalCandidate::new(
            format!("chunk:{}", chunk_ref),
            format!("Chunk summary {}", chunk_ref),
            schema.updated_at,
            RetrievalScoreInputs {
                importance: 0.68,
                freshness: 0.62,
                recency_access: 0.60,
                confidence: 0.74,
                task_relevance: chunk_task_relevance(chunk_ref, task_context),
            },
        ));
    }

    candidates
}

fn filter_edges_for_task<'a>(
    edges: &[&'a Edge],
    task_context: Option<&MemoryTaskContext>,
) -> Vec<&'a Edge> {
    match task_context.map(|context| &context.focus) {
        Some(MemoryTaskFocus::Company) => edges
            .iter()
            .copied()
            .filter(|edge| edge.relationship.eq_ignore_ascii_case("works_in"))
            .collect(),
        Some(MemoryTaskFocus::Visited) => edges
            .iter()
            .copied()
            .filter(|edge| edge.relationship.eq_ignore_ascii_case("visited"))
            .collect(),
        None => edges.to_vec(),
    }
}

fn build_chunk_refs(entity_id: &str, edges: &[&Edge]) -> Vec<String> {
    let mut refs = edges
        .iter()
        .map(|edge| format!("{}:{}", entity_id, edge.relationship.to_ascii_lowercase()))
        .collect::<Vec<_>>();
    refs.sort();
    refs.dedup();
    refs
}

fn edge_to_delta_event(
    edge: &Edge,
    entity_id: &str,
    schema_version_base: u64,
    base_time: chrono::DateTime<Utc>,
    index: usize,
    companies_by_id: &HashMap<String, String>,
    locations_by_id: &HashMap<String, String>,
) -> DeltaEvent {
    let relationship = edge.relationship.to_ascii_lowercase();
    let (key, value, importance_score, confidence_score) = match relationship.as_str() {
        "works_in" => (
            "company".to_string(),
            companies_by_id
                .get(&value_key(&edge.to_id))
                .cloned()
                .unwrap_or_else(|| value_key(&edge.to_id)),
            0.86,
            0.91,
        ),
        "visited" => (
            format!("visited_location_{}", index + 1),
            locations_by_id
                .get(&value_key(&edge.to_id))
                .cloned()
                .unwrap_or_else(|| value_key(&edge.to_id)),
            0.66,
            0.77,
        ),
        _ => (
            format!("relationship_{}", index + 1),
            format!(
                "{}:{}:{}",
                edge.relationship,
                edge.to_table,
                value_key(&edge.to_id)
            ),
            0.55,
            0.70,
        ),
    };

    DeltaEvent {
        delta_id: format!("{}:{}", entity_id, index + 1),
        entity_id: entity_id.to_string(),
        schema_version_base,
        sequence_number: (index + 1) as u64,
        operations: vec![DeltaOperation::set(key, json!(value))],
        created_at: base_time + Duration::seconds((index + 1) as i64),
        importance_score,
        confidence_score,
        source_ref: Some(format!(
            "graph:{}:{}",
            edge.relationship,
            value_key(&edge.to_id)
        )),
    }
}

fn build_value_lookup(
    db: &Database,
    table_name: &str,
    key_column: &str,
    value_column: &str,
) -> HashMap<String, String> {
    let Some(table) = db.tables.get(table_name) else {
        return HashMap::new();
    };
    let Ok(key_idx) = find_column_index(table, key_column) else {
        return HashMap::new();
    };
    let Ok(value_idx) = find_column_index(table, value_column) else {
        return HashMap::new();
    };

    table
        .rows
        .iter()
        .filter_map(|row| {
            let key = row.values.get(key_idx)?;
            let value = row.values.get(value_idx)?;
            Some((value_key(key), value_text(value)))
        })
        .collect()
}

fn find_column_index(table: &crate::table::model::Table, name: &str) -> Result<usize, String> {
    table
        .schema
        .columns
        .iter()
        .position(|column| column.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| {
            format!(
                "Table '{}' does not contain required column '{}'.",
                table.schema.name, name
            )
        })
}

fn delta_hint(delta: &DeltaEvent) -> String {
    delta
        .source_ref
        .clone()
        .unwrap_or_else(|| delta.delta_id.clone())
}

fn build_memory_card(state: &MemoryState, task_context: Option<&MemoryTaskContext>) -> String {
    let name = state
        .get("name")
        .and_then(json_value_text)
        .unwrap_or_else(|| "Unknown".to_string());
    if let Some(context) = task_context {
        return match context.focus {
            MemoryTaskFocus::Company => {
                let company = state
                    .get("company")
                    .and_then(json_value_text)
                    .unwrap_or_else(|| "unknown".to_string());
                format!("{}; company {}", name, company)
            }
            MemoryTaskFocus::Visited => {
                let mut visited_locations = state
                    .iter()
                    .filter(|(key, _)| key.starts_with("visited_location_"))
                    .filter_map(|(_, value)| json_value_text(value))
                    .collect::<Vec<_>>();
                visited_locations.sort();
                if let Some(first_location) = visited_locations.first() {
                    if visited_locations.len() == 1 {
                        format!("{}; visited {}", name, first_location)
                    } else {
                        format!(
                            "{}; visited {} (+{})",
                            name,
                            first_location,
                            visited_locations.len() - 1
                        )
                    }
                } else {
                    format!("{}; visited unknown", name)
                }
            }
        };
    }

    let age = state
        .get("age")
        .and_then(json_value_text)
        .unwrap_or_else(|| "?".to_string());

    let mut parts = vec![name, format!("age {}", age)];
    if let Some(company) = state.get("company").and_then(json_value_text) {
        parts.push(format!("company {}", company));
    }

    let mut visited_locations = state
        .iter()
        .filter(|(key, _)| key.starts_with("visited_location_"))
        .filter_map(|(_, value)| json_value_text(value))
        .collect::<Vec<_>>();
    visited_locations.sort();
    if let Some(first_location) = visited_locations.first() {
        if visited_locations.len() == 1 {
            parts.push(format!("visited {}", first_location));
        } else {
            parts.push(format!(
                "visited {} (+{})",
                first_location,
                visited_locations.len() - 1
            ));
        }
    }

    parts.join("; ")
}

fn schema_task_relevance(task_context: Option<&MemoryTaskContext>) -> f64 {
    match task_context {
        Some(_) => 0.24,
        None => 0.95,
    }
}

fn delta_task_relevance(delta: &DeltaEvent, task_context: Option<&MemoryTaskContext>) -> f64 {
    match task_context.map(|context| &context.focus) {
        Some(MemoryTaskFocus::Company) => {
            if delta_affinity(delta) == Some(MemoryTaskFocus::Company) {
                0.99
            } else {
                0.18
            }
        }
        Some(MemoryTaskFocus::Visited) => {
            if delta_affinity(delta) == Some(MemoryTaskFocus::Visited) {
                0.99
            } else {
                0.18
            }
        }
        None => 0.84,
    }
}

fn chunk_task_relevance(chunk_ref: &str, task_context: Option<&MemoryTaskContext>) -> f64 {
    match task_context.map(|context| &context.focus) {
        Some(MemoryTaskFocus::Company) => {
            if chunk_ref.ends_with(":works_in") {
                0.86
            } else {
                0.18
            }
        }
        Some(MemoryTaskFocus::Visited) => {
            if chunk_ref.ends_with(":visited") {
                0.86
            } else {
                0.18
            }
        }
        None => 0.78,
    }
}

fn delta_affinity(delta: &DeltaEvent) -> Option<MemoryTaskFocus> {
    let source_ref = delta.source_ref.as_deref().unwrap_or_default();
    if source_ref.contains("works_in") || delta_has_key(delta, "company") {
        Some(MemoryTaskFocus::Company)
    } else if source_ref.contains("visited")
        || delta.operations.iter().any(|operation| match operation {
            DeltaOperation::Set { key, .. } | DeltaOperation::Remove { key } => {
                key.starts_with("visited_location_")
            }
        })
    {
        Some(MemoryTaskFocus::Visited)
    } else {
        None
    }
}

fn delta_has_key(delta: &DeltaEvent, key: &str) -> bool {
    delta.operations.iter().any(|operation| match operation {
        DeltaOperation::Set {
            key: operation_key, ..
        }
        | DeltaOperation::Remove { key: operation_key } => operation_key.eq_ignore_ascii_case(key),
    })
}

fn retrieval_path_label(path: &RetrievalPath) -> &'static str {
    match path {
        RetrievalPath::SchemaOnly => "schema_only",
        RetrievalPath::SchemaPlusDeltas { .. } => "schema_plus_deltas",
        RetrievalPath::SchemaPlusChunks { .. } => "schema_plus_chunks",
        RetrievalPath::FullRetrieval => "full_retrieval",
    }
}

fn value_text(value: &Value) -> String {
    match value {
        Value::Int(v) => v.to_string(),
        Value::Float(v) => v.to_string(),
        Value::Varchar(v) => v.clone(),
        Value::Boolean(v) => v.to_string(),
        Value::Date(v) => v.clone(),
        Value::Datetime(v) => v.clone(),
        Value::Image(v) => v.clone(),
        Value::Vector(v) => format!("{:?}", v),
        Value::Null => "NULL".to_string(),
    }
}

fn value_key(value: &Value) -> String {
    value_text(value)
}

fn value_to_json(value: &Value) -> JsonValue {
    match value {
        Value::Int(v) => json!(v),
        Value::Float(v) => json!(v),
        Value::Varchar(v) => json!(v),
        Value::Boolean(v) => json!(v),
        Value::Date(v) => json!(v),
        Value::Datetime(v) => json!(v),
        Value::Image(v) => json!(v),
        Value::Vector(v) => json!(v),
        Value::Null => JsonValue::Null,
    }
}

fn json_value_text(value: &JsonValue) -> Option<String> {
    match value {
        JsonValue::Null => None,
        JsonValue::String(v) => Some(v.clone()),
        JsonValue::Number(v) => Some(v.to_string()),
        JsonValue::Bool(v) => Some(v.to_string()),
        _ => Some(value.to_string()),
    }
}
