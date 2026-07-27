use std::collections::HashMap;
use std::fmt;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WorkingMemoryPointer {
    pub session_id: String,
    pub memory_id: String,
    pub hint: String,
    pub score: f64,
    pub last_accessed_at: DateTime<Utc>,
}

impl WorkingMemoryPointer {
    pub fn new(
        session_id: impl Into<String>,
        memory_id: impl Into<String>,
        hint: impl Into<String>,
        score: f64,
        last_accessed_at: DateTime<Utc>,
    ) -> Self {
        Self {
            session_id: session_id.into(),
            memory_id: memory_id.into(),
            hint: hint.into(),
            score,
            last_accessed_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WorkingMemorySession {
    pub session_id: String,
    pub pointer_limit: usize,
    pub pointers: Vec<WorkingMemoryPointer>,
    pub updated_at: DateTime<Utc>,
}

impl WorkingMemorySession {
    pub fn new(
        session_id: impl Into<String>,
        pointer_limit: usize,
        updated_at: DateTime<Utc>,
    ) -> Self {
        Self {
            session_id: session_id.into(),
            pointer_limit,
            pointers: Vec::new(),
            updated_at,
        }
    }

    pub fn memory_ids(&self) -> Vec<&str> {
        self.pointers
            .iter()
            .map(|pointer| pointer.memory_id.as_str())
            .collect()
    }

    pub fn upsert_pointer(
        &mut self,
        pointer: WorkingMemoryPointer,
    ) -> Result<(), WorkingMemoryError> {
        if pointer.session_id != self.session_id {
            return Err(WorkingMemoryError::SessionMismatch {
                expected_session_id: self.session_id.clone(),
                actual_session_id: pointer.session_id,
                memory_id: pointer.memory_id,
            });
        }

        let mut candidates = self.pointers.clone();
        candidates.push(pointer);
        self.pointers = select_working_memory_pointers(&candidates, self.pointer_limit);
        if let Some(last_pointer) = self
            .pointers
            .iter()
            .max_by_key(|pointer| pointer.last_accessed_at)
        {
            self.updated_at = self.updated_at.max(last_pointer.last_accessed_at);
        }
        Ok(())
    }

    pub fn rebuild(
        &mut self,
        candidates: &[WorkingMemoryPointer],
        updated_at: DateTime<Utc>,
    ) -> Result<(), WorkingMemoryError> {
        ensure_matching_session(&self.session_id, candidates)?;
        self.pointers = select_working_memory_pointers(candidates, self.pointer_limit);
        self.updated_at = updated_at;
        Ok(())
    }
}

pub fn build_working_memory_session(
    session_id: impl Into<String>,
    candidates: &[WorkingMemoryPointer],
    pointer_limit: usize,
    updated_at: DateTime<Utc>,
) -> Result<WorkingMemorySession, WorkingMemoryError> {
    let session_id = session_id.into();
    ensure_matching_session(&session_id, candidates)?;
    let pointers = select_working_memory_pointers(candidates, pointer_limit);

    Ok(WorkingMemorySession {
        session_id,
        pointer_limit,
        pointers,
        updated_at,
    })
}

pub fn select_working_memory_pointers(
    candidates: &[WorkingMemoryPointer],
    pointer_limit: usize,
) -> Vec<WorkingMemoryPointer> {
    if pointer_limit == 0 {
        return Vec::new();
    }

    let mut best_by_memory_id: HashMap<&str, &WorkingMemoryPointer> = HashMap::new();
    for candidate in candidates {
        best_by_memory_id
            .entry(candidate.memory_id.as_str())
            .and_modify(|current| {
                if compare_pointers(candidate, current).is_lt() {
                    *current = candidate;
                }
            })
            .or_insert(candidate);
    }

    let mut selected: Vec<WorkingMemoryPointer> =
        best_by_memory_id.into_values().cloned().collect();
    selected.sort_by(compare_pointers);
    selected.truncate(pointer_limit);
    selected
}

fn compare_pointers(
    left: &WorkingMemoryPointer,
    right: &WorkingMemoryPointer,
) -> std::cmp::Ordering {
    right
        .score
        .total_cmp(&left.score)
        .then_with(|| right.last_accessed_at.cmp(&left.last_accessed_at))
        .then_with(|| left.memory_id.cmp(&right.memory_id))
        .then_with(|| left.hint.cmp(&right.hint))
}

fn ensure_matching_session(
    session_id: &str,
    candidates: &[WorkingMemoryPointer],
) -> Result<(), WorkingMemoryError> {
    for candidate in candidates {
        if candidate.session_id != session_id {
            return Err(WorkingMemoryError::SessionMismatch {
                expected_session_id: session_id.to_string(),
                actual_session_id: candidate.session_id.clone(),
                memory_id: candidate.memory_id.clone(),
            });
        }
    }

    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkingMemoryError {
    SessionMismatch {
        expected_session_id: String,
        actual_session_id: String,
        memory_id: String,
    },
}

impl fmt::Display for WorkingMemoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WorkingMemoryError::SessionMismatch {
                expected_session_id,
                actual_session_id,
                memory_id,
            } => write!(
                f,
                "Working memory session '{}' cannot include pointer '{}' from session '{}'.",
                expected_session_id, memory_id, actual_session_id
            ),
        }
    }
}

impl std::error::Error for WorkingMemoryError {}
