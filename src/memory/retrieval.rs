use serde::{Deserialize, Serialize};

use crate::memory::model::{DeltaEvent, SchemaObject};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ConfidenceGateConfig {
    pub schema_confidence_threshold: f64,
    pub max_fallback_items: usize,
}

impl Default for ConfidenceGateConfig {
    fn default() -> Self {
        Self {
            schema_confidence_threshold: 0.85,
            max_fallback_items: 3,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "path", rename_all = "snake_case")]
pub enum RetrievalPath {
    SchemaOnly,
    SchemaPlusDeltas { delta_ids: Vec<String> },
    SchemaPlusChunks { chunk_refs: Vec<String> },
    FullRetrieval,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ConfidenceGateTrace {
    pub path: RetrievalPath,
    pub schema_confidence: f64,
    pub threshold: f64,
    pub relevant_delta_count: usize,
    pub relevant_chunk_count: usize,
    pub skipped_full_retrieval: bool,
    pub reason_code: String,
    pub reason: String,
}

impl ConfidenceGateTrace {
    pub fn should_skip_full_retrieval(&self) -> bool {
        self.skipped_full_retrieval
    }
}

pub fn evaluate_confidence_gate(
    schema: &SchemaObject,
    relevant_deltas: &[DeltaEvent],
    relevant_chunk_refs: &[String],
    config: &ConfidenceGateConfig,
) -> ConfidenceGateTrace {
    let threshold = normalize_confidence(config.schema_confidence_threshold);
    let schema_confidence = normalize_confidence(schema.confidence_score);
    let relevant_delta_count = relevant_deltas.len();
    let relevant_chunk_count = relevant_chunk_refs.len();

    if schema_confidence >= threshold {
        return ConfidenceGateTrace {
            path: RetrievalPath::SchemaOnly,
            schema_confidence,
            threshold,
            relevant_delta_count,
            relevant_chunk_count,
            skipped_full_retrieval: true,
            reason_code: "schema_confidence_high".to_string(),
            reason: format!(
                "Schema confidence {:.2} met or exceeded threshold {:.2}, so full retrieval was skipped.",
                schema_confidence, threshold
            ),
        };
    }

    let fallback_limit = config.max_fallback_items.max(1);
    let fallback_delta_ids = select_delta_fallback_ids(relevant_deltas, fallback_limit);
    if !fallback_delta_ids.is_empty() {
        return ConfidenceGateTrace {
            path: RetrievalPath::SchemaPlusDeltas {
                delta_ids: fallback_delta_ids,
            },
            schema_confidence,
            threshold,
            relevant_delta_count,
            relevant_chunk_count,
            skipped_full_retrieval: true,
            reason_code: "schema_confidence_low_use_deltas".to_string(),
            reason: format!(
                "Schema confidence {:.2} was below threshold {:.2}, so retrieval fell back to schema plus relevant deltas.",
                schema_confidence, threshold
            ),
        };
    }

    let fallback_chunk_refs = select_chunk_fallback_refs(relevant_chunk_refs, fallback_limit);
    if !fallback_chunk_refs.is_empty() {
        return ConfidenceGateTrace {
            path: RetrievalPath::SchemaPlusChunks {
                chunk_refs: fallback_chunk_refs,
            },
            schema_confidence,
            threshold,
            relevant_delta_count,
            relevant_chunk_count,
            skipped_full_retrieval: true,
            reason_code: "schema_confidence_low_use_chunks".to_string(),
            reason: format!(
                "Schema confidence {:.2} was below threshold {:.2}, so retrieval fell back to schema plus chunk summaries.",
                schema_confidence, threshold
            ),
        };
    }

    ConfidenceGateTrace {
        path: RetrievalPath::FullRetrieval,
        schema_confidence,
        threshold,
        relevant_delta_count,
        relevant_chunk_count,
        skipped_full_retrieval: false,
        reason_code: "schema_confidence_low_no_fallback".to_string(),
        reason: format!(
            "Schema confidence {:.2} was below threshold {:.2} and no delta or chunk fallback was available.",
            schema_confidence, threshold
        ),
    }
}

fn select_delta_fallback_ids(relevant_deltas: &[DeltaEvent], limit: usize) -> Vec<String> {
    let mut ranked_deltas: Vec<&DeltaEvent> = relevant_deltas.iter().collect();
    ranked_deltas.sort_by(|left, right| {
        right
            .importance_score
            .total_cmp(&left.importance_score)
            .then_with(|| right.confidence_score.total_cmp(&left.confidence_score))
            .then_with(|| right.created_at.cmp(&left.created_at))
            .then_with(|| left.delta_id.cmp(&right.delta_id))
    });

    ranked_deltas
        .into_iter()
        .take(limit)
        .map(|delta| delta.delta_id.clone())
        .collect()
}

fn select_chunk_fallback_refs(relevant_chunk_refs: &[String], limit: usize) -> Vec<String> {
    let mut chunk_refs = relevant_chunk_refs.to_vec();
    chunk_refs.sort();
    chunk_refs.dedup();
    chunk_refs.into_iter().take(limit).collect()
}

fn normalize_confidence(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}
