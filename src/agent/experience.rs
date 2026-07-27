use chrono::Utc;
use serde_json::{json, Value as JsonValue};

use crate::agent::dto::{
    value_to_plain_json, ExperiencePayload, StoreResult, AGENT_EXPERIENCES_GRAPH,
    AGENT_EXPERIENCES_TABLE, AGENT_EXPERIENCES_VECTOR,
};
use crate::agent::interface::AgentError;
use crate::agent::session::{Interaction, SessionManager};
use crate::core::value::{DataType, Value};
use crate::database::manager::DatabaseManager;
use crate::database::state::Database;
use crate::table::model::{Column, TableSchema};

pub fn store_experience(
    db_mgr: &mut DatabaseManager,
    sessions: &mut SessionManager,
    experience: ExperiencePayload,
) -> Result<StoreResult, AgentError> {
    let session = sessions
        .get_session(&experience.session_id)
        .ok_or_else(|| AgentError::SessionNotFound(experience.session_id.clone()))?;

    if let Some(ref db_name) = experience.database {
        session.database = Some(db_name.clone());
    }

    let db_name = experience
        .database
        .clone()
        .or_else(|| session.database.clone())
        .unwrap_or_else(|| db_mgr.config.current_database.clone());

    session.apply_emotional_delta(&experience.emotional_tag, 0.4);
    let emotion_snapshot = session.emotional_state.clone();

    let previous = db_mgr.config.current_database.clone();
    db_mgr.config.current_database = db_name.clone();

    let result = (|| {
        let db = db_mgr
            .databases
            .get_mut(&db_name)
            .ok_or_else(|| AgentError::DatabaseNotFound(db_name.clone()))?;

        ensure_agent_schema(db, experience.vector_embedding.as_ref())?;

        let next_id = next_experience_id(db);
        let content_str = experience.content.to_string();
        let created_at = Utc::now().to_rfc3339();

        db.insert_row(
            AGENT_EXPERIENCES_TABLE,
            vec![
                next_id.to_string(),
                experience.session_id.clone(),
                experience.event_type.clone(),
                content_str,
                experience.emotional_tag.valence.to_string(),
                experience.emotional_tag.arousal.to_string(),
                experience.emotional_tag.dominance.to_string(),
                experience.emotional_tag.relevance.to_string(),
                created_at,
            ],
        )
        .map_err(AgentError::Execution)?;

        let experience_value = Value::Int(next_id);
        let mut vector_stored = false;
        if let Some(embedding) = &experience.vector_embedding {
            ensure_vector_collection(db, embedding.len())?;
            db.insert_vector(
                AGENT_EXPERIENCES_VECTOR,
                Some(AGENT_EXPERIENCES_TABLE.to_string()),
                Some(experience_value.clone()),
                embedding.clone(),
            )
            .map_err(AgentError::Execution)?;
            vector_stored = true;
        }

        let mut edges_created = 0usize;
        for (table, id_json) in &experience.related_entities {
            let related_id = json_to_value(id_json);
            match db.insert_edge(
                AGENT_EXPERIENCES_GRAPH,
                AGENT_EXPERIENCES_TABLE,
                experience_value.clone(),
                "related_to",
                table,
                related_id,
            ) {
                Ok(()) => edges_created += 1,
                Err(err) => {
                    // Soft-fail individual edges so one bad FK does not drop the experience.
                    eprintln!(
                        "[agent] failed to link experience {} to {} {:?}: {}",
                        next_id, table, id_json, err
                    );
                }
            }
        }

        Ok(StoreResult {
            id: experience_value,
            table: AGENT_EXPERIENCES_TABLE.to_string(),
            vector_stored,
            edges_created,
        })
    })();

    db_mgr.config.current_database = previous;
    let store_result = result?;

    if let Some(session) = sessions.get_session(&experience.session_id) {
        session.working_memory.insert(0, store_result.id.clone());
        session.working_memory.truncate(7);
        session.interaction_history.push(Interaction {
            timestamp_unix_ms: crate::agent::service::unix_ms_public(),
            query: crate::agent::dto::AgentQuery {
                intent: crate::agent::dto::Intent::Store,
                emotional_state: experience.emotional_tag.clone(),
                attention_focus: vec![experience.event_type.clone()],
                context: Some(experience.session_id.clone()),
                payload: crate::agent::dto::QueryPayload::Sql(format!(
                    "SELECT * FROM {} WHERE id = {}",
                    AGENT_EXPERIENCES_TABLE,
                    match &store_result.id {
                        Value::Int(i) => i.to_string(),
                        other => format!("{:?}", other),
                    }
                )),
                database: Some(db_name),
                preferred_node: None,
            },
            response: crate::agent::dto::AgentResponse {
                memories: vec![crate::agent::dto::MemoryRecord {
                    source_table: AGENT_EXPERIENCES_TABLE.to_string(),
                    row_id: store_result.id.clone(),
                    data: json!({
                        "event_type": experience.event_type,
                        "content": experience.content,
                        "emotional_tag": experience.emotional_tag,
                    }),
                    emotional_tag: Some(experience.emotional_tag.clone()),
                    relevance_score: 1.0,
                    vector_distance: None,
                }],
                emotional_coloring: emotion_snapshot,
                confidence: 1.0,
                suggested_actions: vec!["Recall related entities via GraphTraverse".into()],
            },
            emotional_delta: experience.emotional_tag.clone(),
        });
    }

    Ok(store_result)
}

