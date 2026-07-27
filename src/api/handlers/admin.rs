use actix_web::{web, HttpRequest, HttpResponse, Result};
use std::sync::Mutex;

use crate::api::dto::{
    AdminLoginInfo, AdminOverviewResponse, ApiMessageResponse, CreateLoginRequest, LoginGrantInfo,
    ServerRuntimeInfo, UpdateLoginRequest,
};
use crate::api::security::require_server_admin_identity;
use crate::auth::model::{DatabaseGrant, DatabaseRole};
use crate::auth::service::{
    create_login, is_server_admin, replace_login_grants, set_login_api_enabled,
    set_login_endpoint_authoring_enabled, set_login_password, set_login_powershell_enabled,
    set_login_python_enabled, set_login_tcp_enabled,
};
use crate::database::manager::DatabaseManager;

#[utoipa::path(
    get,
    path = "/api/admin/overview",
    tag = "Admin",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Admin overview. If no logins exist yet, bootstrap_required is true and authentication is not required.", body = AdminOverviewResponse),
        (status = 401, description = "Missing or invalid bearer token", body = ApiMessageResponse),
        (status = 403, description = "Server admin access is required", body = ApiMessageResponse)
    )
)]
pub async fn overview(
    req: HttpRequest,
    db_mgr: web::Data<Mutex<DatabaseManager>>,
) -> Result<HttpResponse> {
    let mgr = db_mgr.lock().unwrap();
    let identity = match require_server_admin_identity(&req, &mgr) {
        Ok(identity) => identity,
        Err(response) => return Ok(response),
    };

    Ok(HttpResponse::Ok().json(build_admin_overview(
        &mgr,
        identity.as_ref().map(|identity| identity.username.as_str()),
    )))
}

#[utoipa::path(
    post,
    path = "/api/admin/logins",
    tag = "Admin",
    request_body = CreateLoginRequest,
    responses(
        (status = 200, description = "Login created or bootstrap admin created", body = ApiMessageResponse),
        (status = 400, description = "Invalid payload or duplicate login", body = ApiMessageResponse),
        (status = 401, description = "Missing or invalid bearer token when bootstrap is already complete", body = ApiMessageResponse),
        (status = 403, description = "Server admin access is required after bootstrap", body = ApiMessageResponse),
        (status = 500, description = "Failed to save config", body = ApiMessageResponse)
    )
)]
pub async fn create_or_bootstrap_login(
    req: HttpRequest,
    db_mgr: web::Data<Mutex<DatabaseManager>>,
    payload: web::Json<CreateLoginRequest>,
) -> Result<HttpResponse> {
    let mut mgr = db_mgr.lock().unwrap();
    let bootstrap = mgr.config.auth.logins.is_empty();
    if !bootstrap {
        if let Err(response) = require_server_admin_identity(&req, &mgr) {
            return Ok(response);
        }
    }

    let request = payload.into_inner();
    if request.username.trim().is_empty() {
        return Ok(HttpResponse::BadRequest().json(error_json("Username is required")));
    }
    if request.password.trim().is_empty() {
        return Ok(HttpResponse::BadRequest().json(error_json("Password is required")));
    }

    if let Err(message) = create_login(&mut mgr.config, request.username.clone(), &request.password)
    {
        return Ok(HttpResponse::BadRequest().json(error_json(&message)));
    }

    let grants = if bootstrap {
        vec![DatabaseGrant {
            database: "master".to_string(),
            role: DatabaseRole::Owner,
        }]
    } else {
        request
            .grants
            .into_iter()
            .map(|grant| DatabaseGrant {
                database: grant.database,
                role: grant.role,
            })
            .collect()
    };

    if let Err(message) = replace_login_grants(&mut mgr.config, &request.username, grants) {
        return Ok(HttpResponse::BadRequest().json(error_json(&message)));
    }
    if let Err(message) = set_login_api_enabled(
        &mut mgr.config,
        &request.username,
        request.api_enabled || bootstrap,
    ) {
        return Ok(HttpResponse::BadRequest().json(error_json(&message)));
    }
    if let Err(message) = set_login_tcp_enabled(
        &mut mgr.config,
        &request.username,
        request.tcp_enabled || bootstrap,
    ) {
        return Ok(HttpResponse::BadRequest().json(error_json(&message)));
    }
    if let Err(message) = set_login_python_enabled(
        &mut mgr.config,
        &request.username,
        request.python_enabled || bootstrap,
    ) {
        return Ok(HttpResponse::BadRequest().json(error_json(&message)));
    }
    if let Err(message) = set_login_powershell_enabled(
        &mut mgr.config,
        &request.username,
        request.powershell_enabled || bootstrap,
    ) {
        return Ok(HttpResponse::BadRequest().json(error_json(&message)));
    }
    if let Err(message) = set_login_endpoint_authoring_enabled(
        &mut mgr.config,
        &request.username,
        request.endpoint_authoring_enabled || bootstrap,
    ) {
        return Ok(HttpResponse::BadRequest().json(error_json(&message)));
    }

    if let Err(error) = mgr.save_config() {
        return Ok(HttpResponse::InternalServerError()
            .json(error_json(&format!("Failed to save config: {}", error))));
    }

    Ok(HttpResponse::Ok().json(ApiMessageResponse {
        success: true,
        message: if bootstrap {
            "Bootstrap admin login created.".to_string()
        } else {
            "Login created.".to_string()
        },
    }))
}

