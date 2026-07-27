use std::path::{Path, PathBuf};
use std::process::Command as ProcessCommand;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use actix_web::{test as actix_test, web, App};
use prost::Message;
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

use BrainDB_NEW::access::protocol::{TcpRequest, TcpResponse};
use BrainDB_NEW::access::server::run_tcp_listener;
use BrainDB_NEW::api;
use BrainDB_NEW::app::web::load_rustls_config;
use BrainDB_NEW::auth::model::DatabaseRole;
use BrainDB_NEW::auth::service::{
    create_login, grant_database_role, set_login_api_enabled, set_login_endpoint_authoring_enabled,
    set_login_powershell_enabled, set_login_python_enabled, set_login_tcp_enabled,
};
use BrainDB_NEW::database::config::DatabaseConfig;
use BrainDB_NEW::database::manager::DatabaseManager;
use BrainDB_NEW::execution::executor::execute_sql;
use BrainDB_NEW::user_endpoints::{
    configure_public as configure_public_generated_endpoints, GeneratedEndpointDefinition,
    GeneratedEndpointParameter, GeneratedEndpointParameterSource, GeneratedEndpointParameterType,
    GeneratedEndpointResponseFormat,
};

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

fn auth_header(token: &str) -> (&'static str, String) {
    ("Authorization", format!("Bearer {}", token))
}

fn python_runtime_available() -> bool {
    [
        ("python", vec!["--version"]),
        ("python3", vec!["--version"]),
        ("py", vec!["-3", "--version"]),
        ("py", vec!["--version"]),
    ]
    .into_iter()
    .any(|(program, args)| runtime_candidate_available(program, &args))
}

fn powershell_runtime_available() -> bool {
    [
        (
            "pwsh",
            vec![
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "$PSVersionTable.PSVersion.ToString()",
            ],
        ),
        (
            "powershell",
            vec![
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "$PSVersionTable.PSVersion.ToString()",
            ],
        ),
    ]
    .into_iter()
    .any(|(program, args)| runtime_candidate_available(program, &args))
}

fn runtime_candidate_available(program: &str, args: &[&str]) -> bool {
    match ProcessCommand::new(program).args(args).output() {
        Ok(output) => output.status.success(),
        Err(_) => false,
    }
}

struct TcpTestClient {
    reader: tokio::io::Lines<BufReader<tokio::net::tcp::OwnedReadHalf>>,
    writer: tokio::net::tcp::OwnedWriteHalf,
}

impl TcpTestClient {
    async fn connect(addr: std::net::SocketAddr) -> Self {
        let stream = TcpStream::connect(addr).await.unwrap();
        let (reader, writer) = stream.into_split();
        Self {
            reader: BufReader::new(reader).lines(),
            writer,
        }
    }

    async fn send(&mut self, request: &TcpRequest) -> TcpResponse {
        let payload = serde_json::to_string(request).unwrap();
        self.writer.write_all(payload.as_bytes()).await.unwrap();
        self.writer.write_all(b"\n").await.unwrap();
        let line = self.reader.next_line().await.unwrap().unwrap();
        serde_json::from_str(&line).unwrap()
    }
}

#[derive(Clone, PartialEq, Message)]
struct TestGeneratedEndpointRowProto {
    #[prost(string, repeated, tag = "1")]
    pub cells: Vec<String>,
}

#[derive(Clone, PartialEq, Message)]
struct TestGeneratedEndpointResponseProto {
    #[prost(bool, tag = "1")]
    pub success: bool,
    #[prost(string, tag = "2")]
    pub endpoint: String,
    #[prost(string, tag = "3")]
    pub format: String,
    #[prost(string, tag = "4")]
    pub message: String,
    #[prost(string, repeated, tag = "5")]
    pub columns: Vec<String>,
    #[prost(message, repeated, tag = "6")]
    pub rows: Vec<TestGeneratedEndpointRowProto>,
    #[prost(uint32, tag = "7")]
    pub row_count: u32,
}

