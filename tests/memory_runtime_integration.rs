use BrainDB_NEW::database::manager::DatabaseManager;
use BrainDB_NEW::execution::executor::execute_sql;

#[test]
fn sys_memory_accounts_returns_runtime_rows_from_real_database_state() {
    let mut manager = DatabaseManager::new();

    assert!(
        execute_sql(
            &mut manager,
            "create table users.accounts (id int, name nvarchar(50), age int)"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "create table companies.list (id int, name nvarchar(100))"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "create table places.locations (id int, name nvarchar(100))"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "insert into users.accounts values (1, 'Nikola', 33)"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "insert into users.accounts values (2, 'Lena', 29)"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "insert into users.accounts values (3, 'Mila', 41)"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "insert into companies.list values (10, 'BrainSoft')"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "insert into companies.list values (11, 'DataForge')"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "insert into places.locations values (20, 'Belgrade')"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "insert into places.locations values (21, 'Novi Sad')"
        )
        .success
    );
    assert!(execute_sql(&mut manager, "create graph edge social.relationships").success);
    assert!(execute_sql(
        &mut manager,
        "insert into graph social.relationships (users.accounts, 1, 'works_in', companies.list, 10)"
    )
    .success);
    assert!(execute_sql(
        &mut manager,
        "insert into graph social.relationships (users.accounts, 2, 'works_in', companies.list, 11)"
    )
    .success);
    assert!(execute_sql(
        &mut manager,
        "insert into graph social.relationships (users.accounts, 2, 'visited', places.locations, 21)"
    )
    .success);
    assert!(execute_sql(
        &mut manager,
        "insert into graph social.relationships (users.accounts, 3, 'visited', places.locations, 20)"
    )
    .success);

    let result = execute_sql(&mut manager, "select * from sys.memory_accounts");
    assert!(result.success, "{}", result.message);

    let columns = result.columns.unwrap();
    let rows = result.rows.unwrap();

    assert_eq!(
        columns,
        vec![
            "entity_id",
            "memory_card",
            "gate_path",
            "top_retrieval_score",
            "admitted_ref_count",
        ]
    );
    assert_eq!(rows.len(), 3);

    assert_eq!(rows[0][0], "users.accounts:1");
    assert!(rows[0][1].contains("Nikola"));
    assert!(rows[0][1].contains("company BrainSoft"));
    assert_eq!(rows[0][2], "schema_only");
    assert_eq!(rows[0][4], "2");

    assert_eq!(rows[1][0], "users.accounts:2");
    assert!(rows[1][1].contains("Lena"));
    assert!(rows[1][1].contains("visited Novi Sad"));
    assert_eq!(rows[1][2], "schema_plus_deltas");
    assert_eq!(rows[1][4], "3");

    assert_eq!(rows[2][0], "users.accounts:3");
    assert!(rows[2][1].contains("Mila"));
    assert!(rows[2][1].contains("visited Belgrade"));
    assert_eq!(rows[2][2], "schema_only");
    assert_eq!(rows[2][4], "2");
}

