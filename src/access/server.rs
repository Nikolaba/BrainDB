use std::io;
use std::sync::Mutex;

use actix_web::web;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

use crate::access::protocol::{TcpRequest, TcpResponse};
use crate::auth::service::{
    first_accessible_database, verify_password, visible_databases_for_login,
};
use crate::database::config::ServerConfig;
use crate::database::manager::DatabaseManager;
use crate::execution::executor::{execute_sql_as_api_user, execute_sql_as_tcp_user};

#[derive(Debug, Default)]
struct TcpSession {
    username: Option<String>,
    current_database: Option<String>,
}

pub async fn start_tcp_server(
    db_mgr: web::Data<Mutex<DatabaseManager>>,
    server_config: ServerConfig,
) -> io::Result<()> {
    let listener =
        TcpListener::bind((server_config.tcp_host.as_str(), server_config.tcp_port)).await?;
    run_tcp_listener(listener, db_mgr).await
}

pub async fn start_tcp_server_with_shutdown(
    db_mgr: web::Data<Mutex<DatabaseManager>>,
    server_config: ServerConfig,
    shutdown: watch::Receiver<bool>,
) -> io::Result<()> {
    let listener =
        TcpListener::bind((server_config.tcp_host.as_str(), server_config.tcp_port)).await?;
    run_tcp_listener_until_shutdown(listener, db_mgr, shutdown).await
}

pub async fn run_tcp_listener(
    listener: TcpListener,
    db_mgr: web::Data<Mutex<DatabaseManager>>,
) -> io::Result<()> {
    loop {
        let (stream, _) = listener.accept().await?;
        let shared_mgr = db_mgr.clone();
        tokio::spawn(async move {
            if let Err(error) = handle_connection(stream, shared_mgr).await {
                eprintln!("[TCP] connection error: {}", error);
            }
        });
    }
}

pub async fn run_tcp_listener_until_shutdown(
    listener: TcpListener,
    db_mgr: web::Data<Mutex<DatabaseManager>>,
    mut shutdown: watch::Receiver<bool>,
) -> io::Result<()> {
    loop {
        tokio::select! {
            changed = shutdown.changed() => {
                match changed {
                    Ok(_) if *shutdown.borrow() => break,
                    Ok(_) => continue,
                    Err(_) => break,
                }
            }
            accepted = listener.accept() => {
                let (stream, _) = accepted?;
                let shared_mgr = db_mgr.clone();
                tokio::spawn(async move {
                    if let Err(error) = handle_connection(stream, shared_mgr).await {
                        eprintln!("[TCP] connection error: {}", error);
                    }
                });
            }
        }
    }

    Ok(())
}

async fn handle_connection(
    stream: TcpStream,
    db_mgr: web::Data<Mutex<DatabaseManager>>,
) -> io::Result<()> {
    let (reader, mut writer) = stream.into_split();
    let mut lines = BufReader::new(reader).lines();
    let mut session = TcpSession::default();

    while let Some(line) = lines.next_line().await? {
        if line.trim().is_empty() {
            continue;
        }

        let response = match serde_json::from_str::<TcpRequest>(&line) {
            Ok(request) => process_request(request, &db_mgr, &mut session),
            Err(error) => TcpResponse::error(format!("Invalid TCP request: {}", error)),
        };

        let payload = serde_json::to_string(&response)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        writer.write_all(payload.as_bytes()).await?;
        writer.write_all(b"\n").await?;
    }

    Ok(())
}

fn process_request(
    request: TcpRequest,
    db_mgr: &web::Data<Mutex<DatabaseManager>>,
    session: &mut TcpSession,
) -> TcpResponse {
    match request {
        TcpRequest::Ping => TcpResponse::success("pong"),
        TcpRequest::Login { username, password } => {
            let mgr = db_mgr.lock().unwrap();
            if mgr.config.auth.logins.is_empty() {
                return TcpResponse::error("No TCP logins are configured yet.");
            }

            let login = match mgr.config.get_login(&username) {
                Some(login) => login,
                None => return TcpResponse::error("Invalid username or password"),
            };

            if !verify_password(&login.password_hash, &password) {
                return TcpResponse::error("Invalid username or password");
            }

            if !login.tcp_enabled {
                return TcpResponse::error("TCP access is disabled for this login");
            }

            session.username = Some(username.clone());
            session.current_database = first_accessible_database(&mgr.config, &username);

            let mut response = TcpResponse::success("TCP login successful.");
            response.username = Some(username.clone());
            response.current_database = session.current_database.clone();
            response.databases = Some(visible_databases_for_login(&mgr.config, &username));
            response
        }
        TcpRequest::Logout => {
            session.username = None;
            session.current_database = None;
            TcpResponse::success("Logged out from TCP session.")
        }
        TcpRequest::ListDatabases => {
            let username = match session.username.as_deref() {
                Some(username) => username,
                None => return TcpResponse::error("Authenticate first with the login action."),
            };
            let mgr = db_mgr.lock().unwrap();
            let mut response = TcpResponse::success("Visible databases loaded.");
            response.username = Some(username.to_string());
            response.current_database = session.current_database.clone();
            response.databases = Some(visible_databases_for_login(&mgr.config, username));
            response
        }
        TcpRequest::UseDatabase { database } => {
            let username = match session.username.as_deref() {
                Some(username) => username.to_string(),
                None => return TcpResponse::error("Authenticate first with the login action."),
            };
            let mut mgr = db_mgr.lock().unwrap();
            let result = execute_sql_as_tcp_user(
                &mut mgr,
                &format!("use database {}", database),
                &username,
                &mut session.current_database,
            );
            map_execution_result(result, Some(&username), session.current_database.as_deref())
        }
        TcpRequest::Execute { sql } => {
            let username = match session.username.as_deref() {
                Some(username) => username.to_string(),
                None => return TcpResponse::error("Authenticate first with the login action."),
            };
            let mut mgr = db_mgr.lock().unwrap();
            let result =
                execute_sql_as_tcp_user(&mut mgr, &sql, &username, &mut session.current_database);
            map_execution_result(result, Some(&username), session.current_database.as_deref())
        }
        TcpRequest::Save { database } => {
            let username = match session.username.as_deref() {
                Some(username) => username.to_string(),
                None => return TcpResponse::error("Authenticate first with the login action."),
            };
            let mut mgr = db_mgr.lock().unwrap();
            let target_database = database
                .or_else(|| session.current_database.clone())
                .or_else(|| first_accessible_database(&mgr.config, &username));
            let result = execute_sql_as_api_user(
                &mut mgr,
                "loadToStorage",
                &username,
                target_database.as_deref(),
            );
            map_execution_result(result, Some(&username), target_database.as_deref())
        }
    }
}

fn map_execution_result(
    result: crate::execution::result::ExecutionResult,
    username: Option<&str>,
    current_database: Option<&str>,
) -> TcpResponse {
    let mut response = if result.success {
        TcpResponse::success(result.message)
    } else {
        TcpResponse::error(result.message)
    };
    response.username = username.map(|value| value.to_string());
    response.current_database = current_database.map(|value| value.to_string());
    response.columns = result.columns;
    response.rows = result.rows;
    response
}
