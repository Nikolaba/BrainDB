use std::collections::BTreeMap;

use chrono::{TimeZone, Utc};
use serde_json::json;

use BrainDB_NEW::memory::{
    evaluate_confidence_gate, ConfidenceGateConfig, DeltaEvent, DeltaOperation, RetrievalPath,
    SchemaObject,
};

fn schema_with_confidence(confidence_score: f64) -> SchemaObject {
    let mut canonical_state = BTreeMap::new();
    canonical_state.insert("role".to_string(), json!("IT Director"));
    canonical_state.insert("company".to_string(), json!("Fashion Company"));

    SchemaObject {
        schema_id: "schema-001".to_string(),
        entity_id: "entity-001".to_string(),
        schema_version: 3,
        canonical_state,
        confidence_score,
        updated_at: Utc.with_ymd_and_hms(2026, 5, 14, 12, 0, 0).unwrap(),
    }
}

fn delta(
    delta_id: &str,
    importance_score: f64,
    confidence_score: f64,
    hour: u32,
    minute: u32,
) -> DeltaEvent {
    DeltaEvent {
        delta_id: delta_id.to_string(),
        entity_id: "entity-001".to_string(),
        schema_version_base: 3,
        sequence_number: 1,
        operations: vec![DeltaOperation::set("erp", json!(delta_id))],
        created_at: Utc.with_ymd_and_hms(2026, 5, 14, hour, minute, 0).unwrap(),
        importance_score,
        confidence_score,
        source_ref: Some(format!("src-{delta_id}")),
    }
}

#[test]
fn uses_schema_only_when_confidence_meets_threshold() {
    let schema = schema_with_confidence(0.93);
    let config = ConfidenceGateConfig {
        schema_confidence_threshold: 0.90,
        max_fallback_items: 2,
    };

    let trace = evaluate_confidence_gate(&schema, &[], &[], &config);

    assert_eq!(trace.path, RetrievalPath::SchemaOnly);
    assert!(trace.should_skip_full_retrieval());
    assert_eq!(trace.reason_code, "schema_confidence_high");
}

#[test]
fn falls_back_to_ranked_deltas_when_confidence_is_low() {
    let schema = schema_with_confidence(0.61);
    let config = ConfidenceGateConfig {
        schema_confidence_threshold: 0.85,
        max_fallback_items: 2,
    };
    let deltas = vec![
        delta("delta-low", 0.40, 0.95, 12, 10),
        delta("delta-best", 0.95, 0.80, 12, 30),
        delta("delta-mid", 0.95, 0.70, 12, 20),
    ];

    let trace = evaluate_confidence_gate(&schema, &deltas, &[], &config);

    assert_eq!(
        trace.path,
        RetrievalPath::SchemaPlusDeltas {
            delta_ids: vec!["delta-best".to_string(), "delta-mid".to_string()],
        }
    );
    assert!(trace.should_skip_full_retrieval());
    assert_eq!(trace.reason_code, "schema_confidence_low_use_deltas");
}

#[test]
fn falls_back_to_full_retrieval_when_no_delta_or_chunk_fallback_exists() {
    let schema = schema_with_confidence(0.42);
    let config = ConfidenceGateConfig {
        schema_confidence_threshold: 0.80,
        max_fallback_items: 3,
    };

    let trace = evaluate_confidence_gate(&schema, &[], &[], &config);

    assert_eq!(trace.path, RetrievalPath::FullRetrieval);
    assert!(!trace.should_skip_full_retrieval());
    assert_eq!(trace.reason_code, "schema_confidence_low_no_fallback");
}

#[test]
fn falls_back_to_chunks_when_deltas_are_missing() {
    let schema = schema_with_confidence(0.50);
    let config = ConfidenceGateConfig {
        schema_confidence_threshold: 0.85,
        max_fallback_items: 2,
    };
    let chunks = vec![
        "chunk-b".to_string(),
        "chunk-a".to_string(),
        "chunk-a".to_string(),
    ];

    let trace = evaluate_confidence_gate(&schema, &[], &chunks, &config);

    assert_eq!(
        trace.path,
        RetrievalPath::SchemaPlusChunks {
            chunk_refs: vec!["chunk-a".to_string(), "chunk-b".to_string()],
        }
    );
    assert!(trace.should_skip_full_retrieval());
    assert_eq!(trace.reason_code, "schema_confidence_low_use_chunks");
}
