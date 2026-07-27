use serde_json::json;

use BrainDB_NEW::agent::dto::{
    EmotionalState, ExperiencePayload, AGENT_EXPERIENCES_GRAPH, AGENT_EXPERIENCES_TABLE,
    AGENT_EXPERIENCES_VECTOR,
};
use BrainDB_NEW::agent::experience::store_experience;
use BrainDB_NEW::agent::session::SessionManager;
use BrainDB_NEW::core::value::{DataType, Value};
use BrainDB_NEW::database::manager::DatabaseManager;
use BrainDB_NEW::database::state::Database;
use BrainDB_NEW::table::model::{Column, TableSchema};

fn seed() -> (DatabaseManager, SessionManager, String) {
    let mut mgr = DatabaseManager::new();
    let mut db = Database::new("agent_exp".into());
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
            ],
        },
    )
    .unwrap();
    db.insert_row_no_wal("demo.users", vec!["1".into(), "Ada".into()])
        .unwrap();
    mgr.databases.insert("agent_exp".into(), db);
    mgr.config.current_database = "agent_exp".into();

    let mut sessions = SessionManager::default();
    let session_id = sessions.create_session();
    (mgr, sessions, session_id)
}

#[test]
fn store_experience_writes_table_vector_and_edges() {
    let (mut mgr, mut sessions, session_id) = seed();
    let result = store_experience(
        &mut mgr,
        &mut sessions,
        ExperiencePayload {
            session_id: session_id.clone(),
            event_type: "perception".into(),
            content: json!({"saw": "auto", "location": "street"}),
            emotional_tag: EmotionalState {
                valence: 0.5,
                arousal: 0.7,
                dominance: 0.3,
                relevance: 0.9,
            },
            vector_embedding: Some(vec![0.1, 0.2, 0.3, 0.4]),
            related_entities: vec![("demo.users".into(), json!(1))],
            database: Some("agent_exp".into()),
        },
    )
    .unwrap();

    assert_eq!(result.table, AGENT_EXPERIENCES_TABLE);
    assert!(result.vector_stored);
    assert_eq!(result.edges_created, 1);
    assert_eq!(result.id, Value::Int(1));

    let db = mgr.databases.get("agent_exp").unwrap();
    assert!(db.tables.contains_key(AGENT_EXPERIENCES_TABLE));
    assert_eq!(db.get_table(AGENT_EXPERIENCES_TABLE).unwrap().rows.len(), 1);
    assert!(db.vectors.contains_key(AGENT_EXPERIENCES_VECTOR));
    assert_eq!(
        db.get_vector_collection(AGENT_EXPERIENCES_VECTOR)
            .unwrap()
            .entries
            .len(),
        1
    );
    assert!(db.graphs.contains_key(AGENT_EXPERIENCES_GRAPH));
    assert_eq!(
        db.get_graph(AGENT_EXPERIENCES_GRAPH).unwrap().edges.len(),
        1
    );

    let session = sessions.get_session_ref(&session_id).unwrap();
    assert!(session.emotional_state.valence > 0.0);
    assert!(!session.working_memory.is_empty());
}
