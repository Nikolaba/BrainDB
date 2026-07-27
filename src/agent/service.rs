use serde_json::{json, Value as JsonValue};
use std::collections::{HashSet, VecDeque};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::agent::dto::{
    value_to_plain_json, AgentQuery, AgentResponse, EmotionalState, Intent, MemoryRecord,
    QueryPayload, SessionId,
};
use crate::agent::interface::{AgentError, AgentInterface};
use crate::agent::session::{Interaction, SessionManager};
use crate::core::value::Value;
use crate::database::manager::DatabaseManager;
use crate::database::state::Database;
use crate::execution::executor::execute_sql;
use crate::table::model::Table;

/// Runtime that implements [`AgentInterface`] over BrainDB + sessions.
pub struct AgentRuntime<'a> {
    pub db_mgr: &'a mut DatabaseManager,
    pub sessions: &'a mut SessionManager,
}

impl AgentInterface for AgentRuntime<'_> {
    fn create_session(&mut self) -> SessionId {
        self.sessions.create_session()
    }

    fn query(&mut self, query: AgentQuery) -> Result<AgentResponse, AgentError> {
        execute_agent_query(self.db_mgr, self.sessions, query)
    }

    fn store_experience(
        &mut self,
        experience: crate::agent::dto::ExperiencePayload,
    ) -> Result<crate::agent::dto::StoreResult, AgentError> {
        crate::agent::experience::store_experience(self.db_mgr, self.sessions, experience)
    }
}

