use actix_web::{web, HttpRequest, HttpResponse, Result};
use std::sync::Mutex;

use crate::api::dto::{
    ApiMessageResponse, CreateGeneratedEndpointRequest, GeneratedEndpointInfo,
    GeneratedEndpointListenerSettings, GeneratedEndpointParameterInfo,
    UpdateGeneratedEndpointRequest,
};
use crate::api::security::{forbidden, require_api_identity, require_server_admin_identity};
use crate::auth::model::DatabaseRole;
use crate::auth::service::{is_server_admin, login_has_database_role};
use crate::database::manager::DatabaseManager;
use crate::user_endpoints::{
    normalize_generated_endpoint_definition, GENERATED_ENDPOINTS_PUBLIC_PREFIX,
};

#[utoipa::path(
    get,
    path = "/api/admin/generated-endpoint-settings",
    tag = "Generated Endpoints",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Generated endpoint listener settings", body = GeneratedEndpointListenerSettings),
        (status = 401, description = "Missing or invalid bearer token", body = ApiMessageResponse),
        (status = 403, description = "Server admin access is required", body = ApiMessageResponse)
    )
)]
pub async fn get_generated_endpoint_settings(
    req: HttpRequest,
    db_mgr: web::Data<Mutex<DatabaseManager>>,
) -> Result<HttpResponse> {
    let mgr = db_mgr.lock().unwrap();
    if let Err(response) = require_server_admin_identity(&req, &mgr) {
        return Ok(response);
    }

    Ok(HttpResponse::Ok().json(GeneratedEndpointListenerSettings {
        enabled: mgr.config.server.generated_user_endpoints.enabled,
        https_enabled: mgr.config.server.generated_user_endpoints.https_enabled,
        host: mgr.config.server.generated_user_endpoints.host.clone(),
        port: mgr.config.server.generated_user_endpoints.port,
        tls_cert_path: mgr
            .config
            .server
            .generated_user_endpoints
            .tls_cert_path
            .clone(),
        tls_key_path: mgr
            .config
            .server
            .generated_user_endpoints
            .tls_key_path
            .clone(),
    }))
}

#[utoipa::path(
    put,
    path = "/api/admin/generated-endpoint-settings",
    tag = "Generated Endpoints",
    security(("bearer_auth" = [])),
    request_body = GeneratedEndpointListenerSettings,
    responses(
        (status = 200, description = "Generated endpoint listener settings updated", body = ApiMessageResponse),
        (status = 400, description = "Invalid settings payload", body = ApiMessageResponse),
        (status = 401, description = "Missing or invalid bearer token", body = ApiMessageResponse),
        (status = 403, description = "Server admin access is required", body = ApiMessageResponse),
        (status = 500, description = "Failed to save config", body = ApiMessageResponse)
    )
)]
pub async fn update_generated_endpoint_settings(
    req: HttpRequest,
    db_mgr: web::Data<Mutex<DatabaseManager>>,
    payload: web::Json<GeneratedEndpointListenerSettings>,
) -> Result<HttpResponse> {
    let mut mgr = db_mgr.lock().unwrap();
    if let Err(response) = require_server_admin_identity(&req, &mgr) {
        return Ok(response);
    }

    let request = payload.into_inner();
    if request.host.trim().is_empty() {
        return Ok(
            HttpResponse::BadRequest().json(error_json("Generated endpoint host is required."))
        );
    }
    if request.port == 0 {
        return Ok(HttpResponse::BadRequest().json(error_json(
            "Generated endpoint port must be between 1 and 65535.",
        )));
    }
    if request.https_enabled
        && (request.tls_cert_path.trim().is_empty() || request.tls_key_path.trim().is_empty())
    {
        return Ok(HttpResponse::BadRequest().json(error_json(
            "TLS certificate and key paths are required when HTTPS is enabled.",
        )));
    }

    mgr.config.server.generated_user_endpoints.enabled = request.enabled;
    mgr.config.server.generated_user_endpoints.https_enabled = request.https_enabled;
    mgr.config.server.generated_user_endpoints.host = request.host.trim().to_string();
    mgr.config.server.generated_user_endpoints.port = request.port;
    mgr.config.server.generated_user_endpoints.tls_cert_path =
        request.tls_cert_path.trim().to_string();
    mgr.config.server.generated_user_endpoints.tls_key_path =
        request.tls_key_path.trim().to_string();

    if let Err(error) = mgr.save_config() {
        return Ok(HttpResponse::InternalServerError()
            .json(error_json(&format!("Failed to save config: {}", error))));
    }

    Ok(HttpResponse::Ok().json(ApiMessageResponse {
        success: true,
        message: "Generated endpoint listener settings saved. Restart the server to apply listener changes."
            .to_string(),
    }))
}

