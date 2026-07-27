use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use actix_web::{test, web, App};
use serde_json::json;

use BrainDB_NEW::api;
use BrainDB_NEW::auth::model::DatabaseRole;
use BrainDB_NEW::auth::service::{create_login, grant_database_role, set_login_api_enabled};
use BrainDB_NEW::database::manager::DatabaseManager;
use BrainDB_NEW::execution::executor::execute_sql;

fn unique_temp_dir(label: &str) -> PathBuf {
    let unique = format!(
        "braindb_new_{}_{}_{}",
        label,
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let dir = std::env::temp_dir().join(unique);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn path_str(path: &Path) -> String {
    path.to_string_lossy().to_string()
}

fn isolate_to_database(manager: &mut DatabaseManager, database_name: &str) {
    manager
        .config
        .databases
        .retain(|db| db.name == database_name);
    manager.databases.retain(|name, _| name == database_name);
    manager.config.current_database = database_name.to_string();
}

fn auth_header(token: &str) -> (&'static str, String) {
    ("Authorization", format!("Bearer {}", token))
}

#[actix_web::test]
async fn api_routes_execute_queries_and_expose_catalog_state() {
    let db_state = web::Data::new(Mutex::new(DatabaseManager::new()));
    let app = test::init_service(App::new().app_data(db_state).configure(api::configure)).await;

    let create_req = test::TestRequest::post()
        .uri("/api/query")
        .set_json(json!({
            "sql": "create table users.accounts (id int, name nvarchar(50))"
        }))
        .to_request();
    let create_resp: serde_json::Value = test::call_and_read_body_json(&app, create_req).await;
    assert_eq!(create_resp["success"], true);

    let insert_req = test::TestRequest::post()
        .uri("/api/query")
        .set_json(json!({
            "sql": "insert into users.accounts values (1, 'Lena')"
        }))
        .to_request();
    let insert_resp: serde_json::Value = test::call_and_read_body_json(&app, insert_req).await;
    assert_eq!(insert_resp["success"], true);

    let select_req = test::TestRequest::post()
        .uri("/api/query")
        .set_json(json!({
            "sql": "select * from users.accounts"
        }))
        .to_request();
    let select_resp: serde_json::Value = test::call_and_read_body_json(&app, select_req).await;
    assert_eq!(select_resp["success"], true);
    assert_eq!(select_resp["columns"][0], "id");
    assert_eq!(select_resp["columns"][1], "name");
    assert_eq!(select_resp["rows"][0][0], "Int(1)");
    assert_eq!(select_resp["rows"][0][1], "Varchar(\"Lena\")");

    let tables_req = test::TestRequest::get()
        .uri("/api/databases/master/tables")
        .to_request();
    let tables_resp: serde_json::Value = test::call_and_read_body_json(&app, tables_req).await;
    assert!(tables_resp.is_array());
    assert_eq!(tables_resp[0]["name"], "users.accounts");
    assert_eq!(tables_resp[0]["rows"], 1);
}

#[actix_web::test]
async fn api_protected_routes_require_token_when_logins_exist() {
    let mut manager = DatabaseManager::new();
    create_login(&mut manager.config, "api_user".to_string(), "secret").unwrap();
    set_login_api_enabled(&mut manager.config, "api_user", true).unwrap();
    grant_database_role(
        &mut manager.config,
        "api_user",
        "master",
        DatabaseRole::Read,
    )
    .unwrap();

    let db_state = web::Data::new(Mutex::new(manager));
    let app = test::init_service(App::new().app_data(db_state).configure(api::configure)).await;

    let req = test::TestRequest::get().uri("/api/databases").to_request();
    let resp = test::call_service(&app, req).await;
    assert_eq!(resp.status(), actix_web::http::StatusCode::UNAUTHORIZED);
}

#[actix_web::test]
async fn api_login_returns_jwt_and_allows_granted_routes() {
    let mut manager = DatabaseManager::new();
    create_login(&mut manager.config, "writer".to_string(), "secret").unwrap();
    set_login_api_enabled(&mut manager.config, "writer", true).unwrap();
    grant_database_role(&mut manager.config, "writer", "master", DatabaseRole::Write).unwrap();

    let db_state = web::Data::new(Mutex::new(manager));
    let app = test::init_service(App::new().app_data(db_state).configure(api::configure)).await;

    let login_req = test::TestRequest::post()
        .uri("/api/auth/login")
        .set_json(json!({
            "username": "writer",
            "password": "secret"
        }))
        .to_request();
    let login_resp: serde_json::Value = test::call_and_read_body_json(&app, login_req).await;
    let token = login_resp["token"].as_str().unwrap().to_string();

    let create_req = test::TestRequest::post()
        .uri("/api/query")
        .insert_header(auth_header(&token))
        .set_json(json!({
            "sql": "create table users.accounts (id int, name nvarchar(50))",
            "database": "master"
        }))
        .to_request();
    let create_resp = test::call_service(&app, create_req).await;
    assert_eq!(create_resp.status(), actix_web::http::StatusCode::OK);

    let dbs_req = test::TestRequest::get()
        .uri("/api/databases")
        .insert_header(auth_header(&token))
        .to_request();
    let dbs_resp: serde_json::Value = test::call_and_read_body_json(&app, dbs_req).await;
    assert!(dbs_resp.is_array());
    assert_eq!(dbs_resp[0]["name"], "master");
}

#[actix_web::test]
async fn server_admin_can_create_database_remotely_and_use_it() {
    let mut manager = DatabaseManager::new();
    create_login(&mut manager.config, "admin".to_string(), "secret").unwrap();
    set_login_api_enabled(&mut manager.config, "admin", true).unwrap();
    grant_database_role(&mut manager.config, "admin", "master", DatabaseRole::Owner).unwrap();

    let db_state = web::Data::new(Mutex::new(manager));
    let app = test::init_service(App::new().app_data(db_state).configure(api::configure)).await;

    let login_req = test::TestRequest::post()
        .uri("/api/auth/login")
        .set_json(json!({
            "username": "admin",
            "password": "secret"
        }))
        .to_request();
    let login_resp: serde_json::Value = test::call_and_read_body_json(&app, login_req).await;
    let token = login_resp["token"].as_str().unwrap().to_string();

    let create_db_req = test::TestRequest::post()
        .uri("/api/query")
        .insert_header(auth_header(&token))
        .set_json(json!({
            "sql": "create database smoke_api_db"
        }))
        .to_request();
    let create_db_resp = test::call_service(&app, create_db_req).await;
    assert_eq!(create_db_resp.status(), actix_web::http::StatusCode::OK);

    let create_table_req = test::TestRequest::post()
        .uri("/api/query")
        .insert_header(auth_header(&token))
        .set_json(json!({
            "sql": "create table users.accounts (id int, name nvarchar(50))",
            "database": "smoke_api_db"
        }))
        .to_request();
    let create_table_resp = test::call_service(&app, create_table_req).await;
    assert_eq!(create_table_resp.status(), actix_web::http::StatusCode::OK);
}

#[actix_web::test]
async fn api_rejects_write_query_for_read_only_login() {
    let mut manager = DatabaseManager::new();
    create_login(&mut manager.config, "reader".to_string(), "secret").unwrap();
    set_login_api_enabled(&mut manager.config, "reader", true).unwrap();
    grant_database_role(&mut manager.config, "reader", "master", DatabaseRole::Read).unwrap();

    let db_state = web::Data::new(Mutex::new(manager));
    let app = test::init_service(App::new().app_data(db_state).configure(api::configure)).await;

    let login_req = test::TestRequest::post()
        .uri("/api/auth/login")
        .set_json(json!({
            "username": "reader",
            "password": "secret"
        }))
        .to_request();
    let login_resp: serde_json::Value = test::call_and_read_body_json(&app, login_req).await;
    let token = login_resp["token"].as_str().unwrap().to_string();

    let write_req = test::TestRequest::post()
        .uri("/api/query")
        .insert_header(auth_header(&token))
        .set_json(json!({
            "sql": "create table users.accounts (id int, name nvarchar(50))",
            "database": "master"
        }))
        .to_request();
    let write_resp = test::call_service(&app, write_req).await;
    assert_eq!(write_resp.status(), actix_web::http::StatusCode::FORBIDDEN);

    let body: serde_json::Value = test::read_body_json(write_resp).await;
    assert_eq!(body["success"], false);
    assert!(body["message"]
        .as_str()
        .unwrap()
        .contains("does not have Write access"));
}

#[actix_web::test]
async fn manager_with_explicit_config_path_persists_logins_to_that_file() {
    let temp_dir = unique_temp_dir("config_path_binding");
    let config_file = temp_dir.join("brain_config.json");
    let config_path = path_str(&config_file);

    let mut manager = DatabaseManager::new_with_config_path(config_path.clone());
    create_login(&mut manager.config, "nikola".to_string(), "secret").unwrap();
    set_login_api_enabled(&mut manager.config, "nikola", true).unwrap();
    grant_database_role(&mut manager.config, "nikola", "master", DatabaseRole::Owner).unwrap();
    manager.save_config().unwrap();

    let reloaded = DatabaseManager::load_from_config(&config_path).unwrap();
    let login = reloaded.config.get_login("nikola").unwrap();
    assert!(login.api_enabled);
    assert_eq!(login.grants[0].database, "master");
    assert_eq!(login.grants[0].role, DatabaseRole::Owner);

    let _ = std::fs::remove_dir_all(temp_dir);
}

#[actix_web::test]
async fn persistence_save_current_database_round_trips_snapshot() {
    let temp_dir = unique_temp_dir("snapshot_roundtrip");
    let data_file = temp_dir.join("snapshot_db.mdf");
    let config_file = temp_dir.join("snapshot_config.json");

    let mut manager = DatabaseManager::new();
    manager
        .create_database("snapshot_db".to_string(), Some(path_str(&data_file)))
        .unwrap();
    manager.use_database("snapshot_db".to_string()).unwrap();
    isolate_to_database(&mut manager, "snapshot_db");

    assert!(
        execute_sql(
            &mut manager,
            "create table users.accounts (id int, name nvarchar(50))",
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "insert into users.accounts values (3, 'SnapshotUser')",
        )
        .success
    );

    manager.save_current_database().unwrap();
    manager
        .config
        .save_to_file(&path_str(&config_file))
        .unwrap();

    let reloaded = DatabaseManager::load_from_config(&path_str(&config_file)).unwrap();
    let db = reloaded.databases.get("snapshot_db").unwrap();
    let table = db.tables.get("users.accounts").unwrap();

    assert_eq!(table.rows.len(), 1);
    assert_eq!(format!("{:?}", table.rows[0].values[0]), "Int(3)");
    assert_eq!(
        format!("{:?}", table.rows[0].values[1]),
        "Varchar(\"SnapshotUser\")"
    );

    let _ = std::fs::remove_dir_all(temp_dir);
}

#[actix_web::test]
async fn persistence_reloads_from_wal_without_snapshot_file() {
    let temp_dir = unique_temp_dir("wal_recovery");
    let data_file = temp_dir.join("wal_db.mdf");
    let config_file = temp_dir.join("wal_config.json");

    let mut manager = DatabaseManager::new();
    manager
        .create_database("wal_db".to_string(), Some(path_str(&data_file)))
        .unwrap();
    manager.use_database("wal_db".to_string()).unwrap();
    isolate_to_database(&mut manager, "wal_db");

    assert!(
        execute_sql(
            &mut manager,
            "create table users.accounts (id int, name nvarchar(50))",
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "insert into users.accounts values (9, 'WalUser')",
        )
        .success
    );

    manager
        .config
        .save_to_file(&path_str(&config_file))
        .unwrap();

    assert!(!data_file.exists(), "snapshot file should not exist yet");

    let reloaded = DatabaseManager::load_from_config(&path_str(&config_file)).unwrap();
    let db = reloaded.databases.get("wal_db").unwrap();
    let table = db.tables.get("users.accounts").unwrap();

    assert_eq!(table.rows.len(), 1);
    assert_eq!(format!("{:?}", table.rows[0].values[0]), "Int(9)");
    assert_eq!(
        format!("{:?}", table.rows[0].values[1]),
        "Varchar(\"WalUser\")"
    );

    let _ = std::fs::remove_dir_all(temp_dir);
}
