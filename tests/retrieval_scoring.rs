use chrono::{TimeZone, Utc};

use BrainDB_NEW::memory::{
    admit_retrieval_candidates_to_working_memory, calculate_retrieval_score,
    rank_retrieval_candidates, RetrievalAdmissionConfig, RetrievalCandidate, RetrievalScoreInputs,
};

fn candidate(
    memory_id: &str,
    hint: &str,
    last_accessed_hour: u32,
    last_accessed_minute: u32,
    inputs: RetrievalScoreInputs,
) -> RetrievalCandidate {
    RetrievalCandidate::new(
        memory_id,
        hint,
        Utc.with_ymd_and_hms(2026, 5, 14, last_accessed_hour, last_accessed_minute, 0)
            .unwrap(),
        inputs,
    )
}

#[test]
fn calculate_retrieval_score_returns_expected_product_and_breakdown() {
    let breakdown = calculate_retrieval_score(&RetrievalScoreInputs {
        importance: 0.8,
        freshness: 0.5,
        recency_access: 0.25,
        confidence: 0.9,
        task_relevance: 0.5,
    });

    assert_eq!(breakdown.importance, 0.8);
    assert_eq!(breakdown.freshness, 0.5);
    assert_eq!(breakdown.recency_access, 0.25);
    assert_eq!(breakdown.confidence, 0.9);
    assert_eq!(breakdown.task_relevance, 0.5);
    assert!((breakdown.total_score - 0.045).abs() < f64::EPSILON);
}

#[test]
fn calculate_retrieval_score_clamps_invalid_components() {
    let breakdown = calculate_retrieval_score(&RetrievalScoreInputs {
        importance: 1.3,
        freshness: -0.4,
        recency_access: f64::NAN,
        confidence: 0.75,
        task_relevance: f64::INFINITY,
    });

    assert_eq!(breakdown.importance, 1.0);
    assert_eq!(breakdown.freshness, 0.0);
    assert_eq!(breakdown.recency_access, 0.0);
    assert_eq!(breakdown.confidence, 0.75);
    assert_eq!(breakdown.task_relevance, 0.0);
    assert_eq!(breakdown.total_score, 0.0);
}

#[test]
fn rank_retrieval_candidates_orders_by_total_score_then_recency() {
    let candidates = vec![
        candidate(
            "mem-001",
            "stale but relevant",
            10,
            0,
            RetrievalScoreInputs {
                importance: 0.9,
                freshness: 0.8,
                recency_access: 0.6,
                confidence: 0.9,
                task_relevance: 0.8,
            },
        ),
        candidate(
            "mem-002",
            "newer tie breaker",
            10,
            15,
            RetrievalScoreInputs {
                importance: 0.9,
                freshness: 0.8,
                recency_access: 0.6,
                confidence: 0.9,
                task_relevance: 0.8,
            },
        ),
        candidate(
            "mem-003",
            "best score",
            10,
            10,
            RetrievalScoreInputs {
                importance: 1.0,
                freshness: 0.9,
                recency_access: 0.9,
                confidence: 0.9,
                task_relevance: 0.9,
            },
        ),
    ];

    let ranked = rank_retrieval_candidates(&candidates);

    assert_eq!(ranked[0].memory_id, "mem-003");
    assert_eq!(ranked[1].memory_id, "mem-002");
    assert_eq!(ranked[2].memory_id, "mem-001");
}

#[test]
fn admit_retrieval_candidates_to_working_memory_filters_by_threshold_and_limit() {
    let candidates = vec![
        candidate(
            "mem-001",
            "erp stability",
            10,
            0,
            RetrievalScoreInputs {
                importance: 1.0,
                freshness: 0.9,
                recency_access: 0.9,
                confidence: 0.9,
                task_relevance: 0.9,
            },
        ),
        candidate(
            "mem-002",
            "project runnerapp",
            10,
            5,
            RetrievalScoreInputs {
                importance: 0.8,
                freshness: 0.8,
                recency_access: 0.8,
                confidence: 0.8,
                task_relevance: 0.8,
            },
        ),
        candidate(
            "mem-003",
            "too weak",
            10,
            10,
            RetrievalScoreInputs {
                importance: 0.4,
                freshness: 0.5,
                recency_access: 0.5,
                confidence: 0.5,
                task_relevance: 0.4,
            },
        ),
    ];

    let session = admit_retrieval_candidates_to_working_memory(
        "sess-001",
        &candidates,
        &RetrievalAdmissionConfig {
            min_score_threshold: 0.2,
            pointer_limit: 2,
        },
        Utc.with_ymd_and_hms(2026, 5, 14, 10, 30, 0).unwrap(),
    )
    .unwrap();

    assert_eq!(session.memory_ids(), vec!["mem-001", "mem-002"]);
    assert_eq!(session.pointers.len(), 2);
    assert!(session.pointers[0].score > session.pointers[1].score);
}