#[test]
fn server_config_round_trips_listener_settings() {
    let temp_dir = unique_temp_dir("server_config");
    let config_path = temp_dir.join("brain_config.json");

    let mut config = DatabaseConfig::new();
    config.server.https_enabled = true;
    config.server.https_host = "0.0.0.0".to_string();
    config.server.https_port = 9443;
    config.server.tls_cert_path = "./certs/dev.crt".to_string();
    config.server.tls_key_path = "./certs/dev.key".to_string();
    config.server.tcp_enabled = true;
    config.server.tcp_host = "127.0.0.1".to_string();
    config.server.tcp_port = 14330;
    config.server.generated_user_endpoints.enabled = true;
    config.server.generated_user_endpoints.https_enabled = true;
    config.server.generated_user_endpoints.host = "127.0.0.1".to_string();
    config.server.generated_user_endpoints.port = 19080;
    config.server.generated_user_endpoints.tls_cert_path = "./certs/generated.crt".to_string();
    config.server.generated_user_endpoints.tls_key_path = "./certs/generated.key".to_string();
    config.user_endpoints.push(GeneratedEndpointDefinition {
        name: "Locations by id".to_string(),
        slug: "locations-by-id".to_string(),
        database: "master".to_string(),
        query_template: "select * from users.accounts where id = @id".to_string(),
        parameters: vec![GeneratedEndpointParameter {
            name: "id".to_string(),
            data_type: GeneratedEndpointParameterType::Int,
            source: GeneratedEndpointParameterSource::Query,
        }],
        default_format: GeneratedEndpointResponseFormat::Json,
        allowed_formats: vec![
            GeneratedEndpointResponseFormat::Json,
            GeneratedEndpointResponseFormat::Xml,
            GeneratedEndpointResponseFormat::Protobuf,
        ],
        created_by: "admin".to_string(),
        created_at: "2026-01-01T00:00:00+00:00".to_string(),
        updated_at: "2026-01-01T00:00:00+00:00".to_string(),
    });

    config.save_to_file(&path_str(&config_path)).unwrap();
    let loaded = DatabaseConfig::load_from_file(&path_str(&config_path)).unwrap();

    assert!(loaded.server.https_enabled);
    assert_eq!(loaded.server.https_host, "0.0.0.0");
    assert_eq!(loaded.server.https_port, 9443);
    assert_eq!(loaded.server.tls_cert_path, "./certs/dev.crt");
    assert_eq!(loaded.server.tls_key_path, "./certs/dev.key");
    assert!(loaded.server.tcp_enabled);
    assert_eq!(loaded.server.tcp_port, 14330);
    assert!(loaded.server.generated_user_endpoints.enabled);
    assert!(loaded.server.generated_user_endpoints.https_enabled);
    assert_eq!(loaded.server.generated_user_endpoints.port, 19080);
    assert_eq!(
        loaded.server.generated_user_endpoints.tls_cert_path,
        "./certs/generated.crt"
    );
    assert_eq!(loaded.user_endpoints.len(), 1);
    assert_eq!(loaded.user_endpoints[0].slug, "locations-by-id");
    assert_eq!(loaded.user_endpoints[0].parameters[0].name, "id");

    let _ = std::fs::remove_dir_all(temp_dir);
}

#[test]
fn tls_loader_reports_missing_files() {
    let result = load_rustls_config("./missing/dev.crt", "./missing/dev.key");
    assert!(result.is_err());
}

#[test]
fn select_where_is_case_insensitive_for_columns_and_handles_quoted_strings() {
    let mut manager = DatabaseManager::new();
    let create = execute_sql(
        &mut manager,
        "create table places.locations (id int, name nvarchar(50))",
    );
    assert!(create.success);

    let insert_one = execute_sql(
        &mut manager,
        "insert into places.locations values (20, 'Belgrade')",
    );
    assert!(insert_one.success);

    let insert_two = execute_sql(
        &mut manager,
        "insert into places.locations values (21, 'Novi Sad')",
    );
    assert!(insert_two.success);

    let by_uppercase_column =
        execute_sql(&mut manager, "select * from places.locations where ID = 20");
    assert!(by_uppercase_column.success);
    assert_eq!(by_uppercase_column.rows.unwrap().len(), 1);

    let by_quoted_string = execute_sql(
        &mut manager,
        "select * from places.locations where name = 'Belgrade'",
    );
    assert!(by_quoted_string.success);
    let rows = by_quoted_string.rows.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0][1], "Varchar(\"Belgrade\")");
}

#[actix_web::test]
async fn swagger_openapi_json_is_available() {
    let db_state = web::Data::new(Mutex::new(DatabaseManager::new()));
    let app =
        actix_test::init_service(App::new().app_data(db_state).configure(api::configure)).await;

    let req = actix_test::TestRequest::get()
        .uri("/api/openapi.json")
        .to_request();
    let body: serde_json::Value = actix_test::call_and_read_body_json(&app, req).await;

    assert_eq!(body["info"]["title"], "BrainDB API");
    assert!(body["paths"]["/api/auth/login"].is_object());
    assert!(body["paths"]["/api/auth/profile"].is_object());
    assert!(body["paths"]["/api/admin/generated-endpoint-settings"].is_object());
    assert!(body["paths"]["/api/user-endpoints"].is_object());
    assert!(body["paths"]["/api/user-endpoints/{slug}"].is_object());
    assert!(body["paths"]["/endpoints/{slug}"].is_object());
    assert!(body["paths"]["/api/databases/{name}"].is_object());
    assert!(body["paths"]["/api/query"].is_object());
    assert!(body["paths"]["/api/terminal/execute"].is_object());
    assert!(body["components"]["schemas"]["TerminalRuntime"].is_object());
    assert!(
        body["components"]["schemas"]["TerminalCommandRequest"]["properties"]["runtime"]
            .is_object()
    );
    assert!(body["components"]["schemas"]["GeneratedEndpointInfo"].is_object());
    assert!(body["components"]["schemas"]["GeneratedEndpointResponseFormat"].is_object());
    assert!(body["components"]["schemas"]["AuthProfileResponse"].is_object());
}