#[test]
fn sys_memory_accounts_top_k_returns_ranked_rows_in_deterministic_order() {
    let mut manager = DatabaseManager::new();

    assert!(
        execute_sql(
            &mut manager,
            "create table users.accounts (id int, name nvarchar(50), age int)"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "create table companies.list (id int, name nvarchar(100))"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "create table places.locations (id int, name nvarchar(100))"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "insert into users.accounts values (1, 'Nikola', 33)"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "insert into users.accounts values (2, 'Lena', 29)"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "insert into users.accounts values (3, 'Mila', 41)"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "insert into companies.list values (10, 'BrainSoft')"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "insert into companies.list values (11, 'DataForge')"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "insert into places.locations values (20, 'Belgrade')"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "insert into places.locations values (21, 'Novi Sad')"
        )
        .success
    );
    assert!(execute_sql(&mut manager, "create graph edge social.relationships").success);
    assert!(execute_sql(
        &mut manager,
        "insert into graph social.relationships (users.accounts, 1, 'works_in', companies.list, 10)"
    )
    .success);
    assert!(execute_sql(
        &mut manager,
        "insert into graph social.relationships (users.accounts, 2, 'works_in', companies.list, 11)"
    )
    .success);
    assert!(execute_sql(
        &mut manager,
        "insert into graph social.relationships (users.accounts, 2, 'visited', places.locations, 21)"
    )
    .success);
    assert!(execute_sql(
        &mut manager,
        "insert into graph social.relationships (users.accounts, 3, 'visited', places.locations, 20)"
    )
    .success);

    let result = execute_sql(&mut manager, "select top 2 * from sys.memory_accounts");
    assert!(result.success, "{}", result.message);

    let rows = result.rows.unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0][0], "users.accounts:1");
    assert_eq!(rows[1][0], "users.accounts:3");
    let first_score = rows[0][3].parse::<f64>().unwrap();
    let second_score = rows[1][3].parse::<f64>().unwrap();
    assert!(first_score >= second_score);
}

#[test]
fn sys_memory_accounts_supports_task_shaped_company_and_visited_queries() {
    let mut manager = DatabaseManager::new();

    assert!(
        execute_sql(
            &mut manager,
            "create table users.accounts (id int, name nvarchar(50), age int)"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "create table companies.list (id int, name nvarchar(100))"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "create table places.locations (id int, name nvarchar(100))"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "insert into users.accounts values (1, 'Nikola', 33)"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "insert into users.accounts values (2, 'Lena', 29)"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "insert into users.accounts values (3, 'Mila', 41)"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "insert into companies.list values (10, 'BrainSoft')"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "insert into companies.list values (11, 'DataForge')"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "insert into places.locations values (20, 'Belgrade')"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "insert into places.locations values (21, 'Novi Sad')"
        )
        .success
    );
    assert!(execute_sql(&mut manager, "create graph edge social.relationships").success);
    assert!(execute_sql(
        &mut manager,
        "insert into graph social.relationships (users.accounts, 1, 'works_in', companies.list, 10)"
    )
    .success);
    assert!(execute_sql(
        &mut manager,
        "insert into graph social.relationships (users.accounts, 2, 'works_in', companies.list, 11)"
    )
    .success);
    assert!(execute_sql(
        &mut manager,
        "insert into graph social.relationships (users.accounts, 2, 'visited', places.locations, 21)"
    )
    .success);
    assert!(execute_sql(
        &mut manager,
        "insert into graph social.relationships (users.accounts, 3, 'visited', places.locations, 20)"
    )
    .success);

    let company_result = execute_sql(
        &mut manager,
        "select top 1 * from sys.memory_accounts for account 2 focus company",
    );
    assert!(company_result.success, "{}", company_result.message);
    let company_rows = company_result.rows.unwrap();
    assert_eq!(company_rows.len(), 1);
    assert_eq!(company_rows[0][0], "users.accounts:2");
    assert!(company_rows[0][1].contains("company DataForge"));
    assert!(!company_rows[0][1].contains("visited"));
    assert_eq!(company_rows[0][2], "schema_plus_deltas");

    let visited_result = execute_sql(
        &mut manager,
        "select top 1 * from sys.memory_accounts for account 3 focus visited",
    );
    assert!(visited_result.success, "{}", visited_result.message);
    let visited_rows = visited_result.rows.unwrap();
    assert_eq!(visited_rows.len(), 1);
    assert_eq!(visited_rows[0][0], "users.accounts:3");
    assert!(visited_rows[0][1].contains("visited Belgrade"));
    assert!(!visited_rows[0][1].contains("company"));
    assert_eq!(visited_rows[0][2], "schema_plus_deltas");
}

#[test]
fn sys_memory_accounts_requires_expected_domain_tables() {
    let mut manager = DatabaseManager::new();

    let result = execute_sql(&mut manager, "select * from sys.memory_accounts");
    assert!(!result.success);
    assert!(result
        .message
        .contains("sys.memory_accounts requires table 'users.accounts'"));
}
