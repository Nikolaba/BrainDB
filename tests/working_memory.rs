use chrono::{TimeZone, Utc};

use BrainDB_NEW::memory::{
    build_working_memory_session, select_working_memory_pointers, WorkingMemoryError,
    WorkingMemoryPointer, WorkingMemorySession,
};

fn pointer(
    memory_id: &str,
    hint: &str,
    score: f64,
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
) -> WorkingMemoryPointer {
    WorkingMemoryPointer::new(
        "sess-001",
        memory_id,
        hint,
        score,
        Utc.with_ymd_and_hms(year, month, day, hour, minute, 0)
            .unwrap(),
    )
}

#[test]
fn select_working_memory_pointers_deduplicates_by_memory_id_and_keeps_best_candidate() {
    let candidates = vec![
        pointer("mem-001", "older lower score", 0.72, 2026, 5, 14, 10, 0),
        pointer("mem-002", "separate", 0.81, 2026, 5, 14, 10, 5),
        pointer("mem-001", "newer higher score", 0.91, 2026, 5, 14, 10, 10),
    ];

    let selected = select_working_memory_pointers(&candidates, 5);

    assert_eq!(selected.len(), 2);
    assert_eq!(selected[0].memory_id, "mem-001");
    assert_eq!(selected[0].hint, "newer higher score");
    assert_eq!(selected[1].memory_id, "mem-002");
}

#[test]
fn build_working_memory_session_respects_capacity_and_deterministic_ordering() {
    let candidates = vec![
        pointer("mem-001", "erp issue", 0.95, 2026, 5, 14, 10, 0),
        pointer("mem-002", "project runnerapp", 0.88, 2026, 5, 14, 10, 5),
        pointer("mem-003", "fashion company", 0.88, 2026, 5, 14, 10, 15),
        pointer("mem-004", "stores rollout", 0.63, 2026, 5, 14, 10, 20),
    ];

    let session = build_working_memory_session(
        "sess-001",
        &candidates,
        3,
        Utc.with_ymd_and_hms(2026, 5, 14, 10, 30, 0).unwrap(),
    )
    .unwrap();

    assert_eq!(session.memory_ids(), vec!["mem-001", "mem-003", "mem-002"]);
    assert_eq!(session.pointers.len(), 3);
}

#[test]
fn upsert_pointer_reorders_and_trims_session_to_pointer_limit() {
    let mut session = WorkingMemorySession::new(
        "sess-001",
        2,
        Utc.with_ymd_and_hms(2026, 5, 14, 10, 0, 0).unwrap(),
    );

    session
        .upsert_pointer(pointer("mem-001", "old", 0.50, 2026, 5, 14, 10, 1))
        .unwrap();
    session
        .upsert_pointer(pointer("mem-002", "good", 0.80, 2026, 5, 14, 10, 2))
        .unwrap();
    session
        .upsert_pointer(pointer("mem-003", "better", 0.90, 2026, 5, 14, 10, 3))
        .unwrap();

    assert_eq!(session.memory_ids(), vec!["mem-003", "mem-002"]);
    assert_eq!(
        session.updated_at,
        Utc.with_ymd_and_hms(2026, 5, 14, 10, 3, 0).unwrap()
    );
}

#[test]
fn rejects_pointer_from_different_session() {
    let mut session = WorkingMemorySession::new(
        "sess-001",
        3,
        Utc.with_ymd_and_hms(2026, 5, 14, 10, 0, 0).unwrap(),
    );
    let foreign_pointer = WorkingMemoryPointer::new(
        "sess-999",
        "mem-foreign",
        "foreign",
        0.99,
        Utc.with_ymd_and_hms(2026, 5, 14, 10, 1, 0).unwrap(),
    );

    let error = session.upsert_pointer(foreign_pointer).unwrap_err();
    assert_eq!(
        error,
        WorkingMemoryError::SessionMismatch {
            expected_session_id: "sess-001".to_string(),
            actual_session_id: "sess-999".to_string(),
            memory_id: "mem-foreign".to_string(),
        }
    );
}
