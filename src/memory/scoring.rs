use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::memory::working_memory::{
    build_working_memory_session, WorkingMemoryError, WorkingMemoryPointer, WorkingMemorySession,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RetrievalScoreInputs {
    pub importance: f64,
    pub freshness: f64,
    pub recency_access: f64,
    pub confidence: f64,
    pub task_relevance: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RetrievalScoreBreakdown {
    pub importance: f64,
    pub freshness: f64,
    pub recency_access: f64,
    pub confidence: f64,
    pub task_relevance: f64,
    pub total_score: f64,
}

impl RetrievalScoreBreakdown {
    pub fn passes(&self, min_score_threshold: f64) -> bool {
        self.total_score >= normalize_score_component(min_score_threshold)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RetrievalCandidate {
    pub memory_id: String,
    pub hint: String,
    pub last_accessed_at: DateTime<Utc>,
    pub inputs: RetrievalScoreInputs,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ScoredRetrievalCandidate {
    pub memory_id: String,
    pub hint: String,
    pub last_accessed_at: DateTime<Utc>,
    pub breakdown: RetrievalScoreBreakdown,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RetrievalAdmissionConfig {
    pub min_score_threshold: f64,
    pub pointer_limit: usize,
}

impl Default for RetrievalAdmissionConfig {
    fn default() -> Self {
        Self {
            min_score_threshold: 0.05,
            pointer_limit: 5,
        }
    }
}

impl RetrievalCandidate {
    pub fn new(
        memory_id: impl Into<String>,
        hint: impl Into<String>,
        last_accessed_at: DateTime<Utc>,
        inputs: RetrievalScoreInputs,
    ) -> Self {
        Self {
            memory_id: memory_id.into(),
            hint: hint.into(),
            last_accessed_at,
            inputs,
        }
    }
}

pub fn calculate_retrieval_score(inputs: &RetrievalScoreInputs) -> RetrievalScoreBreakdown {
    let importance = normalize_score_component(inputs.importance);
    let freshness = normalize_score_component(inputs.freshness);
    let recency_access = normalize_score_component(inputs.recency_access);
    let confidence = normalize_score_component(inputs.confidence);
    let task_relevance = normalize_score_component(inputs.task_relevance);
    let total_score = importance * freshness * recency_access * confidence * task_relevance;

    RetrievalScoreBreakdown {
        importance,
        freshness,
        recency_access,
        confidence,
        task_relevance,
        total_score,
    }
}

pub fn score_retrieval_candidate(candidate: &RetrievalCandidate) -> ScoredRetrievalCandidate {
    ScoredRetrievalCandidate {
        memory_id: candidate.memory_id.clone(),
        hint: candidate.hint.clone(),
        last_accessed_at: candidate.last_accessed_at,
        breakdown: calculate_retrieval_score(&candidate.inputs),
    }
}

pub fn rank_retrieval_candidates(
    candidates: &[RetrievalCandidate],
) -> Vec<ScoredRetrievalCandidate> {
    let mut scored: Vec<ScoredRetrievalCandidate> =
        candidates.iter().map(score_retrieval_candidate).collect();
    scored.sort_by(compare_scored_candidates);
    scored
}

pub fn admit_retrieval_candidates_to_working_memory(
    session_id: impl Into<String>,
    candidates: &[RetrievalCandidate],
    config: &RetrievalAdmissionConfig,
    updated_at: DateTime<Utc>,
) -> Result<WorkingMemorySession, WorkingMemoryError> {
    let session_id = session_id.into();
    let min_score_threshold = normalize_score_component(config.min_score_threshold);
    let pointers: Vec<WorkingMemoryPointer> = rank_retrieval_candidates(candidates)
        .into_iter()
        .filter(|candidate| candidate.breakdown.passes(min_score_threshold))
        .map(|candidate| {
            WorkingMemoryPointer::new(
                session_id.clone(),
                candidate.memory_id,
                candidate.hint,
                candidate.breakdown.total_score,
                candidate.last_accessed_at,
            )
        })
        .collect();

    build_working_memory_session(session_id, &pointers, config.pointer_limit, updated_at)
}

fn compare_scored_candidates(
    left: &ScoredRetrievalCandidate,
    right: &ScoredRetrievalCandidate,
) -> std::cmp::Ordering {
    right
        .breakdown
        .total_score
        .total_cmp(&left.breakdown.total_score)
        .then_with(|| right.last_accessed_at.cmp(&left.last_accessed_at))
        .then_with(|| left.memory_id.cmp(&right.memory_id))
        .then_with(|| left.hint.cmp(&right.hint))
}

fn normalize_score_component(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}