#[utoipa::path(
    get,
    path = "/api/user-endpoints",
    tag = "Generated Endpoints",
    security(("bearer_auth" = [])),
    responses(
        (status = 200, description = "Generated endpoints visible to the current login", body = [GeneratedEndpointInfo]),
        (status = 401, description = "Missing or invalid bearer token", body = ApiMessageResponse),
        (status = 403, description = "Endpoint authoring access is required", body = ApiMessageResponse)
    )
)]
pub async fn list_generated_endpoints(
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
        None => return Ok(forbidden("Endpoint authoring access is required")),
    };

    let login = match mgr.config.get_login(&identity.username) {
        Some(login) => login,
        None => return Ok(forbidden("Endpoint authoring access is required")),
    };
    let is_admin = is_server_admin(&mgr.config, &identity.username);
    if !is_admin && !login.endpoint_authoring_enabled {
        return Ok(forbidden("Endpoint authoring access is required"));
    }

    let endpoints = mgr
        .config
        .user_endpoints
        .iter()
        .filter(|endpoint| is_admin || endpoint.created_by == identity.username)
        .map(|endpoint| to_generated_endpoint_info(&mgr, &identity.username, endpoint))
        .collect::<Vec<_>>();

    Ok(HttpResponse::Ok().json(endpoints))
}

#[utoipa::path(
    post,
    path = "/api/user-endpoints",
    tag = "Generated Endpoints",
    security(("bearer_auth" = [])),
    request_body = CreateGeneratedEndpointRequest,
    responses(
        (status = 200, description = "Generated endpoint created", body = GeneratedEndpointInfo),
        (status = 400, description = "Invalid endpoint payload", body = ApiMessageResponse),
        (status = 401, description = "Missing or invalid bearer token", body = ApiMessageResponse),
        (status = 403, description = "Endpoint authoring access is required", body = ApiMessageResponse),
        (status = 500, description = "Failed to save config", body = ApiMessageResponse)
    )
)]
pub async fn create_generated_endpoint(
    req: HttpRequest,
    db_mgr: web::Data<Mutex<DatabaseManager>>,
    payload: web::Json<CreateGeneratedEndpointRequest>,
) -> Result<HttpResponse> {
    let mut mgr = db_mgr.lock().unwrap();
    let identity = match ensure_endpoint_authoring_identity(&req, &mgr) {
        Ok(identity) => identity,
        Err(response) => return Ok(response),
    };
    let identity = identity.unwrap();
    let request = payload.into_inner();

    if mgr.config.get_database(&request.database).is_none() {
        return Ok(HttpResponse::BadRequest().json(error_json(&format!(
            "Database '{}' does not exist.",
            request.database
        ))));
    }
    if !is_server_admin(&mgr.config, &identity.username)
        && !login_has_database_role(
            &mgr.config,
            &identity.username,
            &request.database,
            DatabaseRole::Read,
        )
    {
        return Ok(HttpResponse::Forbidden().json(error_json(
            "You need at least Read access on the selected database to create a generated endpoint.",
        )));
    }
    if mgr.config.get_user_endpoint(&request.slug).is_some() {
        return Ok(HttpResponse::BadRequest().json(error_json("Endpoint slug already exists.")));
    }

    let definition = match normalize_generated_endpoint_definition(
        None,
        request.name,
        request.slug,
        request.database,
        request.query_template,
        request
            .parameters
            .into_iter()
            .map(from_parameter_info)
            .collect(),
        request.default_format,
        request.allowed_formats,
        identity.username.clone(),
    ) {
        Ok(definition) => definition,
        Err(message) => return Ok(HttpResponse::BadRequest().json(error_json(&message))),
    };

    mgr.config.user_endpoints.push(definition.clone());
    if let Err(error) = mgr.save_config() {
        return Ok(HttpResponse::InternalServerError()
            .json(error_json(&format!("Failed to save config: {}", error))));
    }

    Ok(HttpResponse::Ok().json(to_generated_endpoint_info(
        &mgr,
        &identity.username,
        &definition,
    )))
}