fn ensure_agent_schema(db: &mut Database, embedding: Option<&Vec<f32>>) -> Result<(), AgentError> {
    if !db.tables.contains_key(AGENT_EXPERIENCES_TABLE) {
        db.create_table(
            AGENT_EXPERIENCES_TABLE.to_string(),
            TableSchema {
                name: AGENT_EXPERIENCES_TABLE.to_string(),
                columns: vec![
                    Column {
                        name: "id".into(),
                        data_type: DataType::Int,
                        is_primary_key: true,
                    },
                    Column {
                        name: "session_id".into(),
                        data_type: DataType::Varchar(64),
                        is_primary_key: false,
                    },
                    Column {
                        name: "event_type".into(),
                        data_type: DataType::Varchar(64),
                        is_primary_key: false,
                    },
                    Column {
                        name: "content".into(),
                        data_type: DataType::Varchar(4000),
                        is_primary_key: false,
                    },
                    Column {
                        name: "valence".into(),
                        data_type: DataType::Float,
                        is_primary_key: false,
                    },
                    Column {
                        name: "arousal".into(),
                        data_type: DataType::Float,
                        is_primary_key: false,
                    },
                    Column {
                        name: "dominance".into(),
                        data_type: DataType::Float,
                        is_primary_key: false,
                    },
                    Column {
                        name: "relevance".into(),
                        data_type: DataType::Float,
                        is_primary_key: false,
                    },
                    Column {
                        name: "created_at".into(),
                        data_type: DataType::Varchar(64),
                        is_primary_key: false,
                    },
                ],
            },
        )
        .map_err(AgentError::Execution)?;
    }

    if !db.graphs.contains_key(AGENT_EXPERIENCES_GRAPH) {
        db.create_graph(AGENT_EXPERIENCES_GRAPH.to_string())
            .map_err(AgentError::Execution)?;
    }

    if let Some(vec) = embedding {
        ensure_vector_collection(db, vec.len())?;
    }

    Ok(())
}

fn ensure_vector_collection(db: &mut Database, dimension: usize) -> Result<(), AgentError> {
    if let Some(existing) = db.vectors.get(AGENT_EXPERIENCES_VECTOR) {
        if existing.dimension != dimension {
            return Err(AgentError::InvalidPayload(format!(
                "vector dimension mismatch: collection {} expects {}, got {}",
                AGENT_EXPERIENCES_VECTOR, existing.dimension, dimension
            )));
        }
        return Ok(());
    }
    db.create_vector_collection(AGENT_EXPERIENCES_VECTOR.to_string(), dimension)
        .map_err(AgentError::Execution)
}

fn next_experience_id(db: &Database) -> i32 {
    let Ok(table) = db.get_table(AGENT_EXPERIENCES_TABLE) else {
        return 1;
    };
    table
        .rows
        .iter()
        .filter_map(|row| match row.values.first() {
            Some(Value::Int(i)) => Some(*i),
            _ => None,
        })
        .max()
        .unwrap_or(0)
        + 1
}

pub fn json_to_value(value: &JsonValue) -> Value {
    match value {
        JsonValue::Null => Value::Null,
        JsonValue::Bool(b) => Value::Boolean(*b),
        JsonValue::Number(n) => {
            if let Some(i) = n.as_i64() {
                Value::Int(i as i32)
            } else if let Some(f) = n.as_f64() {
                Value::Float(f)
            } else {
                Value::Varchar(n.to_string())
            }
        }
        JsonValue::String(s) => Value::Varchar(s.clone()),
        JsonValue::Array(arr) => {
            // Accept tagged Value JSON: {"Int": 1} arrives as object, not array.
            // Arrays become debug string.
            Value::Varchar(JsonValue::Array(arr.clone()).to_string())
        }
        JsonValue::Object(map) => {
            if let Some(v) = map.get("Int").and_then(|x| x.as_i64()) {
                return Value::Int(v as i32);
            }
            if let Some(v) = map.get("Float").and_then(|x| x.as_f64()) {
                return Value::Float(v);
            }
            if let Some(v) = map.get("Varchar").and_then(|x| x.as_str()) {
                return Value::Varchar(v.to_string());
            }
            if let Some(v) = map.get("Boolean").and_then(|x| x.as_bool()) {
                return Value::Boolean(v);
            }
            Value::Varchar(json!(map).to_string())
        }
    }
}

#[allow(dead_code)]
pub fn value_debug(value: &Value) -> String {
    value_to_plain_json(value).to_string()
}
