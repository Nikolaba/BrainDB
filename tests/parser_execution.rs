use std::time::{SystemTime, UNIX_EPOCH};

use BrainDB_NEW::auth::model::DatabaseRole;
use BrainDB_NEW::auth::service::{create_login, grant_database_role};
use BrainDB_NEW::database::manager::DatabaseManager;
use BrainDB_NEW::execution::executor::{
    execute_sql, execute_sql_as_api_user, execute_sql_as_tcp_user,
};
use BrainDB_NEW::memory::MemoryTaskFocus;
use BrainDB_NEW::parser::{parse_command, Command};

#[test]
fn parser_parses_create_table_schema() {
    let command =
        parse_command("create table users.accounts (id int, name nvarchar(50), active bool)");

    match command {
        Command::CreateTable { name, schema } => {
            assert_eq!(name, "users.accounts");
            assert_eq!(schema.columns.len(), 3);
            assert_eq!(schema.columns[0].name, "id");
            assert_eq!(schema.columns[1].name, "name");
            assert_eq!(schema.columns[2].name, "active");
        }
        _ => panic!("expected create table command"),
    }
}

#[test]
fn parser_parses_insert_vector_with_null_references() {
    let command =
        parse_command("insert into vector embeddings.user_vectors (NULL, NULL, [0.1, 0.2, 0.3])");

    match command {
        Command::InsertVector {
            collection_name,
            table_ref,
            row_id,
            vector,
        } => {
            assert_eq!(collection_name, "embeddings.user_vectors");
            assert_eq!(table_ref, None);
            assert_eq!(row_id, None);
            assert_eq!(vector, vec![0.1, 0.2, 0.3]);
        }
        _ => panic!("expected insert vector command"),
    }
}

#[test]
fn parser_parses_nested_graph_vector_query() {
    let command = parse_command(
        "select * from users.accounts where graph social.relationships.works_in in (find vector embeddings.user_vectors similar to 'C:/images/target.png')",
    );

    match command {
        Command::SelectWithGraphVector {
            target_table,
            graph_name,
            relationship,
            vector_collection,
            image_path,
        } => {
            assert_eq!(target_table, "users.accounts");
            assert_eq!(graph_name, "social.relationships");
            assert_eq!(relationship, "works_in");
            assert_eq!(vector_collection, "embeddings.user_vectors");
            assert_eq!(image_path, "C:/images/target.png");
        }
        _ => panic!("expected nested graph/vector select"),
    }
}

#[test]
fn parser_parses_create_login_and_grant_commands() {
    let create_login = parse_command("create login nikola with password 'secret123'");
    match create_login {
        Command::CreateLogin { username, password } => {
            assert_eq!(username, "nikola");
            assert_eq!(password, "secret123");
        }
        _ => panic!("expected create login command"),
    }

    let grant = parse_command("grant owner on database master to nikola");
    match grant {
        Command::GrantDatabaseRole {
            username,
            database,
            role,
        } => {
            assert_eq!(username, "nikola");
            assert_eq!(database, "master");
            assert_eq!(role, DatabaseRole::Owner);
        }
        _ => panic!("expected grant database role command"),
    }

    let tcp = parse_command("alter login nikola enable tcp");
    match tcp {
        Command::AlterLoginTcp { username, enabled } => {
            assert_eq!(username, "nikola");
            assert!(enabled);
        }
        _ => panic!("expected alter login tcp command"),
    }
}

#[test]
fn parser_parses_run_bql_script_command() {
    let command = parse_command(r"run 'C:\test\queries\demo.bql'");
    match command {
        Command::RunScript { path } => {
            assert_eq!(path, r"C:\test\queries\demo.bql");
        }
        _ => panic!("expected run script command"),
    }
}

#[test]
fn parser_parses_top_k_memory_preview_command() {
    let command = parse_command("select top 7 * from sys.memory_accounts");
    match command {
        Command::SysMemoryAccounts {
            top_k,
            task_context,
        } => {
            assert_eq!(top_k, Some(7));
            assert!(task_context.is_none());
        }
        _ => panic!("expected top-k sys.memory_accounts command"),
    }
}