#[utoipa::path(
    put,
    path = "/api/user-endpoints/{slug}",
    tag = "Generated Endpoints",
    security(("bearer_auth" = [])),
    params(
        ("slug" = String, Path, description = "Generated endpoint slug")
    ),
    request_body = UpdateGeneratedEndpointRequest,
    responses(
        (status = 200, description = "Generated endpoint updated", body = GeneratedEndpointInfo),
        (status = 400, description = "Invalid endpoint payload", body = ApiMessageResponse),
        (status = 401, description = "Missing or invalid bearer token", body = ApiMessageResponse),
        (status = 403, description = "Endpoint authoring access is required", body = ApiMessageResponse),
        (status = 404, description = "Generated endpoint not found", body = ApiMessageResponse),
        (status = 500, description = "Failed to save config", body = ApiMessageResponse)
    )
)]
pub async fn update_generated_endpoint(
    req: HttpRequest,
    db_mgr: web::Data<Mutex<DatabaseManager>>,
    path: web::Path<String>,
    payload: web::Json<UpdateGeneratedEndpointRequest>,
) -> Result<HttpResponse> {
    let mut mgr = db_mgr.lock().unwrap();
    let identity = match ensure_endpoint_authoring_identity(&req, &mgr) {
        Ok(identity) => identity,
        Err(response) => return Ok(response),
    };
    let identity = identity.unwrap();
    let current_slug = path.into_inner();
    let existing = match mgr.config.get_user_endpoint(&current_slug).cloned() {
        Some(endpoint) => endpoint,
        None => {
            return Ok(
                HttpResponse::NotFound().json(error_json("Generated endpoint was not found."))
            )
        }
    };
    if !can_manage_endpoint(&mgr, &identity.username, &existing.created_by) {
        return Ok(forbidden(
            "You do not have permission to manage this endpoint.",
        ));
    }

    let request = payload.into_inner();
    if mgr.config.get_database(&request.database).is_none() {
        return Ok(HttpResponse::BadRequest().json(error_json(&format!(
            "Database '{}' does not exist.",
            request.database
        ))));
    }
    if !is_server_admin(&mgr.config, &identity.username)
        && !login_has_database_role(
            &mgr.config,
            &identity.username,
            &request.database,
            DatabaseRole::Read,
        )
    {
        return Ok(HttpResponse::Forbidden().json(error_json(
            "You need at least Read access on the selected database to use this database for a generated endpoint.",
        )));
    }
    if current_slug != request.slug && mgr.config.get_user_endpoint(&request.slug).is_some() {
        return Ok(HttpResponse::BadRequest().json(error_json("Endpoint slug already exists.")));
    }

    let definition = match normalize_generated_endpoint_definition(
        Some(&existing),
        request.name,
        request.slug,
        request.database,
        request.query_template,
        request
            .parameters
            .into_iter()
            .map(from_parameter_info)
            .collect(),
        request.default_format,
        request.allowed_formats,
        identity.username.clone(),
    ) {
        Ok(definition) => definition,
        Err(message) => return Ok(HttpResponse::BadRequest().json(error_json(&message))),
    };

    if let Some(endpoint) = mgr.config.get_user_endpoint_mut(&current_slug) {
        *endpoint = definition.clone();
    }

    if let Err(error) = mgr.save_config() {
        return Ok(HttpResponse::InternalServerError()
            .json(error_json(&format!("Failed to save config: {}", error))));
    }

    Ok(HttpResponse::Ok().json(to_generated_endpoint_info(
        &mgr,
        &identity.username,
        &definition,
    )))
}