#[actix_web::test]
async fn admin_api_bootstrap_and_overview_flow() {
    let db_state = web::Data::new(Mutex::new(DatabaseManager::new()));
    let app =
        actix_test::init_service(App::new().app_data(db_state).configure(api::configure)).await;

    let overview_req = actix_test::TestRequest::get()
        .uri("/api/admin/overview")
        .to_request();
    let overview: serde_json::Value = actix_test::call_and_read_body_json(&app, overview_req).await;
    assert_eq!(overview["bootstrap_required"], true);

    let create_req = actix_test::TestRequest::post()
        .uri("/api/admin/logins")
        .set_json(json!({
            "username": "admin",
            "password": "secret",
            "api_enabled": true,
            "tcp_enabled": true,
            "python_enabled": true,
            "powershell_enabled": true,
            "endpoint_authoring_enabled": true,
            "grants": []
        }))
        .to_request();
    let create_resp: serde_json::Value =
        actix_test::call_and_read_body_json(&app, create_req).await;
    assert_eq!(create_resp["success"], true);

    let login_req = actix_test::TestRequest::post()
        .uri("/api/auth/login")
        .set_json(json!({
            "username": "admin",
            "password": "secret"
        }))
        .to_request();
    let login_resp: serde_json::Value = actix_test::call_and_read_body_json(&app, login_req).await;
    let token = login_resp["token"].as_str().unwrap().to_string();

    let authed_overview_req = actix_test::TestRequest::get()
        .uri("/api/admin/overview")
        .insert_header(auth_header(&token))
        .to_request();
    let authed_overview: serde_json::Value =
        actix_test::call_and_read_body_json(&app, authed_overview_req).await;
    assert_eq!(authed_overview["bootstrap_required"], false);
    assert_eq!(authed_overview["current_user"], "admin");
    assert_eq!(authed_overview["is_server_admin"], true);
    assert_eq!(authed_overview["logins"][0]["tcp_enabled"], true);
    assert_eq!(authed_overview["logins"][0]["python_enabled"], true);
    assert_eq!(authed_overview["logins"][0]["powershell_enabled"], true);
    assert_eq!(
        authed_overview["logins"][0]["endpoint_authoring_enabled"],
        true
    );

    let profile_req = actix_test::TestRequest::get()
        .uri("/api/auth/profile")
        .insert_header(auth_header(&token))
        .to_request();
    let profile: serde_json::Value = actix_test::call_and_read_body_json(&app, profile_req).await;
    assert_eq!(profile["username"], "admin");
    assert_eq!(profile["is_server_admin"], true);
    assert_eq!(profile["endpoint_authoring_enabled"], true);
    assert_eq!(
        profile["generated_endpoints_base_url"],
        "http://127.0.0.1:9080"
    );
}

#[actix_web::test]
async fn terminal_api_executes_run_bql_for_server_admin() {
    let temp_dir = unique_temp_dir("terminal_run_bql");
    let script_path = temp_dir.join("seed.bql");
    std::fs::write(
        &script_path,
        "create table users.accounts (id int, name nvarchar(50));\ninsert into users.accounts values (1, 'Nikola');\n",
    )
    .unwrap();

    let mut manager = DatabaseManager::new();
    create_login(&mut manager.config, "admin".to_string(), "secret").unwrap();
    set_login_api_enabled(&mut manager.config, "admin", true).unwrap();
    grant_database_role(&mut manager.config, "admin", "master", DatabaseRole::Owner).unwrap();

    let db_state = web::Data::new(Mutex::new(manager));
    let app =
        actix_test::init_service(App::new().app_data(db_state).configure(api::configure)).await;

    let login_req = actix_test::TestRequest::post()
        .uri("/api/auth/login")
        .set_json(json!({
            "username": "admin",
            "password": "secret"
        }))
        .to_request();
    let login_resp: serde_json::Value = actix_test::call_and_read_body_json(&app, login_req).await;
    let token = login_resp["token"].as_str().unwrap().to_string();

    let run_req = actix_test::TestRequest::post()
        .uri("/api/terminal/execute")
        .insert_header(auth_header(&token))
        .set_json(json!({
            "runtime": "braindb",
            "command": format!("run '{}'", path_str(&script_path)),
            "database": "master"
        }))
        .to_request();
    let run_resp = actix_test::call_service(&app, run_req).await;
    assert_eq!(run_resp.status(), actix_web::http::StatusCode::OK);

    let select_req = actix_test::TestRequest::post()
        .uri("/api/terminal/execute")
        .insert_header(auth_header(&token))
        .set_json(json!({
            "runtime": "braindb",
            "command": "select * from users.accounts",
            "database": "master"
        }))
        .to_request();
    let select_body: serde_json::Value =
        actix_test::call_and_read_body_json(&app, select_req).await;
    assert_eq!(select_body["rows"][0][1], "Varchar(\"Nikola\")");

    let _ = std::fs::remove_dir_all(temp_dir);
}