pub fn execute_agent_query(
    db_mgr: &mut DatabaseManager,
    sessions: &mut SessionManager,
    query: AgentQuery,
) -> Result<AgentResponse, AgentError> {
    let session_id = query
        .context
        .clone()
        .ok_or_else(|| AgentError::InvalidPayload("context (session_id) is required".into()))?;

    let session_emotion = {
        let session = sessions
            .get_session(&session_id)
            .ok_or_else(|| AgentError::SessionNotFound(session_id.clone()))?;
        if let Some(ref db_name) = query.database {
            session.database = Some(db_name.clone());
        }
        // Blend inbound agent emotion into session state.
        session.apply_emotional_delta(&query.emotional_state, 0.25);
        session.emotional_state.clone()
    };

    let db_name = resolve_database(db_mgr, &query.database, sessions, &session_id)?;
    let previous = db_mgr.config.current_database.clone();
    db_mgr.config.current_database = db_name.clone();

    let emotional_filter = &session_emotion;
    let result = (|| -> Result<Vec<MemoryRecord>, AgentError> {
        let db = db_mgr
            .databases
            .get(&db_name)
            .ok_or_else(|| AgentError::DatabaseNotFound(db_name.clone()))?;
        match &query.payload {
            QueryPayload::Sql(sql) => run_sql(db_mgr, sql, emotional_filter),
            QueryPayload::VectorSearch {
                collection,
                query_vector,
                k,
            } => run_vector_search(db, collection, query_vector, *k, emotional_filter),
            QueryPayload::GraphTraverse {
                graph,
                from_id,
                relationship,
                depth,
            } => run_graph_traverse(db, graph, from_id, relationship, *depth, emotional_filter),
            QueryPayload::Nested {
                vector_query,
                graph_query,
                relational_filter,
            } => run_nested(
                db_mgr,
                &db_name,
                vector_query,
                graph_query,
                relational_filter,
                emotional_filter,
            ),
        }
    })();

    db_mgr.config.current_database = previous;
    let mut memories = result?;

    memories.sort_by(|a, b| {
        b.relevance_score
            .partial_cmp(&a.relevance_score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let confidence = calculate_confidence(&memories);
    let suggested_actions = generate_suggestions(&query.intent, &memories);

    let response = AgentResponse {
        memories: memories.iter().take(20).cloned().collect(),
        emotional_coloring: session_emotion.clone(),
        confidence,
        suggested_actions,
    };

    if let Some(session) = sessions.get_session(&session_id) {
        session.set_working_memory(response.memories.iter().map(|m| m.row_id.clone()));
        session.interaction_history.push(Interaction {
            timestamp_unix_ms: unix_ms(),
            query: query.clone(),
            response: response.clone(),
            emotional_delta: query.emotional_state.clone(),
        });
        // Cap history
        if session.interaction_history.len() > 100 {
            let drain = session.interaction_history.len() - 100;
            session.interaction_history.drain(0..drain);
        }
    }

    Ok(response)
}

fn resolve_database(
    db_mgr: &DatabaseManager,
    query_db: &Option<String>,
    sessions: &SessionManager,
    session_id: &SessionId,
) -> Result<String, AgentError> {
    if let Some(name) = query_db {
        return Ok(name.clone());
    }
    if let Some(session) = sessions.get_session_ref(session_id) {
        if let Some(ref name) = session.database {
            return Ok(name.clone());
        }
    }
    Ok(db_mgr.config.current_database.clone())
}

fn run_sql(
    db_mgr: &mut DatabaseManager,
    sql: &str,
    emotional_filter: &EmotionalState,
) -> Result<Vec<MemoryRecord>, AgentError> {
    let exec = execute_sql(db_mgr, sql);
    if !exec.success {
        return Err(AgentError::Execution(exec.message));
    }
    let columns = exec.columns.unwrap_or_default();
    let rows = exec.rows.unwrap_or_default();
    let mut memories = Vec::with_capacity(rows.len());
    for row in rows {
        let mut obj = serde_json::Map::new();
        for (i, col) in columns.iter().enumerate() {
            let cell = row.get(i).cloned().unwrap_or_default();
            obj.insert(col.clone(), json_cell(&cell));
        }
        let data = JsonValue::Object(obj);
        let row_id = row
            .first()
            .map(|s| parse_loose_value(s))
            .unwrap_or(Value::Null);
        let emotional_tag = extract_tag(&data);
        let relevance_score = score_memory(emotional_filter, emotional_tag.as_ref(), None);
        let source_table = infer_table_from_sql(sql);
        memories.push(MemoryRecord {
            source_table,
            row_id,
            data,
            emotional_tag,
            relevance_score,
            vector_distance: None,
        });
    }
    Ok(memories)
}

fn run_vector_search(
    db: &Database,
    collection: &str,
    query_vector: &[f32],
    k: usize,
    emotional_filter: &EmotionalState,
) -> Result<Vec<MemoryRecord>, AgentError> {
    let hits = db
        .find_similar_vectors(collection, query_vector, Some(k.max(1)))
        .map_err(AgentError::Execution)?;

    let mut memories = Vec::with_capacity(hits.len());
    for (score, entry) in hits {
        let distance = 1.0 - score;
        let source_table = entry
            .table_ref
            .clone()
            .unwrap_or_else(|| collection.to_string());
        let row_id = entry.row_id.clone().unwrap_or(Value::Null);

        let mut data = serde_json::Map::new();
        data.insert("collection".into(), json!(collection));
        data.insert("similarity".into(), json!(score));
        if let Some(ref table) = entry.table_ref {
            data.insert("table_ref".into(), json!(table));
        }
        data.insert("row_id".into(), value_to_plain_json(&row_id));

        // Enrich from relational row when possible.
        if let (Some(table_name), Some(id)) = (&entry.table_ref, &entry.row_id) {
            if let Ok(table) = db.get_table(table_name) {
                if let Some(row) = lookup_row(table, id) {
                    let mem = MemoryRecord::from_row_with_schema(
                        table_name,
                        &table.schema,
                        row,
                        Some(emotional_filter),
                    );
                    memories.push(MemoryRecord {
                        vector_distance: Some(distance),
                        relevance_score: score_memory(
                            emotional_filter,
                            mem.emotional_tag.as_ref(),
                            Some(score),
                        ),
                        ..mem
                    });
                    continue;
                }
            }
        }

        let relevance_score = score_memory(emotional_filter, None, Some(score));
        memories.push(MemoryRecord {
            source_table,
            row_id,
            data: JsonValue::Object(data),
            emotional_tag: None,
            relevance_score,
            vector_distance: Some(distance),
        });
    }
    Ok(memories)
}

fn run_graph_traverse(
    db: &Database,
    graph: &str,
    from_id: &Value,
    relationship: &str,
    depth: usize,
    emotional_filter: &EmotionalState,
) -> Result<Vec<MemoryRecord>, AgentError> {
    let max_depth = depth.max(1);
    let mut visited: HashSet<(String, Value)> = HashSet::new();
    let mut queue: VecDeque<(Value, usize)> = VecDeque::new();
    queue.push_back((from_id.clone(), 0));
    let mut memories = Vec::new();

    while let Some((node_id, d)) = queue.pop_front() {
        if d >= max_depth {
            continue;
        }
        let related = db
            .find_related_nodes(graph, relationship, &node_id)
            .map_err(AgentError::Execution)?;
        for (table_name, related_id) in related {
            let key = (table_name.to_string(), related_id.clone());
            if !visited.insert(key.clone()) {
                continue;
            }
            if let Ok(table) = db.get_table(table_name) {
                if let Some(row) = lookup_row(table, &related_id) {
                    let mut mem = MemoryRecord::from_row_with_schema(
                        table_name,
                        &table.schema,
                        row,
                        Some(emotional_filter),
                    );
                    mem.relevance_score *= 1.0 / (1.0 + d as f32);
                    memories.push(mem);
                } else {
                    memories.push(MemoryRecord {
                        source_table: table_name.to_string(),
                        row_id: related_id.clone(),
                        data: json!({
                            "graph": graph,
                            "relationship": relationship,
                            "id": value_to_plain_json(&related_id),
                            "depth": d + 1,
                        }),
                        emotional_tag: None,
                        relevance_score: emotional_filter.relevance * (1.0 / (1.0 + d as f32)),
                        vector_distance: None,
                    });
                }
            }
            if d + 1 < max_depth {
                queue.push_back((related_id, d + 1));
            }
        }
    }
    Ok(memories)
}

fn run_nested(
    db_mgr: &mut DatabaseManager,
    db_name: &str,
    vector_query: &QueryPayload,
    graph_query: &QueryPayload,
    relational_filter: &str,
    emotional_filter: &EmotionalState,
) -> Result<Vec<MemoryRecord>, AgentError> {
    let db = db_mgr
        .databases
        .get(db_name)
        .ok_or_else(|| AgentError::DatabaseNotFound(db_name.to_string()))?;

    let vector_hits = match vector_query {
        QueryPayload::VectorSearch {
            collection,
            query_vector,
            k,
        } => run_vector_search(db, collection, query_vector, *k, emotional_filter)?,
        other => {
            return Err(AgentError::InvalidPayload(format!(
                "nested.vector_query must be VectorSearch, got {other:?}"
            )))
        }
    };

    let (graph, relationship, depth) = match graph_query {
        QueryPayload::GraphTraverse {
            graph,
            relationship,
            depth,
            ..
        } => (graph.clone(), relationship.clone(), *depth),
        other => {
            return Err(AgentError::InvalidPayload(format!(
                "nested.graph_query must be GraphTraverse, got {other:?}"
            )))
        }
    };

    let mut memories = Vec::new();
    for seed in vector_hits {
        let db = db_mgr
            .databases
            .get(db_name)
            .ok_or_else(|| AgentError::DatabaseNotFound(db_name.to_string()))?;
        let traversed = run_graph_traverse(
            db,
            &graph,
            &seed.row_id,
            &relationship,
            depth.max(1),
            emotional_filter,
        )?;
        for mut mem in traversed {
            if !relational_filter.trim().is_empty() {
                // Soft filter: boost when filter tokens appear in data JSON.
                let hay = mem.data.to_string().to_lowercase();
                let needle = relational_filter.to_lowercase();
                if !hay.contains(needle.trim()) {
                    // Keep but demote; full SQL filter would need a temp view.
                    mem.relevance_score *= 0.35;
                } else {
                    mem.relevance_score = (mem.relevance_score + 0.2).min(1.0);
                }
            }
            if let Some(dist) = seed.vector_distance {
                mem.vector_distance = Some(dist);
            }
            memories.push(mem);
        }
    }

    if !relational_filter.trim().is_empty() && memories.is_empty() {
        // Fallback: run filter as SQL WHERE fragment on attention tables is not available;
        // attempt SELECT if it looks like a full statement.
        if relational_filter.to_lowercase().contains("select") {
            return run_sql(db_mgr, relational_filter, emotional_filter);
        }
    }

    Ok(memories)
}

fn lookup_row<'a>(table: &'a Table, id: &Value) -> Option<&'a crate::table::model::Row> {
    if let Some(&idx) = table.pk_index.get(id) {
        return table.rows.get(idx);
    }
    let pk = table.pk_column_index();
    table.rows.iter().find(|r| r.values.get(pk) == Some(id))
}

fn score_memory(
    filter: &EmotionalState,
    tag: Option<&EmotionalState>,
    vector_score: Option<f32>,
) -> f32 {
    let emotion = match tag {
        Some(t) => filter.similarity(t),
        None => 0.45 + 0.2 * filter.relevance,
    };
    match vector_score {
        Some(vs) => (0.55 * vs.clamp(0.0, 1.0) + 0.45 * emotion).clamp(0.0, 1.0),
        None => emotion.clamp(0.0, 1.0),
    }
}

fn calculate_confidence(memories: &[MemoryRecord]) -> f32 {
    if memories.is_empty() {
        return 0.0;
    }
    let sum: f32 = memories.iter().take(10).map(|m| m.relevance_score).sum();
    let n = memories.len().min(10) as f32;
    (sum / n).clamp(0.0, 1.0)
}

fn generate_suggestions(intent: &Intent, memories: &[MemoryRecord]) -> Vec<String> {
    let mut out = Vec::new();
    match intent {
        Intent::Explore => out.push("Widen attention_focus or raise k for VectorSearch".into()),
        Intent::Recall => out.push("Store a consolidating experience if confidence is high".into()),
        Intent::Consolidate => out.push("Run Consolidate during low-arousal window".into()),
        Intent::Store => out.push("POST /api/agent/experience with related_entities".into()),
    }
    if memories.is_empty() {
        out.push("No memories matched — try Explore with a broader payload".into());
    } else if memories[0].relevance_score > 0.8 {
        out.push("Top memory is highly relevant — consider GraphTraverse from its row_id".into());
    }
    out
}

fn infer_table_from_sql(sql: &str) -> String {
    let lower = sql.to_lowercase();
    if let Some(idx) = lower.find(" from ") {
        let rest = sql[idx + 6..].trim();
        let name = rest
            .split_whitespace()
            .next()
            .unwrap_or("unknown")
            .trim_matches(|c| c == ';' || c == ',');
        return name.to_string();
    }
    "sql".into()
}

fn json_cell(raw: &str) -> JsonValue {
    let t = raw.trim();
    if t.eq_ignore_ascii_case("null") || t.is_empty() {
        return JsonValue::Null;
    }
    if let Ok(v) = t.parse::<i64>() {
        return json!(v);
    }
    if let Ok(v) = t.parse::<f64>() {
        return json!(v);
    }
    if t.eq_ignore_ascii_case("true") {
        return json!(true);
    }
    if t.eq_ignore_ascii_case("false") {
        return json!(false);
    }
    // Strip BrainDB Debug wrappers: Int(5), Varchar("x")
    if let Some(inner) = t.strip_prefix("Int(").and_then(|s| s.strip_suffix(')')) {
        if let Ok(v) = inner.parse::<i32>() {
            return json!(v);
        }
    }
    if let Some(inner) = t
        .strip_prefix("Varchar(")
        .and_then(|s| s.strip_suffix(')'))
    {
        let cleaned = inner.trim_matches('"');
        return json!(cleaned);
    }
    json!(t)
}

fn parse_loose_value(raw: &str) -> Value {
    match json_cell(raw) {
        JsonValue::Number(n) => {
            if let Some(i) = n.as_i64() {
                Value::Int(i as i32)
            } else if let Some(f) = n.as_f64() {
                Value::Float(f)
            } else {
                Value::Varchar(raw.to_string())
            }
        }
        JsonValue::Bool(b) => Value::Boolean(b),
        JsonValue::String(s) => Value::Varchar(s),
        JsonValue::Null => Value::Null,
        other => Value::Varchar(other.to_string()),
    }
}

fn extract_tag(data: &JsonValue) -> Option<EmotionalState> {
    let obj = data.as_object()?;
    let valence = obj.get("valence")?.as_f64()? as f32;
    let arousal = obj.get("arousal")?.as_f64()? as f32;
    Some(
        EmotionalState {
            valence,
            arousal,
            dominance: obj
                .get("dominance")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(0.5),
            relevance: obj
                .get("relevance")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(0.5),
        }
        .clamp(),
    )
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub(crate) fn unix_ms_public() -> u64 {
    unix_ms()
}
