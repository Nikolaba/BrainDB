use actix_web::{web, HttpRequest, HttpResponse, Result};
use std::sync::Mutex;

use crate::api::dto::{ApiMessageResponse, AuthProfileResponse, LoginRequest, LoginResponse};
use crate::api::security::require_api_identity;
use crate::auth::jwt::issue_token;
use crate::auth::service::{is_server_admin, verify_password};
use crate::database::config::GeneratedEndpointListenerConfig;
use crate::database::manager::DatabaseManager;

#[utoipa::path(
    post,
    path = "/api/auth/login",
    tag = "Auth",
    request_body = LoginRequest,
    responses(
        (status = 200, description = "JWT token issued successfully", body = LoginResponse),
        (status = 400, description = "No logins are configured yet", body = ApiMessageResponse),
        (status = 401, description = "Invalid username or password", body = ApiMessageResponse),
        (status = 403, description = "API access is disabled for this login", body = ApiMessageResponse),
        (status = 500, description = "Token creation failed", body = ApiMessageResponse)
    )
)]
pub async fn login(
    db_mgr: web::Data<Mutex<DatabaseManager>>,
    credentials: web::Json<LoginRequest>,
) -> Result<HttpResponse> {
    let mgr = db_mgr.lock().unwrap();

    if mgr.config.auth.logins.is_empty() {
        return Ok(HttpResponse::BadRequest().json(ApiMessageResponse {
            success: false,
            message: "No logins are configured yet. Create the first login through the web bootstrap panel or CLI."
                .to_string(),
        }));
    }

    let login = match mgr.config.get_login(&credentials.username) {
        Some(login) => login,
        None => {
            return Ok(HttpResponse::Unauthorized().json(ApiMessageResponse {
                success: false,
                message: "Invalid username or password".to_string(),
            }))
        }
    };

    if !verify_password(&login.password_hash, &credentials.password) {
        return Ok(HttpResponse::Unauthorized().json(ApiMessageResponse {
            success: false,
            message: "Invalid username or password".to_string(),
        }));
    }

    if !login.api_enabled {
        return Ok(HttpResponse::Forbidden().json(ApiMessageResponse {
            success: false,
            message: "API access is disabled for this login".to_string(),
        }));
    }

    let token = match issue_token(&mgr.config, &login.username) {
        Ok(token) => token,
        Err(message) => {
            return Ok(
                HttpResponse::InternalServerError().json(ApiMessageResponse {
                    success: false,
                    message,
                }),
            )
        }
    };

    Ok(HttpResponse::Ok().json(LoginResponse { token }))
}

#[utoipa::path(
    get,
    path = "/api/auth/profile",
    tag = "Auth",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Current authenticated login profile", body = AuthProfileResponse),
        (status = 401, description = "Missing or invalid bearer token", body = ApiMessageResponse),
        (status = 403, description = "API access is disabled for this login", body = ApiMessageResponse)
    )
)]
pub async fn profile(
    req: HttpRequest,
    db_mgr: web::Data<Mutex<DatabaseManager>>,
) -> Result<HttpResponse> {
    let mgr = db_mgr.lock().unwrap();
    let identity = match require_api_identity(&req, &mgr) {
        Ok(identity) => identity,
        Err(response) => return Ok(response),
    };
    let identity = match identity {
        Some(identity) => identity,
        None => {
            return Ok(HttpResponse::Unauthorized().json(ApiMessageResponse {
                success: false,
                message: "Login is required.".to_string(),
            }))
        }
    };

    let login = match mgr.config.get_login(&identity.username) {
        Some(login) => login,
        None => {
            return Ok(HttpResponse::Unauthorized().json(ApiMessageResponse {
                success: false,
                message: "Login from token was not found".to_string(),
            }))
        }
    };

    Ok(HttpResponse::Ok().json(AuthProfileResponse {
        username: login.username.clone(),
        is_server_admin: is_server_admin(&mgr.config, &login.username),
        api_enabled: login.api_enabled,
        tcp_enabled: login.tcp_enabled,
        python_enabled: login.python_enabled,
        powershell_enabled: login.powershell_enabled,
        endpoint_authoring_enabled: login.endpoint_authoring_enabled,
        generated_endpoints_enabled: mgr.config.server.generated_user_endpoints.enabled,
        generated_endpoints_base_url: generated_endpoints_base_url(
            &mgr.config.server.generated_user_endpoints,
        ),
    }))
}

fn generated_endpoints_base_url(config: &GeneratedEndpointListenerConfig) -> String {
    let scheme = if config.https_enabled {
        "https"
    } else {
        "http"
    };
    format!("{}://{}:{}", scheme, config.host, config.port)
}