#[actix_web::test]
async fn terminal_api_executes_python_when_enabled() {
    if !python_runtime_available() {
        return;
    }

    let mut manager = DatabaseManager::new();
    create_login(&mut manager.config, "python_user".to_string(), "secret").unwrap();
    set_login_api_enabled(&mut manager.config, "python_user", true).unwrap();
    set_login_python_enabled(&mut manager.config, "python_user", true).unwrap();

    let db_state = web::Data::new(Mutex::new(manager));
    let app =
        actix_test::init_service(App::new().app_data(db_state).configure(api::configure)).await;

    let login_req = actix_test::TestRequest::post()
        .uri("/api/auth/login")
        .set_json(json!({
            "username": "python_user",
            "password": "secret"
        }))
        .to_request();
    let login_resp: serde_json::Value = actix_test::call_and_read_body_json(&app, login_req).await;
    let token = login_resp["token"].as_str().unwrap().to_string();

    let exec_req = actix_test::TestRequest::post()
        .uri("/api/terminal/execute")
        .insert_header(auth_header(&token))
        .set_json(json!({
            "runtime": "python",
            "command": "print('python ok')"
        }))
        .to_request();
    let body: serde_json::Value = actix_test::call_and_read_body_json(&app, exec_req).await;

    assert_eq!(body["success"], true);
    assert_eq!(body["runtime"], "python");
    assert_eq!(body["stdout"], "python ok");
}

#[actix_web::test]
async fn terminal_api_rejects_python_without_permission() {
    let mut manager = DatabaseManager::new();
    create_login(&mut manager.config, "locked_user".to_string(), "secret").unwrap();
    set_login_api_enabled(&mut manager.config, "locked_user", true).unwrap();

    let db_state = web::Data::new(Mutex::new(manager));
    let app =
        actix_test::init_service(App::new().app_data(db_state).configure(api::configure)).await;

    let login_req = actix_test::TestRequest::post()
        .uri("/api/auth/login")
        .set_json(json!({
            "username": "locked_user",
            "password": "secret"
        }))
        .to_request();
    let login_resp: serde_json::Value = actix_test::call_and_read_body_json(&app, login_req).await;
    let token = login_resp["token"].as_str().unwrap().to_string();

    let exec_req = actix_test::TestRequest::post()
        .uri("/api/terminal/execute")
        .insert_header(auth_header(&token))
        .set_json(json!({
            "runtime": "python",
            "command": "print('nope')"
        }))
        .to_request();
    let response = actix_test::call_service(&app, exec_req).await;
    assert_eq!(response.status(), actix_web::http::StatusCode::FORBIDDEN);
}

#[actix_web::test]
async fn terminal_api_executes_powershell_when_enabled() {
    if !powershell_runtime_available() {
        return;
    }

    let mut manager = DatabaseManager::new();
    create_login(&mut manager.config, "ps_user".to_string(), "secret").unwrap();
    set_login_api_enabled(&mut manager.config, "ps_user", true).unwrap();
    set_login_powershell_enabled(&mut manager.config, "ps_user", true).unwrap();

    let db_state = web::Data::new(Mutex::new(manager));
    let app =
        actix_test::init_service(App::new().app_data(db_state).configure(api::configure)).await;

    let login_req = actix_test::TestRequest::post()
        .uri("/api/auth/login")
        .set_json(json!({
            "username": "ps_user",
            "password": "secret"
        }))
        .to_request();
    let login_resp: serde_json::Value = actix_test::call_and_read_body_json(&app, login_req).await;
    let token = login_resp["token"].as_str().unwrap().to_string();

    let exec_req = actix_test::TestRequest::post()
        .uri("/api/terminal/execute")
        .insert_header(auth_header(&token))
        .set_json(json!({
            "runtime": "powershell",
            "command": "Write-Output 'powershell ok'"
        }))
        .to_request();
    let body: serde_json::Value = actix_test::call_and_read_body_json(&app, exec_req).await;

    assert_eq!(body["success"], true);
    assert_eq!(body["runtime"], "powershell");
    assert_eq!(body["stdout"], "powershell ok");
}

