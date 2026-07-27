use actix_web::{web, HttpRequest, HttpResponse, Result};
use std::sync::Mutex;

use crate::api::dto::{ApiMessageResponse, LoadStorageRequest, QueryResponse};
use crate::api::security::{require_api_identity, require_database_role};
use crate::auth::model::DatabaseRole;
use crate::database::manager::DatabaseManager;

#[utoipa::path(
    post,
    path = "/api/loadToStorage",
    tag = "Storage",
    security(("bearer_auth" = [])),
    request_body = Option<LoadStorageRequest>,
    responses(
        (status = 200, description = "Database saved to storage", body = QueryResponse),
        (status = 400, description = "Invalid database selection", body = QueryResponse),
        (status = 401, description = "Missing or invalid bearer token", body = ApiMessageResponse),
        (status = 403, description = "Write access is required", body = ApiMessageResponse),
        (status = 500, description = "Storage write failed", body = QueryResponse)
    )
)]
pub async fn load_to_storage(
    req: HttpRequest,
    db_mgr: web::Data<Mutex<DatabaseManager>>,
    payload: Option<web::Json<LoadStorageRequest>>,
) -> Result<HttpResponse> {
    let mut mgr = db_mgr.lock().unwrap();
    let identity = match require_api_identity(&req, &mgr) {
        Ok(identity) => identity,
        Err(response) => return Ok(response),
    };

    let db_to_save = payload
        .and_then(|r| r.into_inner().database)
        .unwrap_or_else(|| mgr.config.current_database.clone());

    if let Err(response) =
        require_database_role(identity.as_ref(), &mgr, &db_to_save, DatabaseRole::Write)
    {
        return Ok(response);
    }

    let prev_db = mgr.config.current_database.clone();

    if prev_db != db_to_save {
        if let Err(e) = mgr.use_database(db_to_save.clone()) {
            return             Ok(HttpResponse::BadRequest().json(QueryResponse {
                success: false,
                message: e,
                columns: None,
                rows: None,
                query_kind: None,
                routed_node: None,
            }));
        }
    }

    match mgr.save_current_database() {
        Ok(_) => {
            let _ = mgr.save_config();
            if prev_db != db_to_save {
                let _ = mgr.use_database(prev_db);
            }
            Ok(HttpResponse::Ok().json(QueryResponse {
                success: true,
                message: format!("Database '{}' saved to storage.", db_to_save),
                columns: None,
                rows: None,
                query_kind: None,
                routed_node: None,
            }))
        }
        Err(e) => {
            if prev_db != db_to_save {
                let _ = mgr.use_database(prev_db);
            }
            Ok(HttpResponse::InternalServerError().json(QueryResponse {
                success: false,
                message: format!("Error saving database: {}", e),
                columns: None,
                rows: None,
                query_kind: None,
                routed_node: None,
            }))
        }
    }
}
