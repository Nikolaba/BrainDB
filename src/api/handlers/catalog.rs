use actix_web::{web, HttpRequest, HttpResponse, Result};
use std::sync::Mutex;

use crate::api::dto::{
    ApiErrorDetailResponse, ApiMessageResponse, DatabaseInfo, FunctionInfo, GraphInfo,
    ProcedureInfo, TableInfo, VectorInfo,
};
use crate::api::security::{
    require_api_identity, require_database_role, require_server_admin_identity,
};
use crate::auth::model::DatabaseRole;
use crate::database::manager::DatabaseManager;

#[utoipa::path(
    get,
    path = "/api/databases",
    tag = "Catalog",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "List visible databases", body = [DatabaseInfo]),
        (status = 401, description = "Missing or invalid bearer token", body = ApiMessageResponse)
    )
)]
pub async fn list_databases(
    req: HttpRequest,
    db_mgr: web::Data<Mutex<DatabaseManager>>,
) -> Result<HttpResponse> {
    let mgr = db_mgr.lock().unwrap();
    let identity = match require_api_identity(&req, &mgr) {
        Ok(identity) => identity,
        Err(response) => return Ok(response),
    };
    let databases: Vec<DatabaseInfo> = mgr
        .config
        .databases
        .iter()
        .filter(|db| {
            identity
                .as_ref()
                .map(|identity| login_has_any_access(&mgr, &identity.username, &db.name))
                .unwrap_or(true)
        })
        .map(|db| DatabaseInfo {
            name: db.name.clone(),
            file_path: db.data_file.clone(),
            size_bytes: db.size_bytes,
        })
        .collect();

    Ok(HttpResponse::Ok().json(databases))
}

#[utoipa::path(
    get,
    path = "/api/databases/{name}/tables",
    tag = "Catalog",
    security(("bearer_auth" = [])),
    params(
        ("name" = String, Path, description = "Database name")
    ),
    responses(
        (status = 200, description = "List tables in a database", body = [TableInfo]),
        (status = 401, description = "Missing or invalid bearer token", body = ApiMessageResponse),
        (status = 403, description = "Read access is required", body = ApiMessageResponse),
        (status = 404, description = "Database not found", body = ApiErrorDetailResponse)
    )
)]
pub async fn list_tables(
    req: HttpRequest,
    db_mgr: web::Data<Mutex<DatabaseManager>>,
    path: web::Path<String>,
) -> Result<HttpResponse> {
    let mgr = db_mgr.lock().unwrap();
    let db_name = path.into_inner();
    let identity = match require_api_identity(&req, &mgr) {
        Ok(identity) => identity,
        Err(response) => return Ok(response),
    };
    if let Err(response) =
        require_database_role(identity.as_ref(), &mgr, &db_name, DatabaseRole::Read)
    {
        return Ok(response);
    }

    if let Some(db) = mgr.databases.get(&db_name) {
        let tables: Vec<TableInfo> = db
            .tables
            .iter()
            .map(|(name, table)| TableInfo {
                name: name.clone(),
                columns: table.schema.columns.len(),
                rows: table.rows.len(),
            })
            .collect();
        Ok(HttpResponse::Ok().json(tables))
    } else {
        Ok(HttpResponse::NotFound().json(ApiErrorDetailResponse {
            error: format!("Database '{}' not found", db_name),
        }))
    }
}