#[actix_web::test]
async fn admin_api_updates_user_access_and_grants() {
    let mut manager = DatabaseManager::new();
    create_login(&mut manager.config, "admin".to_string(), "secret").unwrap();
    set_login_api_enabled(&mut manager.config, "admin", true).unwrap();
    set_login_tcp_enabled(&mut manager.config, "admin", true).unwrap();
    grant_database_role(&mut manager.config, "admin", "master", DatabaseRole::Owner).unwrap();

    let db_state = web::Data::new(Mutex::new(manager));
    let app =
        actix_test::init_service(App::new().app_data(db_state).configure(api::configure)).await;

    let login_req = actix_test::TestRequest::post()
        .uri("/api/auth/login")
        .set_json(json!({
            "username": "admin",
            "password": "secret"
        }))
        .to_request();
    let login_resp: serde_json::Value = actix_test::call_and_read_body_json(&app, login_req).await;
    let token = login_resp["token"].as_str().unwrap().to_string();

    let create_req = actix_test::TestRequest::post()
        .uri("/api/admin/logins")
        .insert_header(auth_header(&token))
        .set_json(json!({
            "username": "reader",
            "password": "reader-secret",
            "api_enabled": true,
            "tcp_enabled": false,
            "python_enabled": false,
            "powershell_enabled": false,
            "endpoint_authoring_enabled": false,
            "grants": [
                { "database": "master", "role": "read" }
            ]
        }))
        .to_request();
    let create_resp: serde_json::Value =
        actix_test::call_and_read_body_json(&app, create_req).await;
    assert_eq!(create_resp["success"], true);

    let update_req = actix_test::TestRequest::put()
        .uri("/api/admin/logins/reader")
        .insert_header(auth_header(&token))
        .set_json(json!({
            "password": null,
            "api_enabled": true,
            "tcp_enabled": true,
            "python_enabled": true,
            "powershell_enabled": true,
            "endpoint_authoring_enabled": true,
            "grants": [
                { "database": "master", "role": "write" }
            ]
        }))
        .to_request();
    let update_resp: serde_json::Value =
        actix_test::call_and_read_body_json(&app, update_req).await;
    assert_eq!(update_resp["success"], true);

    let overview_req = actix_test::TestRequest::get()
        .uri("/api/admin/overview")
        .insert_header(auth_header(&token))
        .to_request();
    let overview: serde_json::Value = actix_test::call_and_read_body_json(&app, overview_req).await;
    let reader = overview["logins"]
        .as_array()
        .unwrap()
        .iter()
        .find(|login| login["username"] == "reader")
        .unwrap();
    assert_eq!(reader["tcp_enabled"], true);
    assert_eq!(reader["python_enabled"], true);
    assert_eq!(reader["powershell_enabled"], true);
    assert_eq!(reader["endpoint_authoring_enabled"], true);
    assert_eq!(reader["grants"][0]["role"], "write");
}