#[test]
fn parser_parses_task_shaped_memory_preview_command() {
    let command =
        parse_command("select top 1 * from sys.memory_accounts for account 42 focus visited");
    match command {
        Command::SysMemoryAccounts {
            top_k,
            task_context,
        } => {
            assert_eq!(top_k, Some(1));
            let task_context = task_context.expect("expected task context");
            assert_eq!(task_context.account_id, "42");
            assert_eq!(task_context.focus, MemoryTaskFocus::Visited);
        }
        _ => panic!("expected task-shaped sys.memory_accounts command"),
    }
}

#[test]
fn execution_enforces_api_database_grants() {
    let mut manager = DatabaseManager::new();

    assert!(
        execute_sql(
            &mut manager,
            "create table users.accounts (id int, name nvarchar(50))"
        )
        .success
    );
    assert!(execute_sql(&mut manager, "insert into users.accounts values (1, 'Ana')").success);

    create_login(&mut manager.config, "reader".to_string(), "secret").unwrap();
    grant_database_role(&mut manager.config, "reader", "master", DatabaseRole::Read).unwrap();

    let read_result = execute_sql_as_api_user(
        &mut manager,
        "select * from users.accounts",
        "reader",
        Some("master"),
    );
    assert!(read_result.success, "{}", read_result.message);
    assert_eq!(
        read_result.rows,
        Some(vec![vec![
            "Int(1)".to_string(),
            "Varchar(\"Ana\")".to_string()
        ]])
    );

    let write_result = execute_sql_as_api_user(
        &mut manager,
        "insert into users.accounts values (2, 'Mila')",
        "reader",
        Some("master"),
    );
    assert!(!write_result.success);
    assert!(write_result.message.contains("does not have Write access"));
}

#[test]
fn tcp_execution_keeps_database_selection_in_session() {
    let mut manager = DatabaseManager::new();
    manager
        .create_database("analytics".to_string(), Some("./analytics.mdf".to_string()))
        .unwrap();

    assert!(
        execute_sql(
            &mut manager,
            "create table users.accounts (id int, name nvarchar(50))"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "insert into users.accounts values (1, 'MasterRow')"
        )
        .success
    );

    manager.use_database("analytics".to_string()).unwrap();
    assert!(
        execute_sql(
            &mut manager,
            "create table users.accounts (id int, name nvarchar(50))"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "insert into users.accounts values (2, 'AnalyticsRow')"
        )
        .success
    );
    manager.use_database("master".to_string()).unwrap();

    create_login(&mut manager.config, "tcp_user".to_string(), "secret").unwrap();
    BrainDB_NEW::auth::service::set_login_tcp_enabled(&mut manager.config, "tcp_user", true)
        .unwrap();
    grant_database_role(
        &mut manager.config,
        "tcp_user",
        "master",
        DatabaseRole::Read,
    )
    .unwrap();
    grant_database_role(
        &mut manager.config,
        "tcp_user",
        "analytics",
        DatabaseRole::Read,
    )
    .unwrap();

    let mut session_database = Some("master".to_string());
    let master_rows = execute_sql_as_tcp_user(
        &mut manager,
        "select * from users.accounts",
        "tcp_user",
        &mut session_database,
    );
    assert!(master_rows.success, "{}", master_rows.message);
    assert_eq!(master_rows.rows.unwrap()[0][1], "Varchar(\"MasterRow\")");

    let use_result = execute_sql_as_tcp_user(
        &mut manager,
        "use database analytics",
        "tcp_user",
        &mut session_database,
    );
    assert!(use_result.success, "{}", use_result.message);
    assert_eq!(session_database.as_deref(), Some("analytics"));

    let analytics_rows = execute_sql_as_tcp_user(
        &mut manager,
        "select * from users.accounts",
        "tcp_user",
        &mut session_database,
    );
    assert!(analytics_rows.success, "{}", analytics_rows.message);
    assert_eq!(
        analytics_rows.rows.unwrap()[0][1],
        "Varchar(\"AnalyticsRow\")"
    );
}