#[utoipa::path(
    get,
    path = "/api/databases/{name}/graphs",
    tag = "Catalog",
    security(("bearer_auth" = [])),
    params(
        ("name" = String, Path, description = "Database name")
    ),
    responses(
        (status = 200, description = "List graph edge collections in a database", body = [GraphInfo]),
        (status = 401, description = "Missing or invalid bearer token", body = ApiMessageResponse),
        (status = 403, description = "Read access is required", body = ApiMessageResponse),
        (status = 404, description = "Database not found", body = ApiErrorDetailResponse)
    )
)]
pub async fn list_graphs(
    req: HttpRequest,
    db_mgr: web::Data<Mutex<DatabaseManager>>,
    path: web::Path<String>,
) -> Result<HttpResponse> {
    let mgr = db_mgr.lock().unwrap();
    let db_name = path.into_inner();
    let identity = match require_api_identity(&req, &mgr) {
        Ok(identity) => identity,
        Err(response) => return Ok(response),
    };
    if let Err(response) =
        require_database_role(identity.as_ref(), &mgr, &db_name, DatabaseRole::Read)
    {
        return Ok(response);
    }

    if let Some(db) = mgr.databases.get(&db_name) {
        let graphs: Vec<GraphInfo> = db
            .graphs
            .iter()
            .map(|(name, graph)| GraphInfo {
                name: name.clone(),
                nodes: graph.node_count(),
                edges: graph.edges.len(),
            })
            .collect();
        Ok(HttpResponse::Ok().json(graphs))
    } else {
        Ok(HttpResponse::NotFound().json(ApiErrorDetailResponse {
            error: format!("Database '{}' not found", db_name),
        }))
    }
}

#[utoipa::path(
    get,
    path = "/api/databases/{name}/vectors",
    tag = "Catalog",
    security(("bearer_auth" = [])),
    params(
        ("name" = String, Path, description = "Database name")
    ),
    responses(
        (status = 200, description = "List vector collections in a database", body = [VectorInfo]),
        (status = 401, description = "Missing or invalid bearer token", body = ApiMessageResponse),
        (status = 403, description = "Read access is required", body = ApiMessageResponse),
        (status = 404, description = "Database not found", body = ApiErrorDetailResponse)
    )
)]
pub async fn list_vectors(
    req: HttpRequest,
    db_mgr: web::Data<Mutex<DatabaseManager>>,
    path: web::Path<String>,
) -> Result<HttpResponse> {
    let mgr = db_mgr.lock().unwrap();
    let db_name = path.into_inner();
    let identity = match require_api_identity(&req, &mgr) {
        Ok(identity) => identity,
        Err(response) => return Ok(response),
    };
    if let Err(response) =
        require_database_role(identity.as_ref(), &mgr, &db_name, DatabaseRole::Read)
    {
        return Ok(response);
    }

    if let Some(db) = mgr.databases.get(&db_name) {
        let vectors: Vec<VectorInfo> = db
            .vectors
            .iter()
            .map(|(name, vec_col)| VectorInfo {
                name: name.clone(),
                dimension: vec_col.dimension,
                count: vec_col.entries.len(),
            })
            .collect();
        Ok(HttpResponse::Ok().json(vectors))
    } else {
        Ok(HttpResponse::NotFound().json(ApiErrorDetailResponse {
            error: format!("Database '{}' not found", db_name),
        }))
    }
}

#[utoipa::path(
    get,
    path = "/api/databases/{name}/procedures",
    tag = "Catalog",
    security(("bearer_auth" = [])),
    params(
        ("name" = String, Path, description = "Database name")
    ),
    responses(
        (status = 200, description = "List procedures in a database", body = [ProcedureInfo]),
        (status = 401, description = "Missing or invalid bearer token", body = ApiMessageResponse),
        (status = 403, description = "Read access is required", body = ApiMessageResponse),
        (status = 404, description = "Database not found", body = ApiErrorDetailResponse)
    )
)]
pub async fn list_procedures(
    req: HttpRequest,
    db_mgr: web::Data<Mutex<DatabaseManager>>,
    path: web::Path<String>,
) -> Result<HttpResponse> {
    let mgr = db_mgr.lock().unwrap();
    let db_name = path.into_inner();
    let identity = match require_api_identity(&req, &mgr) {
        Ok(identity) => identity,
        Err(response) => return Ok(response),
    };
    if let Err(response) =
        require_database_role(identity.as_ref(), &mgr, &db_name, DatabaseRole::Read)
    {
        return Ok(response);
    }

    if let Some(db) = mgr.databases.get(&db_name) {
        let procs: Vec<ProcedureInfo> = db
            .procedures
            .iter()
            .map(|(name, proc)| ProcedureInfo {
                name: name.clone(),
                parameters: proc.parameters.len(),
            })
            .collect();
        Ok(HttpResponse::Ok().json(procs))
    } else {
        Ok(HttpResponse::NotFound().json(ApiErrorDetailResponse {
            error: format!("Database '{}' not found", db_name),
        }))
    }
}

