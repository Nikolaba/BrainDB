use serde::{Deserialize, Serialize};
use serde_json::{json, Value as JsonValue};
use utoipa::ToSchema;

use crate::core::value::Value;
use crate::graph::model::Edge;
use crate::table::model::{Row, TableSchema};

/// Opaque agent session identifier.
pub type SessionId = String;

/// Opaque memory / row pointer used in working memory.
pub type MemoryId = Value;

pub const AGENT_EXPERIENCES_TABLE: &str = "agent.experiences";
pub const AGENT_EXPERIENCES_VECTOR: &str = "agent.experiences";
pub const AGENT_EXPERIENCES_GRAPH: &str = "agent.memory_links";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ToSchema)]
#[serde(rename_all = "PascalCase")]
pub enum Intent {
    Explore,
    Recall,
    Consolidate,
    Store,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ToSchema)]
pub struct EmotionalState {
    /// -1.0 (negative) … +1.0 (positive)
    pub valence: f32,
    /// 0.0 (calm) … 1.0 (aroused)
    pub arousal: f32,
    /// 0.0 (submissive) … 1.0 (dominant)
    pub dominance: f32,
    /// 0.0 (irrelevant) … 1.0 (critical)
    pub relevance: f32,
}

impl Default for EmotionalState {
    fn default() -> Self {
        Self {
            valence: 0.0,
            arousal: 0.0,
            dominance: 0.5,
            relevance: 0.5,
        }
    }
}

impl EmotionalState {
    pub fn clamp(mut self) -> Self {
        self.valence = self.valence.clamp(-1.0, 1.0);
        self.arousal = self.arousal.clamp(0.0, 1.0);
        self.dominance = self.dominance.clamp(0.0, 1.0);
        self.relevance = self.relevance.clamp(0.0, 1.0);
        self
    }

    /// Euclidean distance in emotion space (smaller = closer).
    pub fn distance(&self, other: &EmotionalState) -> f32 {
        let dv = self.valence - other.valence;
        let da = self.arousal - other.arousal;
        let dd = self.dominance - other.dominance;
        let dr = self.relevance - other.relevance;
        (dv * dv + da * da + dd * dd + dr * dr).sqrt()
    }

    /// Blend toward `delta` with weight in `[0, 1]`.
    pub fn apply_delta(&self, delta: &EmotionalState, weight: f32) -> EmotionalState {
        let w = weight.clamp(0.0, 1.0);
        EmotionalState {
            valence: self.valence + (delta.valence - self.valence) * w,
            arousal: self.arousal + (delta.arousal - self.arousal) * w,
            dominance: self.dominance + (delta.dominance - self.dominance) * w,
            relevance: self.relevance + (delta.relevance - self.relevance) * w,
        }
        .clamp()
    }

    /// Similarity score in `[0, 1]` (1 = identical).
    pub fn similarity(&self, other: &EmotionalState) -> f32 {
        let max_dist = 4.0_f32.sqrt(); // valence±2, others±1 worst-case ≈ √4…√7; use √4=2 as soft max
        (1.0 - (self.distance(other) / max_dist).min(1.0)).clamp(0.0, 1.0)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum QueryPayload {
    Sql(String),
    VectorSearch {
        collection: String,
        query_vector: Vec<f32>,
        k: usize,
    },
    GraphTraverse {
        graph: String,
        from_id: Value,
        relationship: String,
        depth: usize,
    },
    Nested {
        vector_query: Box<QueryPayload>,
        graph_query: Box<QueryPayload>,
        relational_filter: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ToSchema)]
pub struct AgentQuery {
    pub intent: Intent,
    pub emotional_state: EmotionalState,
    pub attention_focus: Vec<String>,
    pub context: Option<SessionId>,
    /// See docs/agent_api.md — Sql | VectorSearch | GraphTraverse | Nested.
    /// Not expanded in OpenAPI because Nested is recursive.
    #[schema(value_type = Object)]
    pub payload: QueryPayload,
    /// Optional database override (defaults to session / current DB).
    #[serde(default)]
    pub database: Option<String>,
    /// Preferred cluster node for read replicas (`X-BrainDB-Preferred-Node`).
    #[serde(default)]
    pub preferred_node: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ToSchema)]
pub struct MemoryRecord {
    pub source_table: String,
    #[schema(value_type = Object)]
    pub row_id: Value,
    pub data: JsonValue,
    pub emotional_tag: Option<EmotionalState>,
    pub relevance_score: f32,
    pub vector_distance: Option<f32>,
}

impl MemoryRecord {
    pub fn from_row_with_schema(
        source_table: &str,
        schema: &TableSchema,
        row: &Row,
        emotional_filter: Option<&EmotionalState>,
    ) -> Self {
        let pk_idx = schema
            .columns
            .iter()
            .position(|c| c.is_primary_key)
            .unwrap_or(0);
        let row_id = row
            .values
            .get(pk_idx)
            .cloned()
            .unwrap_or(Value::Null);

        let mut obj = serde_json::Map::new();
        for (col, value) in schema.columns.iter().zip(row.values.iter()) {
            obj.insert(col.name.clone(), value_to_plain_json(value));
        }

        let emotional_tag = extract_emotional_tag_from_json(&JsonValue::Object(obj.clone()));
        let relevance_score = match (emotional_filter, emotional_tag.as_ref()) {
            (Some(filter), Some(tag)) => filter.similarity(tag),
            (Some(filter), None) => filter.relevance * 0.5,
            (None, _) => 1.0,
        };

        Self {
            source_table: source_table.to_string(),
            row_id,
            data: JsonValue::Object(obj),
            emotional_tag,
            relevance_score,
            vector_distance: None,
        }
    }
}

impl From<&Row> for MemoryRecord {
    fn from(row: &Row) -> Self {
        let row_id = row.values.first().cloned().unwrap_or(Value::Null);
        let data = JsonValue::Array(row.values.iter().map(value_to_plain_json).collect());
        Self {
            source_table: String::new(),
            row_id,
            data,
            emotional_tag: None,
            relevance_score: 1.0,
            vector_distance: None,
        }
    }
}

impl From<Row> for MemoryRecord {
    fn from(row: Row) -> Self {
        MemoryRecord::from(&row)
    }
}

impl From<&Edge> for MemoryRecord {
    fn from(edge: &Edge) -> Self {
        let data = json!({
            "from_table": edge.from_table,
            "from_id": value_to_plain_json(&edge.from_id),
            "relationship": edge.relationship,
            "to_table": edge.to_table,
            "to_id": value_to_plain_json(&edge.to_id),
            "properties": edge.properties.iter().map(|(k, v)| (k.clone(), value_to_plain_json(v))).collect::<serde_json::Map<String, JsonValue>>(),
        });
        Self {
            source_table: edge.from_table.clone(),
            row_id: edge.from_id.clone(),
            data,
            emotional_tag: None,
            relevance_score: 1.0,
            vector_distance: None,
        }
    }
}

impl From<Edge> for MemoryRecord {
    fn from(edge: Edge) -> Self {
        MemoryRecord::from(&edge)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ToSchema)]
pub struct AgentResponse {
    pub memories: Vec<MemoryRecord>,
    pub emotional_coloring: EmotionalState,
    pub confidence: f32,
    pub suggested_actions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ToSchema)]