#[test]
fn execution_runs_table_insert_and_select_round_trip() {
    let mut manager = DatabaseManager::new();

    let create_result = execute_sql(
        &mut manager,
        "create table users.accounts (id int, name nvarchar(50))",
    );
    assert!(create_result.success, "{}", create_result.message);

    let insert_result = execute_sql(&mut manager, "insert into users.accounts values (1, 'Ana')");
    assert!(insert_result.success, "{}", insert_result.message);

    let select_result = execute_sql(&mut manager, "select * from users.accounts");
    assert!(select_result.success, "{}", select_result.message);
    assert_eq!(
        select_result.columns,
        Some(vec!["id".to_string(), "name".to_string()])
    );
    assert_eq!(
        select_result.rows,
        Some(vec![vec![
            "Int(1)".to_string(),
            "Varchar(\"Ana\")".to_string()
        ]])
    );
}

#[test]
fn execution_runs_procedure_expansion_through_shared_executor() {
    let mut manager = DatabaseManager::new();

    assert!(
        execute_sql(
            &mut manager,
            "create table users.accounts (id int, name nvarchar(50))"
        )
        .success
    );

    let procedure_sql = "create procedure utils.seed_user (id int, name nvarchar(50)) as begin insert into users.accounts values (@id, @name) end";
    let create_proc_result = execute_sql(&mut manager, procedure_sql);
    assert!(create_proc_result.success, "{}", create_proc_result.message);

    let call_result = execute_sql(&mut manager, "call utils.seed_user (7, 'Mila')");
    assert!(call_result.success, "{}", call_result.message);

    let select_result = execute_sql(&mut manager, "select * from users.accounts");
    assert!(select_result.success, "{}", select_result.message);
    assert_eq!(
        select_result.rows,
        Some(vec![vec![
            "Int(7)".to_string(),
            "Varchar(\"Mila\")".to_string()
        ]])
    );
}

#[test]
fn execution_runs_vector_create_insert_and_select_round_trip() {
    let mut manager = DatabaseManager::new();
    manager.config.databases[0]
        .vectorization
        .image_vector_dimension = 3;

    let create_result = execute_sql(&mut manager, "create vector embeddings.user_vectors");
    assert!(create_result.success, "{}", create_result.message);

    let insert_result = execute_sql(
        &mut manager,
        "insert into vector embeddings.user_vectors (NULL, NULL, [0.1, 0.2, 0.3])",
    );
    assert!(insert_result.success, "{}", insert_result.message);

    let select_result = execute_sql(&mut manager, "select * from vector embeddings.user_vectors");
    assert!(select_result.success, "{}", select_result.message);
    assert_eq!(
        select_result.columns,
        Some(vec![
            "index".to_string(),
            "table_ref".to_string(),
            "row_id".to_string(),
            "vector".to_string()
        ])
    );
    assert_eq!(
        select_result.rows,
        Some(vec![vec![
            "0".to_string(),
            "NULL".to_string(),
            "NULL".to_string(),
            "[0.100, 0.200, 0.300]".to_string(),
        ]])
    );
}

#[test]
fn execution_runs_bql_script_file() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let script_path = std::env::temp_dir().join(format!("braindb_script_{}.bql", unique));

    std::fs::write(
        &script_path,
        "create table users.accounts (id int, name nvarchar(50));\ninsert into users.accounts values (1, 'Ana');\n",
    )
    .unwrap();

    let mut manager = DatabaseManager::new();
    let run_result = execute_sql(
        &mut manager,
        &format!("run '{}'", script_path.to_string_lossy()),
    );
    assert!(run_result.success, "{}", run_result.message);

    let select_result = execute_sql(&mut manager, "select * from users.accounts");
    assert!(select_result.success, "{}", select_result.message);
    assert_eq!(
        select_result.rows,
        Some(vec![vec![
            "Int(1)".to_string(),
            "Varchar(\"Ana\")".to_string()
        ]])
    );

    let _ = std::fs::remove_file(script_path);
}