#[utoipa::path(
    get,
    path = "/api/databases/{name}/functions",
    tag = "Catalog",
    security(("bearer_auth" = [])),
    params(
        ("name" = String, Path, description = "Database name")
    ),
    responses(
        (status = 200, description = "List functions in a database", body = [FunctionInfo]),
        (status = 401, description = "Missing or invalid bearer token", body = ApiMessageResponse),
        (status = 403, description = "Read access is required", body = ApiMessageResponse),
        (status = 404, description = "Database not found", body = ApiErrorDetailResponse)
    )
)]
pub async fn list_functions(
    req: HttpRequest,
    db_mgr: web::Data<Mutex<DatabaseManager>>,
    path: web::Path<String>,
) -> Result<HttpResponse> {
    let mgr = db_mgr.lock().unwrap();
    let db_name = path.into_inner();
    let identity = match require_api_identity(&req, &mgr) {
        Ok(identity) => identity,
        Err(response) => return Ok(response),
    };
    if let Err(response) =
        require_database_role(identity.as_ref(), &mgr, &db_name, DatabaseRole::Read)
    {
        return Ok(response);
    }

    if let Some(db) = mgr.databases.get(&db_name) {
        let funcs: Vec<FunctionInfo> = db
            .functions
            .iter()
            .map(|(name, func)| FunctionInfo {
                name: name.clone(),
                parameters: func.parameters.len(),
                return_type: format!("{:?}", func.return_type),
            })
            .collect();
        Ok(HttpResponse::Ok().json(funcs))
    } else {
        Ok(HttpResponse::NotFound().json(ApiErrorDetailResponse {
            error: format!("Database '{}' not found", db_name),
        }))
    }
}

#[utoipa::path(
    delete,
    path = "/api/databases/{name}",
    tag = "Catalog",
    security(("bearer_auth" = [])),
    params(
        ("name" = String, Path, description = "Database name to drop")
    ),
    responses(
        (status = 200, description = "Database dropped", body = ApiMessageResponse),
        (status = 400, description = "Drop failed", body = ApiMessageResponse),
        (status = 401, description = "Missing or invalid bearer token", body = ApiMessageResponse),
        (status = 403, description = "Server admin access is required", body = ApiMessageResponse)
    )
)]
pub async fn drop_database(
    req: HttpRequest,
    db_mgr: web::Data<Mutex<DatabaseManager>>,
    path: web::Path<String>,
) -> Result<HttpResponse> {
    let mut mgr = db_mgr.lock().unwrap();
    if let Err(response) = require_server_admin_identity(&req, &mgr) {
        return Ok(response);
    }

    let db_name = path.into_inner();
    match mgr.drop_database(&db_name) {
        Ok(_) => {
            if let Err(error) = mgr.save_config() {
                return Ok(
                    HttpResponse::InternalServerError().json(ApiMessageResponse {
                        success: false,
                        message: format!("Failed to save config: {}", error),
                    }),
                );
            }
            Ok(HttpResponse::Ok().json(ApiMessageResponse {
                success: true,
                message: format!("Database '{}' dropped.", db_name),
            }))
        }
        Err(message) => Ok(HttpResponse::BadRequest().json(ApiMessageResponse {
            success: false,
            message,
        })),
    }
}

fn login_has_any_access(mgr: &DatabaseManager, username: &str, database: &str) -> bool {
    [DatabaseRole::Read, DatabaseRole::Write, DatabaseRole::Owner]
        .into_iter()
        .any(|role| {
            crate::auth::service::login_has_database_role(&mgr.config, username, database, role)
        })
}