#[utoipa::path(
    put,
    path = "/api/admin/logins/{username}",
    tag = "Admin",
    security(("bearer_auth" = [])),
    params(
        ("username" = String, Path, description = "Login username to update")
    ),
    request_body = UpdateLoginRequest,
    responses(
        (status = 200, description = "Login updated", body = ApiMessageResponse),
        (status = 400, description = "Invalid update payload", body = ApiMessageResponse),
        (status = 401, description = "Missing or invalid bearer token", body = ApiMessageResponse),
        (status = 403, description = "Server admin access is required", body = ApiMessageResponse),
        (status = 404, description = "Login not found", body = ApiMessageResponse),
        (status = 500, description = "Failed to save config", body = ApiMessageResponse)
    )
)]
pub async fn update_login(
    req: HttpRequest,
    db_mgr: web::Data<Mutex<DatabaseManager>>,
    path: web::Path<String>,
    payload: web::Json<UpdateLoginRequest>,
) -> Result<HttpResponse> {
    let mut mgr = db_mgr.lock().unwrap();
    if let Err(response) = require_server_admin_identity(&req, &mgr) {
        return Ok(response);
    }

    let username = path.into_inner();
    let request = payload.into_inner();
    if mgr.config.get_login(&username).is_none() {
        return Ok(
            HttpResponse::NotFound().json(error_json(&format!("Login '{}' not found", username)))
        );
    }

    if let Some(password) = request.password.as_deref() {
        if !password.trim().is_empty() {
            if let Err(message) = set_login_password(&mut mgr.config, &username, password) {
                return Ok(HttpResponse::BadRequest().json(error_json(&message)));
            }
        }
    }

    let grants = request
        .grants
        .into_iter()
        .map(|grant| DatabaseGrant {
            database: grant.database,
            role: grant.role,
        })
        .collect();
    if let Err(message) = replace_login_grants(&mut mgr.config, &username, grants) {
        return Ok(HttpResponse::BadRequest().json(error_json(&message)));
    }
    if let Err(message) = set_login_api_enabled(&mut mgr.config, &username, request.api_enabled) {
        return Ok(HttpResponse::BadRequest().json(error_json(&message)));
    }
    if let Err(message) = set_login_tcp_enabled(&mut mgr.config, &username, request.tcp_enabled) {
        return Ok(HttpResponse::BadRequest().json(error_json(&message)));
    }
    if let Err(message) =
        set_login_python_enabled(&mut mgr.config, &username, request.python_enabled)
    {
        return Ok(HttpResponse::BadRequest().json(error_json(&message)));
    }
    if let Err(message) =
        set_login_powershell_enabled(&mut mgr.config, &username, request.powershell_enabled)
    {
        return Ok(HttpResponse::BadRequest().json(error_json(&message)));
    }
    if let Err(message) = set_login_endpoint_authoring_enabled(
        &mut mgr.config,
        &username,
        request.endpoint_authoring_enabled,
    ) {
        return Ok(HttpResponse::BadRequest().json(error_json(&message)));
    }

    if let Err(error) = mgr.save_config() {
        return Ok(HttpResponse::InternalServerError()
            .json(error_json(&format!("Failed to save config: {}", error))));
    }

    Ok(HttpResponse::Ok().json(ApiMessageResponse {
        success: true,
        message: format!("Login '{}' updated.", username),
    }))
}

fn build_admin_overview(
    mgr: &DatabaseManager,
    current_user: Option<&str>,
) -> AdminOverviewResponse {
    AdminOverviewResponse {
        bootstrap_required: mgr.config.auth.logins.is_empty(),
        current_user: current_user.map(|value| value.to_string()),
        is_server_admin: current_user
            .map(|username| is_server_admin(&mgr.config, username))
            .unwrap_or(false),
        server: ServerRuntimeInfo {
            https_enabled: mgr.config.server.https_enabled,
            https_host: mgr.config.server.https_host.clone(),
            https_port: mgr.config.server.https_port,
            tcp_enabled: mgr.config.server.tcp_enabled,
            tcp_host: mgr.config.server.tcp_host.clone(),
            tcp_port: mgr.config.server.tcp_port,
        },
        databases: mgr
            .config
            .databases
            .iter()
            .map(|database| database.name.clone())
            .collect(),
        logins: mgr
            .config
            .auth
            .logins
            .iter()
            .map(|login| AdminLoginInfo {
                username: login.username.clone(),
                api_enabled: login.api_enabled,
                tcp_enabled: login.tcp_enabled,
                python_enabled: login.python_enabled,
                powershell_enabled: login.powershell_enabled,
                endpoint_authoring_enabled: login.endpoint_authoring_enabled,
                grants: login
                    .grants
                    .iter()
                    .map(|grant| LoginGrantInfo {
                        database: grant.database.clone(),
                        role: grant.role,
                    })
                    .collect(),
            })
            .collect(),
    }
}

fn error_json(message: &str) -> ApiMessageResponse {
    ApiMessageResponse {
        success: false,
        message: message.to_string(),
    }
}
