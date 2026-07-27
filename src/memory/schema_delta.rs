use chrono::{DateTime, Utc};

use crate::memory::model::{
    DeltaEvent, DeltaOperation, MemoryState, ReconstructedState, SchemaDeltaError, SchemaObject,
};

pub fn reconstruct_schema_state(
    schema: &SchemaObject,
    deltas: &[DeltaEvent],
) -> Result<ReconstructedState, SchemaDeltaError> {
    let mut state = schema.canonical_state.clone();
    let mut ordered_deltas: Vec<&DeltaEvent> = deltas.iter().collect();
    ordered_deltas.sort_by(|left, right| {
        left.sequence_number
            .cmp(&right.sequence_number)
            .then_with(|| left.created_at.cmp(&right.created_at))
            .then_with(|| left.delta_id.cmp(&right.delta_id))
    });

    let mut applied_delta_ids = Vec::new();
    let mut updated_at = schema.updated_at;
    let mut schema_version = schema.schema_version;

    for delta in ordered_deltas {
        if delta.entity_id != schema.entity_id {
            return Err(SchemaDeltaError::EntityMismatch {
                expected_entity_id: schema.entity_id.clone(),
                actual_entity_id: delta.entity_id.clone(),
                delta_id: delta.delta_id.clone(),
            });
        }

        apply_delta_operations(&mut state, &delta.operations);
        applied_delta_ids.push(delta.delta_id.clone());
        updated_at = max_timestamp(updated_at, delta.created_at);
        schema_version = schema_version.max(delta.schema_version_base.saturating_add(1));
    }

    Ok(ReconstructedState {
        entity_id: schema.entity_id.clone(),
        schema_version,
        state,
        applied_delta_ids,
        updated_at,
    })
}

pub fn apply_delta_operations(state: &mut MemoryState, operations: &[DeltaOperation]) {
    for operation in operations {
        match operation {
            DeltaOperation::Set { key, value } => {
                state.insert(key.clone(), value.clone());
            }
            DeltaOperation::Remove { key } => {
                state.remove(key);
            }
        }
    }
}

fn max_timestamp(left: DateTime<Utc>, right: DateTime<Utc>) -> DateTime<Utc> {
    if right > left {
        right
    } else {
        left
    }
}