#[actix_web::test]
async fn generated_endpoint_settings_and_dispatch_support_multiple_formats() {
    let mut manager = DatabaseManager::new();
    execute_sql(
        &mut manager,
        "create table users.accounts (id int, name nvarchar(50))",
    );
    execute_sql(
        &mut manager,
        "insert into users.accounts values (1, 'Nikola')",
    );
    execute_sql(
        &mut manager,
        "insert into users.accounts values (2, 'Jelena')",
    );

    create_login(&mut manager.config, "admin".to_string(), "secret").unwrap();
    set_login_api_enabled(&mut manager.config, "admin", true).unwrap();
    set_login_tcp_enabled(&mut manager.config, "admin", true).unwrap();
    grant_database_role(&mut manager.config, "admin", "master", DatabaseRole::Owner).unwrap();

    create_login(&mut manager.config, "author".to_string(), "secret").unwrap();
    set_login_api_enabled(&mut manager.config, "author", true).unwrap();
    set_login_endpoint_authoring_enabled(&mut manager.config, "author", true).unwrap();
    grant_database_role(&mut manager.config, "author", "master", DatabaseRole::Read).unwrap();

    let db_state = web::Data::new(Mutex::new(manager));
    let app = actix_test::init_service(
        App::new()
            .app_data(db_state)
            .configure(api::configure)
            .configure(configure_public_generated_endpoints),
    )
    .await;

    let admin_login_req = actix_test::TestRequest::post()
        .uri("/api/auth/login")
        .set_json(json!({
            "username": "admin",
            "password": "secret"
        }))
        .to_request();
    let admin_login_resp: serde_json::Value =
        actix_test::call_and_read_body_json(&app, admin_login_req).await;
    let admin_token = admin_login_resp["token"].as_str().unwrap().to_string();

    let author_login_req = actix_test::TestRequest::post()
        .uri("/api/auth/login")
        .set_json(json!({
            "username": "author",
            "password": "secret"
        }))
        .to_request();
    let author_login_resp: serde_json::Value =
        actix_test::call_and_read_body_json(&app, author_login_req).await;
    let author_token = author_login_resp["token"].as_str().unwrap().to_string();

    let settings_req = actix_test::TestRequest::put()
        .uri("/api/admin/generated-endpoint-settings")
        .insert_header(auth_header(&admin_token))
        .set_json(json!({
            "enabled": true,
            "https_enabled": false,
            "host": "127.0.0.1",
            "port": 19080,
            "tls_cert_path": "./certs/generated.crt",
            "tls_key_path": "./certs/generated.key"
        }))
        .to_request();
    let settings_resp: serde_json::Value =
        actix_test::call_and_read_body_json(&app, settings_req).await;
    assert_eq!(settings_resp["success"], true);

    let create_req = actix_test::TestRequest::post()
        .uri("/api/user-endpoints")
        .insert_header(auth_header(&author_token))
        .set_json(json!({
            "name": "Account by id",
            "slug": "account-by-id",
            "database": "master",
            "query_template": "select * from users.accounts where id = @id",
            "parameters": [
                { "name": "id", "data_type": "int", "source": "query" }
            ],
            "default_format": "json",
            "allowed_formats": ["json", "xml", "protobuf"]
        }))
        .to_request();
    let created_endpoint: serde_json::Value =
        actix_test::call_and_read_body_json(&app, create_req).await;
    assert_eq!(created_endpoint["slug"], "account-by-id");
    assert_eq!(
        created_endpoint["preview_url"],
        "http://127.0.0.1:19080/endpoints/account-by-id"
    );

    let list_req = actix_test::TestRequest::get()
        .uri("/api/user-endpoints")
        .insert_header(auth_header(&author_token))
        .to_request();
    let endpoint_list: serde_json::Value =
        actix_test::call_and_read_body_json(&app, list_req).await;
    assert_eq!(endpoint_list.as_array().unwrap().len(), 1);
    assert_eq!(endpoint_list[0]["can_manage"], true);

    let json_public_req = actix_test::TestRequest::get()
        .uri("/endpoints/account-by-id?id=1&format=json")
        .insert_header(auth_header(&author_token))
        .to_request();
    let json_public_body: serde_json::Value =
        actix_test::call_and_read_body_json(&app, json_public_req).await;
    assert_eq!(json_public_body["success"], true);
    assert_eq!(json_public_body["endpoint"], "account-by-id");
    assert_eq!(json_public_body["row_count"], 1);
    assert_eq!(
        json_public_body["rows"][0]["cells"][1],
        "Varchar(\"Nikola\")"
    );

    let xml_public_req = actix_test::TestRequest::get()
        .uri("/endpoints/account-by-id?id=2&format=xml")
        .insert_header(auth_header(&author_token))
        .to_request();
    let xml_public_resp = actix_test::call_service(&app, xml_public_req).await;
    assert_eq!(xml_public_resp.status(), actix_web::http::StatusCode::OK);
    assert_eq!(
        xml_public_resp
            .headers()
            .get("content-type")
            .unwrap()
            .to_str()
            .unwrap(),
        "application/xml; charset=utf-8"
    );
    let xml_body =
        String::from_utf8(actix_test::read_body(xml_public_resp).await.to_vec()).unwrap();
    assert!(xml_body.contains("<endpoint>account-by-id</endpoint>"));
    assert!(
        xml_body.contains("Varchar(&quot;Jelena&quot;)")
            || xml_body.contains("Varchar(\"Jelena\")")
    );

    let proto_public_req = actix_test::TestRequest::get()
        .uri("/endpoints/account-by-id?id=1&format=protobuf")
        .insert_header(auth_header(&author_token))
        .to_request();
    let proto_public_resp = actix_test::call_service(&app, proto_public_req).await;
    assert_eq!(proto_public_resp.status(), actix_web::http::StatusCode::OK);
    assert_eq!(
        proto_public_resp
            .headers()
            .get("content-type")
            .unwrap()
            .to_str()
            .unwrap(),
        "application/x-protobuf"
    );
    let proto_body = actix_test::read_body(proto_public_resp).await;
    let decoded = TestGeneratedEndpointResponseProto::decode(proto_body.as_ref()).unwrap();
    assert!(decoded.success);
    assert_eq!(decoded.endpoint, "account-by-id");
    assert_eq!(decoded.row_count, 1);
    assert_eq!(decoded.rows[0].cells[1], "Varchar(\"Nikola\")");
}

