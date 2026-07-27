use std::collections::BTreeMap;

use chrono::{TimeZone, Utc};
use serde_json::json;

use BrainDB_NEW::memory::{
    reconstruct_schema_state, DeltaEvent, DeltaOperation, SchemaDeltaError, SchemaObject,
};

fn base_schema() -> SchemaObject {
    let mut canonical_state = BTreeMap::new();
    canonical_state.insert("role".to_string(), json!("IT Director"));
    canonical_state.insert("company".to_string(), json!("Fashion Company"));
    canonical_state.insert("location".to_string(), json!("Beograd"));

    SchemaObject {
        schema_id: "schema-nikola".to_string(),
        entity_id: "entity-nikola".to_string(),
        schema_version: 3,
        canonical_state,
        confidence_score: 0.92,
        updated_at: Utc.with_ymd_and_hms(2026, 5, 14, 10, 0, 0).unwrap(),
    }
}

#[test]
fn reconstructs_state_from_schema_and_unsorted_deltas_deterministically() {
    let schema = base_schema();
    let delta_erp = DeltaEvent {
        delta_id: "delta-erp".to_string(),
        entity_id: "entity-nikola".to_string(),
        schema_version_base: 3,
        sequence_number: 3,
        operations: vec![DeltaOperation::set("erp", json!("NAV 2015"))],
        created_at: Utc.with_ymd_and_hms(2026, 5, 14, 10, 30, 0).unwrap(),
        importance_score: 0.8,
        confidence_score: 0.88,
        source_ref: Some("mem-003".to_string()),
    };
    let delta_project = DeltaEvent {
        delta_id: "delta-project".to_string(),
        entity_id: "entity-nikola".to_string(),
        schema_version_base: 3,
        sequence_number: 2,
        operations: vec![DeltaOperation::set("project", json!("RunnerApp"))],
        created_at: Utc.with_ymd_and_hms(2026, 5, 14, 10, 20, 0).unwrap(),
        importance_score: 0.74,
        confidence_score: 0.85,
        source_ref: Some("mem-002".to_string()),
    };
    let delta_stores = DeltaEvent {
        delta_id: "delta-stores".to_string(),
        entity_id: "entity-nikola".to_string(),
        schema_version_base: 3,
        sequence_number: 1,
        operations: vec![DeltaOperation::set("stores", json!(160))],
        created_at: Utc.with_ymd_and_hms(2026, 5, 14, 10, 10, 0).unwrap(),
        importance_score: 0.78,
        confidence_score: 0.9,
        source_ref: Some("mem-001".to_string()),
    };

    let reconstructed = reconstruct_schema_state(
        &schema,
        &[
            delta_erp.clone(),
            delta_project.clone(),
            delta_stores.clone(),
        ],
    )
    .unwrap();

    assert_eq!(reconstructed.entity_id, "entity-nikola");
    assert_eq!(reconstructed.schema_version, 4);
    assert_eq!(
        reconstructed.applied_delta_ids,
        vec!["delta-stores", "delta-project", "delta-erp"]
    );
    assert_eq!(reconstructed.state.get("role"), Some(&json!("IT Director")));
    assert_eq!(
        reconstructed.state.get("company"),
        Some(&json!("Fashion Company"))
    );
    assert_eq!(reconstructed.state.get("location"), Some(&json!("Beograd")));
    assert_eq!(reconstructed.state.get("stores"), Some(&json!(160)));
    assert_eq!(
        reconstructed.state.get("project"),
        Some(&json!("RunnerApp"))
    );
    assert_eq!(reconstructed.state.get("erp"), Some(&json!("NAV 2015")));
}

#[test]
fn remove_operation_deletes_existing_field_from_reconstructed_state() {
    let mut schema = base_schema();
    schema
        .canonical_state
        .insert("legacy_system".to_string(), json!("NAV 2009"));

    let delta_remove = DeltaEvent {
        delta_id: "delta-remove-legacy".to_string(),
        entity_id: "entity-nikola".to_string(),
        schema_version_base: 3,
        sequence_number: 1,
        operations: vec![DeltaOperation::remove("legacy_system")],
        created_at: Utc.with_ymd_and_hms(2026, 5, 14, 10, 5, 0).unwrap(),
        importance_score: 0.5,
        confidence_score: 0.8,
        source_ref: None,
    };

    let reconstructed = reconstruct_schema_state(&schema, &[delta_remove]).unwrap();
    assert!(!reconstructed.state.contains_key("legacy_system"));
}

#[test]
fn rejects_delta_that_targets_different_entity() {
    let schema = base_schema();
    let foreign_delta = DeltaEvent {
        delta_id: "delta-foreign".to_string(),
        entity_id: "entity-other".to_string(),
        schema_version_base: 3,
        sequence_number: 1,
        operations: vec![DeltaOperation::set("project", json!("Other"))],
        created_at: Utc.with_ymd_and_hms(2026, 5, 14, 10, 15, 0).unwrap(),
        importance_score: 0.4,
        confidence_score: 0.5,
        source_ref: None,
    };

    let error = reconstruct_schema_state(&schema, &[foreign_delta]).unwrap_err();
    assert_eq!(
        error,
        SchemaDeltaError::EntityMismatch {
            expected_entity_id: "entity-nikola".to_string(),
            actual_entity_id: "entity-other".to_string(),
            delta_id: "delta-foreign".to_string(),
        }
    );
}
