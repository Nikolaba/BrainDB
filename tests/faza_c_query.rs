use BrainDB_NEW::agent::dto::{
    AgentQuery, EmotionalState, Intent, QueryPayload,
};
use BrainDB_NEW::agent::service::execute_agent_query;
use BrainDB_NEW::agent::session::SessionManager;
use BrainDB_NEW::core::value::DataType;
use BrainDB_NEW::database::manager::DatabaseManager;
use BrainDB_NEW::database::state::Database;
use BrainDB_NEW::table::model::{Column, TableSchema};

fn seed_mgr() -> DatabaseManager {
    let mut mgr = DatabaseManager::new();
    let mut db = Database::new("agent_test".into());
    db.create_table_no_wal(
        "demo.users".into(),
        TableSchema {
            name: "demo.users".into(),
            columns: vec![
                Column {
                    name: "id".into(),
                    data_type: DataType::Int,
                    is_primary_key: true,
                },
                Column {
                    name: "name".into(),
                    data_type: DataType::Varchar(50),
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
            ],
        },
    )
    .unwrap();
    db.insert_row_no_wal(
        "demo.users",
        vec![
            "1".into(),
            "Alice".into(),
            "0.9".into(),
            "0.8".into(),
        ],
    )
    .unwrap();
    db.insert_row_no_wal(
        "demo.users",
        vec![
            "2".into(),
            "Bob".into(),
            "-0.8".into(),
            "0.2".into(),
        ],
    )
    .unwrap();
    mgr.databases.insert("agent_test".into(), db);
    mgr.config.current_database = "agent_test".into();
    mgr
}

#[test]
fn agent_sql_query_returns_memories_sorted_by_emotion() {
    let mut mgr = seed_mgr();
    let mut sessions = SessionManager::default();
    let session_id = sessions.create_session();

    let query = AgentQuery {
        intent: Intent::Recall,
        emotional_state: EmotionalState {
            valence: 0.95,
            arousal: 0.75,
            dominance: 0.5,
            relevance: 0.9,
        },
        attention_focus: vec!["users".into()],
        context: Some(session_id.clone()),
        payload: QueryPayload::Sql("SELECT * FROM demo.users".into()),
        database: Some("agent_test".into()),
        preferred_node: None,
    };

    let response = execute_agent_query(&mut mgr, &mut sessions, query).unwrap();
    assert!(!response.memories.is_empty());
    assert!(response.confidence > 0.0);
    // Positive emotion should prefer Alice (high valence) over Bob.
    assert_eq!(
        response.memories[0].data.get("name").and_then(|v| v.as_str()),
        Some("Alice")
    );
    let session = sessions.get_session_ref(&session_id).unwrap();
    assert!(!session.working_memory.is_empty());
    assert!(session.working_memory.len() <= 7);
}