#[actix_web::test]
async fn generated_endpoint_api_enforces_authoring_permission_and_read_only_guard() {
    let mut manager = DatabaseManager::new();
    execute_sql(
        &mut manager,
        "create table users.accounts (id int, name nvarchar(50))",
    );

    create_login(&mut manager.config, "admin".to_string(), "secret").unwrap();
    set_login_api_enabled(&mut manager.config, "admin", true).unwrap();
    grant_database_role(&mut manager.config, "admin", "master", DatabaseRole::Owner).unwrap();

    create_login(&mut manager.config, "author".to_string(), "secret").unwrap();
    set_login_api_enabled(&mut manager.config, "author", true).unwrap();
    set_login_endpoint_authoring_enabled(&mut manager.config, "author", true).unwrap();
    grant_database_role(&mut manager.config, "author", "master", DatabaseRole::Read).unwrap();

    create_login(&mut manager.config, "reader".to_string(), "secret").unwrap();
    set_login_api_enabled(&mut manager.config, "reader", true).unwrap();
    grant_database_role(&mut manager.config, "reader", "master", DatabaseRole::Read).unwrap();

    let db_state = web::Data::new(Mutex::new(manager));
    let app = actix_test::init_service(
        App::new()
            .app_data(db_state)
            .configure(api::configure)
            .configure(configure_public_generated_endpoints),
    )
    .await;

    let author_login_req = actix_test::TestRequest::post()
        .uri("/api/auth/login")
        .set_json(json!({
            "username": "author",
            "password": "secret"
        }))
        .to_request();
    let author_login_resp: serde_json::Value =
        actix_test::call_and_read_body_json(&app, author_login_req).await;
    let author_token = author_login_resp["token"].as_str().unwrap().to_string();

    let reader_login_req = actix_test::TestRequest::post()
        .uri("/api/auth/login")
        .set_json(json!({
            "username": "reader",
            "password": "secret"
        }))
        .to_request();
    let reader_login_resp: serde_json::Value =
        actix_test::call_and_read_body_json(&app, reader_login_req).await;
    let reader_token = reader_login_resp["token"].as_str().unwrap().to_string();

    let forbidden_create_req = actix_test::TestRequest::post()
        .uri("/api/user-endpoints")
        .insert_header(auth_header(&reader_token))
        .set_json(json!({
            "name": "Blocked endpoint",
            "slug": "blocked-endpoint",
            "database": "master",
            "query_template": "select * from users.accounts where id = @id",
            "parameters": [
                { "name": "id", "data_type": "int", "source": "query" }
            ],
            "default_format": "json",
            "allowed_formats": ["json"]
        }))
        .to_request();
    let forbidden_create_resp = actix_test::call_service(&app, forbidden_create_req).await;
    assert_eq!(
        forbidden_create_resp.status(),
        actix_web::http::StatusCode::FORBIDDEN
    );

    let write_query_req = actix_test::TestRequest::post()
        .uri("/api/user-endpoints")
        .insert_header(auth_header(&author_token))
        .set_json(json!({
            "name": "Delete endpoint",
            "slug": "delete-endpoint",
            "database": "master",
            "query_template": "delete from users.accounts where id = @id",
            "parameters": [
                { "name": "id", "data_type": "int", "source": "query" }
            ],
            "default_format": "json",
            "allowed_formats": ["json"]
        }))
        .to_request();
    let write_query_body: serde_json::Value =
        actix_test::call_and_read_body_json(&app, write_query_req).await;
    assert_eq!(write_query_body["success"], false);
    assert!(write_query_body["message"]
        .as_str()
        .unwrap()
        .contains("read-only SELECT"));
}

#[actix_web::test]
async fn server_admin_can_drop_database_via_api() {
    let temp_dir = unique_temp_dir("drop_database_api");
    let data_file = temp_dir.join("analytics_drop_test.mdf");
    std::fs::write(&data_file, "placeholder").unwrap();

    let mut manager = DatabaseManager::new();
    manager
        .create_database("analytics".to_string(), Some(path_str(&data_file)))
        .unwrap();
    create_login(&mut manager.config, "admin".to_string(), "secret").unwrap();
    set_login_api_enabled(&mut manager.config, "admin", true).unwrap();
    grant_database_role(&mut manager.config, "admin", "master", DatabaseRole::Owner).unwrap();

    let db_state = web::Data::new(Mutex::new(manager));
    let app =
        actix_test::init_service(App::new().app_data(db_state).configure(api::configure)).await;

    let login_req = actix_test::TestRequest::post()
        .uri("/api/auth/login")
        .set_json(json!({
            "username": "admin",
            "password": "secret"
        }))
        .to_request();
    let login_resp: serde_json::Value = actix_test::call_and_read_body_json(&app, login_req).await;
    let token = login_resp["token"].as_str().unwrap().to_string();

    let drop_req = actix_test::TestRequest::delete()
        .uri("/api/databases/analytics")
        .insert_header(auth_header(&token))
        .to_request();
    let drop_body: serde_json::Value = actix_test::call_and_read_body_json(&app, drop_req).await;
    assert_eq!(drop_body["success"], true);

    let list_req = actix_test::TestRequest::get()
        .uri("/api/databases")
        .insert_header(auth_header(&token))
        .to_request();
    let databases: serde_json::Value = actix_test::call_and_read_body_json(&app, list_req).await;
    assert!(!databases
        .as_array()
        .unwrap()
        .iter()
        .any(|db| db["name"] == "analytics"));
    assert!(!data_file.exists());

    let _ = std::fs::remove_dir_all(temp_dir);
}

