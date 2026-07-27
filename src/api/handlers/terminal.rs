use actix_web::{web, HttpRequest, HttpResponse, Result};
use std::sync::Mutex;

use crate::api::dto::{ApiMessageResponse, TerminalCommandRequest, TerminalCommandResponse};
use crate::api::security::{require_api_identity, unauthorized};
use crate::auth::model::DatabaseRole;
use crate::auth::service::login_has_database_role;
use crate::database::manager::DatabaseManager;
use crate::execution::executor::{execute_sql, execute_terminal_command_as_api_user};
use crate::parser::{self, Command};
use crate::terminal::{execute_external_runtime_command, TerminalRuntime};

#[utoipa::path(
    post,
    path = "/api/terminal/execute",
    tag = "Terminal",
    security(("bearer_auth" = [])),
    request_body = TerminalCommandRequest,
    responses(
        (status = 200, description = "Terminal command executed", body = TerminalCommandResponse),
        (status = 400, description = "Terminal command validation or execution error", body = TerminalCommandResponse),
        (status = 401, description = "Missing or invalid bearer token", body = ApiMessageResponse),
        (status = 403, description = "Permission denied", body = TerminalCommandResponse)
    )
)]
pub async fn execute_terminal(
    req: HttpRequest,
    db_mgr: web::Data<Mutex<DatabaseManager>>,
    payload: web::Json<TerminalCommandRequest>,
) -> Result<HttpResponse> {
    let mut mgr = db_mgr.lock().unwrap();
    let identity = match require_api_identity(&req, &mgr) {
        Ok(identity) => identity,
        Err(response) => return Ok(response),
    };
    let request = payload.into_inner();
    let previous_database = mgr.config.current_database.clone();
    let requested_database = request
        .database
        .clone()
        .unwrap_or_else(|| previous_database.clone());

    match request.runtime {
        TerminalRuntime::BrainDb => execute_braindb_terminal(
            &mut mgr,
            identity,
            request.command,
            request.database,
            requested_database,
            previous_database,
        ),
        TerminalRuntime::Python | TerminalRuntime::PowerShell => {
            let identity = match identity {
                Some(identity) => identity,
                None => {
                    return Ok(unauthorized(
                        "Login is required for external terminal runtimes",
                    ))
                }
            };
            let runtime_enabled = match mgr.config.get_login(&identity.username) {
                Some(login) => runtime_enabled_for_login(login, request.runtime),
                None => return Ok(unauthorized("Login from token was not found")),
            };
            if !runtime_enabled {
                return Ok(HttpResponse::Forbidden().json(response_for_runtime(
                    request.runtime,
                    false,
                    format!(
                        "{} access is disabled for login '{}'.",
                        request.runtime.display_name(),
                        identity.username
                    ),
                    None,
                    None,
                    None,
                    requested_database,
                )));
            }

            drop(mgr);
            let execution =
                execute_external_runtime_command(request.runtime, &request.command).await;
            let response = response_for_runtime(
                request.runtime,
                execution.success,
                execution.message,
                None,
                None,
                execution.exit_code,
                requested_database,
            )
            .with_output(execution.stdout, execution.stderr);

            if response.success {
                Ok(HttpResponse::Ok().json(response))
            } else if response.message.contains("disabled for login") {
                Ok(HttpResponse::Forbidden().json(response))
            } else {
                Ok(HttpResponse::BadRequest().json(response))
            }
        }
    }
}

fn is_authorization_error(message: &str) -> bool {
    message.contains("does not have")
        || message.contains("not allowed through remote access")
        || message.contains("only allowed through the web terminal")
}

fn execute_braindb_terminal(
    mgr: &mut DatabaseManager,
    identity: Option<crate::auth::model::ApiIdentity>,
    command: String,
    database: Option<String>,
    requested_database: String,
    previous_database: String,
) -> Result<HttpResponse> {
    if let Command::UseDatabase { name } = parser::parse_command(&command) {
        if mgr.config.get_database(&name).is_none() {
            return Ok(HttpResponse::BadRequest().json(response_for_runtime(
                TerminalRuntime::BrainDb,
                false,
                format!("Database '{}' does not exist", name),
                None,
                None,
                None,
                requested_database,
            )));
        }

        if let Some(identity) = identity.as_ref() {
            if !login_has_database_role(&mgr.config, &identity.username, &name, DatabaseRole::Read)
            {
                return Ok(HttpResponse::Forbidden().json(response_for_runtime(
                    TerminalRuntime::BrainDb,
                    false,
                    format!(
                        "Login '{}' does not have Read access on database '{}'.",
                        identity.username, name
                    ),
                    None,
                    None,
                    None,
                    requested_database,
                )));
            }
        }

        return Ok(HttpResponse::Ok().json(response_for_runtime(
            TerminalRuntime::BrainDb,
            true,
            format!("Switched terminal session to database '{}'.", name),
            None,
            None,
            None,
            name,
        )));
    }

    let result = if let Some(identity) = identity {
        execute_terminal_command_as_api_user(mgr, &command, &identity.username, database.as_deref())
    } else {
        if let Some(ref database) = database {
            mgr.config.current_database = database.clone();
        }
        let result = execute_sql(mgr, &command);
        mgr.config.current_database = previous_database;
        result
    };

    let response = response_for_runtime(
        TerminalRuntime::BrainDb,
        result.success,
        result.message,
        result.columns,
        result.rows,
        None,
        mgr.config.current_database.clone(),
    );

    if response.success {
        Ok(HttpResponse::Ok().json(response))
    } else if is_authorization_error(&response.message) {
        Ok(HttpResponse::Forbidden().json(response))
    } else {
        Ok(HttpResponse::BadRequest().json(response))
    }
}

fn runtime_enabled_for_login(
    login: &crate::auth::model::LoginAccount,
    runtime: TerminalRuntime,
) -> bool {
    match runtime {
        TerminalRuntime::BrainDb => true,
        TerminalRuntime::Python => login.python_enabled,
        TerminalRuntime::PowerShell => login.powershell_enabled,
    }
}

fn response_for_runtime(
    runtime: TerminalRuntime,
    success: bool,
    message: String,
    columns: Option<Vec<String>>,
    rows: Option<Vec<Vec<String>>>,
    exit_code: Option<i32>,
    current_database: String,
) -> TerminalCommandResponse {
    TerminalCommandResponse {
        runtime,
        success,
        message,
        columns,
        rows,
        stdout: None,
        stderr: None,
        exit_code,
        current_database,
    }
}

trait TerminalResponseOutputExt {
    fn with_output(self, stdout: Option<String>, stderr: Option<String>) -> Self;
}

impl TerminalResponseOutputExt for TerminalCommandResponse {
    fn with_output(mut self, stdout: Option<String>, stderr: Option<String>) -> Self {
        self.stdout = stdout;
        self.stderr = stderr;
        self
    }
}
