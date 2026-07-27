use actix_web::http::header;
use actix_web::{HttpRequest, HttpResponse};

use crate::api::dto::ApiMessageResponse;
use crate::auth::jwt::decode_token;
use crate::auth::model::{ApiIdentity, DatabaseRole};
use crate::auth::service::{is_server_admin, login_has_database_role};
use crate::database::manager::DatabaseManager;

pub fn require_api_identity(
    req: &HttpRequest,
    mgr: &DatabaseManager,
) -> Result<Option<ApiIdentity>, HttpResponse> {
    if mgr.config.auth.logins.is_empty() {
        return Ok(None);
    }

    let token = bearer_token(req).ok_or_else(|| unauthorized("Missing Bearer token"))?;
    let identity = decode_token(&mgr.config, token).map_err(|e| unauthorized(&e))?;

    let login = mgr
        .config
        .get_login(&identity.username)
        .ok_or_else(|| unauthorized("Login from token was not found"))?;

    if !login.api_enabled {
        return Err(forbidden("API access is disabled for this login"));
    }

    Ok(Some(identity))
}

pub fn require_database_role(
    identity: Option<&ApiIdentity>,
    mgr: &DatabaseManager,
    database: &str,
    role: DatabaseRole,
) -> Result<(), HttpResponse> {
    if let Some(identity) = identity {
        if !login_has_database_role(&mgr.config, &identity.username, database, role) {
            return Err(forbidden(&format!(
                "Login '{}' does not have {:?} access on database '{}'",
                identity.username, role, database
            )));
        }
    }

    Ok(())
}

pub fn require_server_admin_identity(
    req: &HttpRequest,
    mgr: &DatabaseManager,
) -> Result<Option<ApiIdentity>, HttpResponse> {
    let identity = require_api_identity(req, mgr)?;
    if mgr.config.auth.logins.is_empty() {
        return Ok(identity);
    }

    match identity {
        Some(identity) if is_server_admin(&mgr.config, &identity.username) => Ok(Some(identity)),
        Some(_) => Err(forbidden(
            "Server admin access is required for this operation",
        )),
        None => Err(unauthorized("Missing Bearer token")),
    }
}

pub fn unauthorized(message: &str) -> HttpResponse {
    HttpResponse::Unauthorized().json(ApiMessageResponse {
        success: false,
        message: message.to_string(),
    })
}

pub fn forbidden(message: &str) -> HttpResponse {
    HttpResponse::Forbidden().json(ApiMessageResponse {
        success: false,
        message: message.to_string(),
    })
}

fn bearer_token(req: &HttpRequest) -> Option<&str> {
    let header_value = req.headers().get(header::AUTHORIZATION)?.to_str().ok()?;
    header_value.strip_prefix("Bearer ")
}
