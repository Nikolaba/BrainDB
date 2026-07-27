use actix_web::{web, HttpRequest, HttpResponse, Result};
use std::sync::Mutex;

use crate::api::dto::{ApiMessageResponse, QueryRequest, QueryResponse};
use crate::api::security::require_api_identity;
use crate::database::manager::DatabaseManager;
use crate::execution::executor::{execute_sql, execute_sql_as_api_user};

#[utoipa::path(
    post,
    path = "/api/query",
    tag = "Query",
    security(("bearer_auth" = [])),
    request_body = QueryRequest,
    responses(
        (status = 200, description = "Query executed", body = QueryResponse),
        (status = 400, description = "Query validation or execution error", body = QueryResponse),
        (status = 401, description = "Missing or invalid bearer token", body = ApiMessageResponse),
        (status = 403, description = "Permission denied", body = QueryResponse)
    )
)]
pub async fn execute_query(
    req: HttpRequest,
    db_mgr: web::Data<Mutex<DatabaseManager>>,
    query: web::Json<QueryRequest>,
) -> Result<HttpResponse> {
    let mut mgr = db_mgr.lock().unwrap();
    let identity = match require_api_identity(&req, &mgr) {
        Ok(identity) => identity,
        Err(response) => return Ok(response),
    };
    let previous_database = mgr.config.current_database.clone();
    let result = if let Some(identity) = identity {
        execute_sql_as_api_user(
            &mut mgr,
            &query.sql,
            &identity.username,
            query.database.as_deref(),
        )
    } else {
        if let Some(ref database) = query.database {
            mgr.config.current_database = database.clone();
        }
        let result = execute_sql(&mut mgr, &query.sql);
        mgr.config.current_database = previous_database;
        result
    };

    let response = QueryResponse {
        success: result.success,
        message: result.message,
        columns: result.columns,
        rows: result.rows,
    };

    if response.success {
        Ok(HttpResponse::Ok().json(response))
    } else if is_authorization_error(&response.message) {
        Ok(HttpResponse::Forbidden().json(response))
    } else {
        Ok(HttpResponse::BadRequest().json(response))
    }
}

fn is_authorization_error(message: &str) -> bool {
    message.contains("does not have") || message.contains("not allowed through remote access")
}