#[actix_web::test]
async fn catalog_graphs_reports_unique_node_count_from_edges() {
    let mut manager = DatabaseManager::new();
    create_login(&mut manager.config, "admin".to_string(), "secret").unwrap();
    set_login_api_enabled(&mut manager.config, "admin", true).unwrap();
    grant_database_role(&mut manager.config, "admin", "master", DatabaseRole::Owner).unwrap();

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
            "insert into users.accounts values (1, 'Nikola')"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "insert into users.accounts values (2, 'Lena')"
        )
        .success
    );
    assert!(
        execute_sql(
            &mut manager,
            "insert into users.accounts values (3, 'Mila')"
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
        "insert into graph social.relationships (users.accounts, 3, 'visited', places.locations, 20)"
    )
    .success);
    assert!(execute_sql(
        &mut manager,
        "insert into graph social.relationships (users.accounts, 2, 'visited', places.locations, 21)"
    )
    .success);

    let db_state = web::Data::new(Mutex::new(manager));
    let app =
        actix_test::init_service(App::new().app_data(db_state).configure(api::configure)).await;

    let login_req = actix_test::TestRequest::post()
        .uri("/api/auth/login")
        .set_json(json!({
            "username": "admin",
            "password": "secret"
        }))
        .to_request();
    let login_resp: serde_json::Value = actix_test::call_and_read_body_json(&app, login_req).await;
    let token = login_resp["token"].as_str().unwrap().to_string();

    let graphs_req = actix_test::TestRequest::get()
        .uri("/api/databases/master/graphs")
        .insert_header(auth_header(&token))
        .to_request();
    let graphs: serde_json::Value = actix_test::call_and_read_body_json(&app, graphs_req).await;

    assert_eq!(graphs[0]["name"], "social.relationships");
    assert_eq!(graphs[0]["nodes"], 7);
    assert_eq!(graphs[0]["edges"], 4);
}

#[actix_web::test]
async fn tcp_protocol_keeps_use_database_scoped_per_connection() {
    let mut manager = DatabaseManager::new();
    manager
        .create_database(
            "analytics".to_string(),
            Some("./analytics_access.mdf".to_string()),
        )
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
            "insert into users.accounts values (1, 'Master')"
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
            "insert into users.accounts values (2, 'Analytics')"
        )
        .success
    );
    manager.use_database("master".to_string()).unwrap();

    create_login(&mut manager.config, "tcp_user".to_string(), "secret").unwrap();
    set_login_tcp_enabled(&mut manager.config, "tcp_user", true).unwrap();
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

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shared = web::Data::new(Mutex::new(manager));
    let server = tokio::spawn(run_tcp_listener(listener, shared));

    let mut client_one = TcpTestClient::connect(addr).await;
    let mut client_two = TcpTestClient::connect(addr).await;

    let login_one = client_one
        .send(&TcpRequest::Login {
            username: "tcp_user".to_string(),
            password: "secret".to_string(),
        })
        .await;
    assert!(login_one.success);
    assert_eq!(login_one.current_database.as_deref(), Some("master"));

    let login_two = client_two
        .send(&TcpRequest::Login {
            username: "tcp_user".to_string(),
            password: "secret".to_string(),
        })
        .await;
    assert!(login_two.success);
    assert_eq!(login_two.current_database.as_deref(), Some("master"));

    let use_analytics = client_one
        .send(&TcpRequest::UseDatabase {
            database: "analytics".to_string(),
        })
        .await;
    assert!(use_analytics.success);
    assert_eq!(use_analytics.current_database.as_deref(), Some("analytics"));

    let analytics_rows = client_one
        .send(&TcpRequest::Execute {
            sql: "select * from users.accounts".to_string(),
        })
        .await;
    assert!(analytics_rows.success);
    assert_eq!(analytics_rows.rows.unwrap()[0][1], "Varchar(\"Analytics\")");

    let master_rows = client_two
        .send(&TcpRequest::Execute {
            sql: "select * from users.accounts".to_string(),
        })
        .await;
    assert!(master_rows.success);
    assert_eq!(master_rows.rows.unwrap()[0][1], "Varchar(\"Master\")");

    server.abort();
}

#[actix_web::test]
async fn tcp_protocol_enforces_write_permissions() {
    let mut manager = DatabaseManager::new();
    assert!(
        execute_sql(
            &mut manager,
            "create table users.accounts (id int, name nvarchar(50))"
        )
        .success
    );

    create_login(&mut manager.config, "reader".to_string(), "secret").unwrap();
    set_login_tcp_enabled(&mut manager.config, "reader", true).unwrap();
    grant_database_role(&mut manager.config, "reader", "master", DatabaseRole::Read).unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shared = web::Data::new(Mutex::new(manager));
    let server = tokio::spawn(run_tcp_listener(listener, shared));

    let mut client = TcpTestClient::connect(addr).await;
    let login = client
        .send(&TcpRequest::Login {
            username: "reader".to_string(),
            password: "secret".to_string(),
        })
        .await;
    assert!(login.success);

    let write_attempt = client
        .send(&TcpRequest::Execute {
            sql: "insert into users.accounts values (7, 'Denied')".to_string(),
        })
        .await;
    assert!(!write_attempt.success);
    assert!(write_attempt.message.contains("does not have Write access"));

    server.abort();
}