pub struct ExperiencePayload {
    pub session_id: SessionId,
    pub event_type: String,
    pub content: JsonValue,
    pub emotional_tag: EmotionalState,
    pub vector_embedding: Option<Vec<f32>>,
    /// Pairs of `(table_name, row_id)` — `row_id` accepts plain JSON numbers/strings.
    pub related_entities: Vec<(String, JsonValue)>,
    #[serde(default)]
    pub database: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ToSchema)]
pub struct StoreResult {
    #[schema(value_type = Object)]
    pub id: Value,
    pub table: String,
    pub vector_stored: bool,
    pub edges_created: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ToSchema)]
pub struct CreateSessionResponse {
    pub session_id: SessionId,
}

pub fn value_to_plain_json(value: &Value) -> JsonValue {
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

fn extract_emotional_tag_from_json(data: &JsonValue) -> Option<EmotionalState> {
    let obj = data.as_object()?;
    let valence = obj.get("valence").and_then(|v| v.as_f64()).map(|v| v as f32)?;
    let arousal = obj.get("arousal").and_then(|v| v.as_f64()).map(|v| v as f32)?;
    let dominance = obj
        .get("dominance")
        .and_then(|v| v.as_f64())
        .map(|v| v as f32)
        .unwrap_or(0.5);
    let relevance = obj
        .get("relevance")
        .and_then(|v| v.as_f64())
        .map(|v| v as f32)
        .unwrap_or(0.5);
    Some(
        EmotionalState {
            valence,
            arousal,
            dominance,
            relevance,
        }
        .clamp(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dto_roundtrip_agent_query() {
        let q = AgentQuery {
            intent: Intent::Recall,
            emotional_state: EmotionalState {
                valence: 0.3,
                arousal: 0.5,
                dominance: 0.4,
                relevance: 0.8,
            },
            attention_focus: vec!["users".into()],
            context: Some("sess-1".into()),
            payload: QueryPayload::Sql("SELECT * FROM demo.users".into()),
            database: Some("testN".into()),
            preferred_node: None,
        };
        let json = serde_json::to_string(&q).unwrap();
        let back: AgentQuery = serde_json::from_str(&json).unwrap();
        assert_eq!(q, back);
    }

    #[test]
    fn dto_roundtrip_nested_payload() {
        let payload = QueryPayload::Nested {
            vector_query: Box::new(QueryPayload::VectorSearch {
                collection: "demo.emb".into(),
                query_vector: vec![0.1, 0.2],
                k: 5,
            }),
            graph_query: Box::new(QueryPayload::GraphTraverse {
                graph: "demo.links".into(),
                from_id: Value::Int(1),
                relationship: "works_at".into(),
                depth: 1,
            }),
            relational_filter: "age > 20".into(),
        };
        let json = serde_json::to_value(&payload).unwrap();
        let back: QueryPayload = serde_json::from_value(json).unwrap();
        assert_eq!(payload, back);
    }

    #[test]
    fn memory_record_from_row_and_edge() {
        let row = Row {
            values: vec![Value::Int(7), Value::Varchar("Ada".into())],
        };
        let mem = MemoryRecord::from(&row);
        assert_eq!(mem.row_id, Value::Int(7));

        let edge = Edge {
            from_table: "demo.users".into(),
            from_id: Value::Int(1),
            relationship: "works_at".into(),
            to_table: "demo.companies".into(),
            to_id: Value::Int(9),
            properties: Default::default(),
        };
        let mem_e = MemoryRecord::from(&edge);
        assert_eq!(mem_e.source_table, "demo.users");
        assert_eq!(mem_e.row_id, Value::Int(1));
    }
}
