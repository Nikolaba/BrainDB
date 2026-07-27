use actix_web::{web, HttpRequest, HttpResponse, Result};
use std::sync::Mutex;

use crate::agent::dto::{AgentQuery, AgentResponse, CreateSessionResponse, ExperiencePayload, StoreResult};
use crate::agent::experience::store_experience;
use crate::agent::service::execute_agent_query;
use crate::agent::session::SessionManager;
use crate::api::dto::ApiMessageResponse;
use crate::api::security::require_api_identity;
use crate::database::manager::DatabaseManager;

#[utoipa::path(
    post,
    path = "/api/agent/session",
    tag = "Agent",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Agent session created", body = CreateSessionResponse),
        (status = 401, description = "Missing or invalid bearer token", body = ApiMessageResponse)
    )
)]
pub async fn create_session(
    req: HttpRequest,
    db_mgr: web::Data<Mutex<DatabaseManager>>,
    sessions: web::Data<Mutex<SessionManager>>,
) -> Result<HttpResponse> {
    let mgr = db_mgr.lock().unwrap();
    if let Err(response) = require_api_identity(&req, &mgr) {
        return Ok(response);
    }
    drop(mgr);

    let mut session_mgr = sessions.lock().unwrap();
    let session_id = session_mgr.create_session();
    Ok(HttpResponse::Ok().json(CreateSessionResponse { session_id }))
}

#[utoipa::path(
    post,
    path = "/api/agent/query",
    tag = "Agent",
    security(("bearer_auth" = [])),
    request_body = AgentQuery,
    responses(
        (status = 200, description = "Agent memories", body = AgentResponse),
        (status = 400, description = "Query failed", body = ApiMessageResponse),
        (status = 401, description = "Missing or invalid bearer token", body = ApiMessageResponse),
        (status = 404, description = "Session not found", body = ApiMessageResponse)
    )
)]
pub async fn agent_query(
    req: HttpRequest,
    db_mgr: web::Data<Mutex<DatabaseManager>>,
    sessions: web::Data<Mutex<SessionManager>>,
    body: web::Json<AgentQuery>,
) -> Result<HttpResponse> {
    let mut mgr = db_mgr.lock().unwrap();
    if let Err(response) = require_api_identity(&req, &mgr) {
        return Ok(response);
    }

    let mut session_mgr = sessions.lock().unwrap();
    match execute_agent_query(&mut mgr, &mut session_mgr, body.into_inner()) {
        Ok(response) => Ok(HttpResponse::Ok().json(response)),
        Err(err) => Ok(agent_error_response(err)),
    }
}

#[utoipa::path(
    post,
    path = "/api/agent/experience",
    tag = "Agent",
    security(("bearer_auth" = [])),
    request_body = ExperiencePayload,
    responses(
        (status = 200, description = "Experience stored", body = StoreResult),
        (status = 400, description = "Store failed", body = ApiMessageResponse),
        (status = 401, description = "Missing or invalid bearer token", body = ApiMessageResponse),
        (status = 404, description = "Session not found", body = ApiMessageResponse)
    )
)]
pub async fn store_agent_experience(
    req: HttpRequest,
    db_mgr: web::Data<Mutex<DatabaseManager>>,
    sessions: web::Data<Mutex<SessionManager>>,
    body: web::Json<ExperiencePayload>,
) -> Result<HttpResponse> {
    let mut mgr = db_mgr.lock().unwrap();
    if let Err(response) = require_api_identity(&req, &mgr) {
        return Ok(response);
    }

    let mut session_mgr = sessions.lock().unwrap();
    match store_experience(&mut mgr, &mut session_mgr, body.into_inner()) {
        Ok(result) => Ok(HttpResponse::Ok().json(result)),
        Err(err) => Ok(agent_error_response(err)),
    }
}

pub(crate) fn agent_error_response(err: crate::agent::AgentError) -> HttpResponse {
    use crate::agent::AgentError;
    let (status, message) = match &err {
        AgentError::SessionNotFound(_) => (actix_web::http::StatusCode::NOT_FOUND, err.to_string()),
        AgentError::DatabaseNotFound(_) => {
            (actix_web::http::StatusCode::BAD_REQUEST, err.to_string())
        }
        AgentError::Execution(_) | AgentError::InvalidPayload(_) => {
            (actix_web::http::StatusCode::BAD_REQUEST, err.to_string())
        }
    };
    HttpResponse::build(status).json(ApiMessageResponse {
        success: false,
        message,
    })
}
