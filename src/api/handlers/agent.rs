use actix_web::{web, HttpRequest, HttpResponse, Result};
use std::sync::Mutex;

use crate::agent::dto::CreateSessionResponse;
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