#[utoipa::path(
    delete,
    path = "/api/user-endpoints/{slug}",
    tag = "Generated Endpoints",
    security(("bearer_auth" = [])),
    params(
        ("slug" = String, Path, description = "Generated endpoint slug")
    ),
    responses(
        (status = 200, description = "Generated endpoint deleted", body = ApiMessageResponse),
        (status = 401, description = "Missing or invalid bearer token", body = ApiMessageResponse),
        (status = 403, description = "Endpoint authoring access is required", body = ApiMessageResponse),
        (status = 404, description = "Generated endpoint not found", body = ApiMessageResponse),
        (status = 500, description = "Failed to save config", body = ApiMessageResponse)
    )
)]
pub async fn delete_generated_endpoint(
    req: HttpRequest,
    db_mgr: web::Data<Mutex<DatabaseManager>>,
    path: web::Path<String>,
) -> Result<HttpResponse> {
    let mut mgr = db_mgr.lock().unwrap();
    let identity = match ensure_endpoint_authoring_identity(&req, &mgr) {
        Ok(identity) => identity,
        Err(response) => return Ok(response),
    };
    let identity = identity.unwrap();
    let slug = path.into_inner();
    let existing = match mgr.config.get_user_endpoint(&slug).cloned() {
        Some(endpoint) => endpoint,
        None => {
            return Ok(
                HttpResponse::NotFound().json(error_json("Generated endpoint was not found."))
            )
        }
    };
    if !can_manage_endpoint(&mgr, &identity.username, &existing.created_by) {
        return Ok(forbidden(
            "You do not have permission to manage this endpoint.",
        ));
    }

    mgr.config
        .user_endpoints
        .retain(|endpoint| endpoint.slug != slug);
    if let Err(error) = mgr.save_config() {
        return Ok(HttpResponse::InternalServerError()
            .json(error_json(&format!("Failed to save config: {}", error))));
    }

    Ok(HttpResponse::Ok().json(ApiMessageResponse {
        success: true,
        message: format!("Generated endpoint '{}' deleted.", existing.slug),
    }))
}

fn ensure_endpoint_authoring_identity(
    req: &HttpRequest,
    mgr: &DatabaseManager,
) -> Result<Option<crate::auth::model::ApiIdentity>, HttpResponse> {
    let identity = require_api_identity(req, mgr)?;
    let identity = match identity {
        Some(identity) => identity,
        None => return Err(forbidden("Endpoint authoring access is required")),
    };
    let login = match mgr.config.get_login(&identity.username) {
        Some(login) => login,
        None => return Err(forbidden("Endpoint authoring access is required")),
    };
    if !is_server_admin(&mgr.config, &identity.username) && !login.endpoint_authoring_enabled {
        return Err(forbidden("Endpoint authoring access is required"));
    }
    Ok(Some(identity))
}

fn can_manage_endpoint(mgr: &DatabaseManager, username: &str, created_by: &str) -> bool {
    is_server_admin(&mgr.config, username) || username == created_by
}

fn from_parameter_info(
    parameter: GeneratedEndpointParameterInfo,
) -> crate::user_endpoints::GeneratedEndpointParameter {
    crate::user_endpoints::GeneratedEndpointParameter {
        name: parameter.name,
        data_type: parameter.data_type,
        source: parameter.source,
    }
}

fn to_parameter_info(
    parameter: &crate::user_endpoints::GeneratedEndpointParameter,
) -> GeneratedEndpointParameterInfo {
    GeneratedEndpointParameterInfo {
        name: parameter.name.clone(),
        data_type: parameter.data_type,
        source: parameter.source,
    }
}

fn to_generated_endpoint_info(
    mgr: &DatabaseManager,
    username: &str,
    endpoint: &crate::user_endpoints::GeneratedEndpointDefinition,
) -> GeneratedEndpointInfo {
    GeneratedEndpointInfo {
        name: endpoint.name.clone(),
        slug: endpoint.slug.clone(),
        database: endpoint.database.clone(),
        query_template: endpoint.query_template.clone(),
        parameters: endpoint.parameters.iter().map(to_parameter_info).collect(),
        default_format: endpoint.default_format,
        allowed_formats: endpoint.allowed_formats.clone(),
        created_by: endpoint.created_by.clone(),
        created_at: endpoint.created_at.clone(),
        updated_at: endpoint.updated_at.clone(),
        preview_url: format!(
            "{}{}/{}",
            generated_endpoints_base_url(&mgr.config.server.generated_user_endpoints),
            GENERATED_ENDPOINTS_PUBLIC_PREFIX,
            endpoint.slug
        ),
        can_manage: can_manage_endpoint(mgr, username, &endpoint.created_by),
    }
}

fn generated_endpoints_base_url(
    config: &crate::database::config::GeneratedEndpointListenerConfig,
) -> String {
    let scheme = if config.https_enabled {
        "https"
    } else {
        "http"
    };
    format!("{}://{}:{}", scheme, config.host, config.port)
}

fn error_json(message: &str) -> ApiMessageResponse {
    ApiMessageResponse {
        success: false,
        message: message.to_string(),
    }
}
