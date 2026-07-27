use std::collections::HashMap;

use actix_web::http::header;
use actix_web::{web, HttpRequest, HttpResponse, Result};
use chrono::Utc;
use prost::Message;
use regex::Regex;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::api::security::require_api_identity;
use crate::auth::model::ApiIdentity;
use crate::core::value::DataType;
use crate::database::manager::DatabaseManager;
use crate::execution::executor::execute_sql_as_api_user;
use crate::parser::{self, Command};

pub const GENERATED_ENDPOINTS_PUBLIC_PREFIX: &str = "/endpoints";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum GeneratedEndpointParameterType {
    Int,
    Float,
    Varchar,
    Boolean,
    Date,
    Datetime,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum GeneratedEndpointParameterSource {
    Query,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum GeneratedEndpointResponseFormat {
    Json,
    Xml,
    Protobuf,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct GeneratedEndpointParameter {
    pub name: String,
    pub data_type: GeneratedEndpointParameterType,
    #[serde(default = "default_parameter_source")]
    pub source: GeneratedEndpointParameterSource,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct GeneratedEndpointDefinition {
    pub name: String,
    pub slug: String,
    pub database: String,
    pub query_template: String,
    #[serde(default)]
    pub parameters: Vec<GeneratedEndpointParameter>,
    pub default_format: GeneratedEndpointResponseFormat,
    #[serde(default)]
    pub allowed_formats: Vec<GeneratedEndpointResponseFormat>,
    pub created_by: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Serialize, ToSchema, Clone)]
pub struct PublicGeneratedEndpointResponse {
    pub success: bool,
    pub endpoint: String,
    pub format: GeneratedEndpointResponseFormat,
    pub message: String,
    pub columns: Vec<String>,
    pub rows: Vec<PublicGeneratedEndpointRow>,
    pub row_count: usize,
}

#[derive(Debug, Serialize, ToSchema, Clone)]
pub struct PublicGeneratedEndpointRow {
    pub cells: Vec<String>,
}

#[derive(Clone, PartialEq, Message)]
struct ProtobufGeneratedEndpointRow {
    #[prost(string, repeated, tag = "1")]
    pub cells: Vec<String>,
}

#[derive(Clone, PartialEq, Message)]
struct ProtobufGeneratedEndpointResponse {
    #[prost(bool, tag = "1")]
    pub success: bool,
    #[prost(string, tag = "2")]
    pub endpoint: String,
    #[prost(string, tag = "3")]
    pub format: String,
    #[prost(string, tag = "4")]
    pub message: String,
    #[prost(string, repeated, tag = "5")]
    pub columns: Vec<String>,
    #[prost(message, repeated, tag = "6")]
    pub rows: Vec<ProtobufGeneratedEndpointRow>,
    #[prost(uint32, tag = "7")]
    pub row_count: u32,
}

impl From<PublicGeneratedEndpointResponse> for ProtobufGeneratedEndpointResponse {
    fn from(value: PublicGeneratedEndpointResponse) -> Self {
        Self {
            success: value.success,
            endpoint: value.endpoint,
            format: match value.format {
                GeneratedEndpointResponseFormat::Json => "json".to_string(),
                GeneratedEndpointResponseFormat::Xml => "xml".to_string(),
                GeneratedEndpointResponseFormat::Protobuf => "protobuf".to_string(),
            },
            message: value.message,
            columns: value.columns,
            rows: value
                .rows
                .into_iter()
                .map(|row| ProtobufGeneratedEndpointRow { cells: row.cells })
                .collect(),
            row_count: value.row_count as u32,
        }
    }
}

pub fn default_parameter_source() -> GeneratedEndpointParameterSource {
    GeneratedEndpointParameterSource::Query
}

pub fn default_generated_endpoint_format() -> GeneratedEndpointResponseFormat {
    GeneratedEndpointResponseFormat::Json
}

pub fn normalize_generated_endpoint_definition(
    existing: Option<&GeneratedEndpointDefinition>,
    name: String,
    slug: String,
    database: String,
    query_template: String,
    parameters: Vec<GeneratedEndpointParameter>,
    default_format: GeneratedEndpointResponseFormat,
    mut allowed_formats: Vec<GeneratedEndpointResponseFormat>,
    created_by: String,
) -> Result<GeneratedEndpointDefinition, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("Endpoint name is required.".to_string());
    }

    let slug = slug.trim().to_lowercase();
    let slug_regex = Regex::new(r"^[a-z0-9][a-z0-9_-]*$").unwrap();
    if !slug_regex.is_match(&slug) {
        return Err(
            "Endpoint slug may only contain lowercase letters, numbers, '-' and '_'.".to_string(),
        );
    }

    let database = database.trim().to_string();
    if database.is_empty() {
        return Err("Database is required.".to_string());
    }

    let normalized_query = normalize_query_template(&query_template)?;
    let normalized_parameters = normalize_parameters(&normalized_query, parameters)?;

    if allowed_formats.is_empty() {
        allowed_formats.push(default_format);
    }
    if !allowed_formats.contains(&default_format) {
        allowed_formats.push(default_format);
    }
    allowed_formats.sort_by_key(|format| match format {
        GeneratedEndpointResponseFormat::Json => 0,
        GeneratedEndpointResponseFormat::Xml => 1,
        GeneratedEndpointResponseFormat::Protobuf => 2,
    });
    allowed_formats.dedup();

    validate_query_template(&normalized_query, &normalized_parameters)?;

    let created_at = existing
        .map(|endpoint| endpoint.created_at.clone())
        .unwrap_or_else(|| Utc::now().to_rfc3339());
    let created_by = existing
        .map(|endpoint| endpoint.created_by.clone())
        .unwrap_or(created_by);

    Ok(GeneratedEndpointDefinition {
        name,
        slug,
        database,
        query_template: normalized_query,
        parameters: normalized_parameters,
        default_format,
        allowed_formats,
        created_by,
        created_at,
        updated_at: Utc::now().to_rfc3339(),
    })
}

pub fn normalize_query_template(query_template: &str) -> Result<String, String> {
    let declare_regex =
        Regex::new(r"(?i)^\s*declare\s+@([a-zA-Z_][a-zA-Z0-9_]*)\s+([a-zA-Z0-9_()]+)\s*;?\s*$")
            .unwrap();
    let mut body_lines = Vec::new();
    for line in query_template.lines() {
        if declare_regex.is_match(line) {
            continue;
        }
        body_lines.push(line);
    }

    let normalized = body_lines
        .join("\n")
        .trim()
        .trim_end_matches(';')
        .trim()
        .to_string();
    if normalized.is_empty() {
        return Err("Endpoint query template is required.".to_string());
    }

    Ok(normalized)
}

pub fn extract_declared_parameters(
    query_template: &str,
) -> Result<Vec<GeneratedEndpointParameter>, String> {
    let declare_regex =
        Regex::new(r"(?i)^\s*declare\s+@([a-zA-Z_][a-zA-Z0-9_]*)\s+([a-zA-Z0-9_()]+)\s*;?\s*$")
            .unwrap();
    let mut parameters = Vec::new();
    for line in query_template.lines() {
        if let Some(captures) = declare_regex.captures(line) {
            let name = captures.get(1).unwrap().as_str().to_string();
            let type_name = captures.get(2).unwrap().as_str();
            parameters.push(GeneratedEndpointParameter {
                name,
                data_type: parameter_type_from_str(type_name)?,
                source: GeneratedEndpointParameterSource::Query,
            });
        }
    }
    Ok(parameters)
}

pub fn extract_placeholders(query_template: &str) -> Vec<String> {
    let placeholder_regex = Regex::new(r"@([a-zA-Z_][a-zA-Z0-9_]*)").unwrap();
    let mut placeholders = Vec::new();
    for captures in placeholder_regex.captures_iter(query_template) {
        let name = captures.get(1).unwrap().as_str().to_string();
        if !placeholders.contains(&name) {
            placeholders.push(name);
        }
    }
    placeholders
}

pub fn parameter_type_from_str(type_name: &str) -> Result<GeneratedEndpointParameterType, String> {
    let lower = type_name.trim().to_lowercase();
    if lower.starts_with("varchar") || lower.starts_with("nvarchar") {
        return Ok(GeneratedEndpointParameterType::Varchar);
    }

    match lower.as_str() {
        "int" => Ok(GeneratedEndpointParameterType::Int),
        "float" | "double" | "real" => Ok(GeneratedEndpointParameterType::Float),
        "bool" | "boolean" => Ok(GeneratedEndpointParameterType::Boolean),
        "date" => Ok(GeneratedEndpointParameterType::Date),
        "datetime" => Ok(GeneratedEndpointParameterType::Datetime),
        _ => Err(format!(
            "Unsupported endpoint parameter type '{}'.",
            type_name
        )),
    }
}

fn normalize_parameters(
    query_template: &str,
    mut parameters: Vec<GeneratedEndpointParameter>,
) -> Result<Vec<GeneratedEndpointParameter>, String> {
    let declared = extract_declared_parameters(query_template)?;
    if parameters.is_empty() && !declared.is_empty() {
        parameters = declared;
    } else if !declared.is_empty() {
        for declared_param in declared {
            match parameters
                .iter_mut()
                .find(|param| param.name == declared_param.name)
            {
                Some(existing) => existing.data_type = declared_param.data_type,
                None => parameters.push(declared_param),
            }
        }
    }

    let placeholders = extract_placeholders(query_template);
    let mut seen = Vec::new();
    for parameter in &parameters {
        let name = parameter.name.trim();
        if name.is_empty() {
            return Err("Endpoint parameter name is required.".to_string());
        }
        if !placeholders.iter().any(|placeholder| placeholder == name) {
            return Err(format!(
                "Parameter '@{}' is not used in the query template.",
                name
            ));
        }
        if seen.iter().any(|existing| existing == name) {
            return Err(format!("Parameter '@{}' is defined more than once.", name));
        }
        seen.push(name.to_string());
    }

    for placeholder in &placeholders {
        if !parameters
            .iter()
            .any(|parameter| parameter.name == *placeholder)
        {
            return Err(format!(
                "Parameter '@{}' is used in the query template but has no defined type.",
                placeholder
            ));
        }
    }

    Ok(parameters
        .into_iter()
        .map(|mut parameter| {
            parameter.name = parameter.name.trim().to_string();
            parameter
        })
        .collect())
}

fn validate_query_template(
    query_template: &str,
    parameters: &[GeneratedEndpointParameter],
) -> Result<(), String> {
    let final_sql =
        apply_endpoint_parameters(query_template, parameters, &sample_parameter_values())?;
    let command = parser::parse_command(&final_sql);
    if !is_allowed_read_only_command(&command) {
        return Err("Generated endpoints currently support read-only SELECT and system catalog queries only.".to_string());
    }
    Ok(())
}

fn sample_parameter_values() -> HashMap<String, String> {
    HashMap::from([
        ("int".to_string(), "1".to_string()),
        ("float".to_string(), "1.5".to_string()),
        ("varchar".to_string(), "sample".to_string()),
        ("boolean".to_string(), "true".to_string()),
        ("date".to_string(), "2026-01-01".to_string()),
        ("datetime".to_string(), "2026-01-01T00:00:00".to_string()),
    ])
}

fn sample_value_for_type(data_type: GeneratedEndpointParameterType) -> String {
    let key = match data_type {
        GeneratedEndpointParameterType::Int => "int",
        GeneratedEndpointParameterType::Float => "float",
        GeneratedEndpointParameterType::Varchar => "varchar",
        GeneratedEndpointParameterType::Boolean => "boolean",
        GeneratedEndpointParameterType::Date => "date",
        GeneratedEndpointParameterType::Datetime => "datetime",
    };
    sample_parameter_values()
        .get(key)
        .cloned()
        .unwrap_or_else(|| "sample".to_string())
}

pub fn apply_endpoint_parameters(
    query_template: &str,
    parameters: &[GeneratedEndpointParameter],
    raw_values: &HashMap<String, String>,
) -> Result<String, String> {
    let mut final_sql = query_template.to_string();
    let mut sorted_parameters = parameters.to_vec();
    sorted_parameters.sort_by(|left, right| right.name.len().cmp(&left.name.len()));

    for parameter in sorted_parameters {
        let raw_value = raw_values
            .get(&parameter.name)
            .cloned()
            .unwrap_or_else(|| sample_value_for_type(parameter.data_type));
        let normalized = normalize_parameter_value(&raw_value, parameter.data_type)?;
        final_sql = final_sql.replace(&format!("@{}", parameter.name), &normalized);
    }

    Ok(final_sql)
}

fn normalize_parameter_value(
    raw_value: &str,
    data_type: GeneratedEndpointParameterType,
) -> Result<String, String> {
    let trimmed = raw_value.trim();
    match data_type {
        GeneratedEndpointParameterType::Int => trimmed
            .parse::<i32>()
            .map(|value| value.to_string())
            .map_err(|_| format!("Expected int value, got '{}'.", raw_value)),
        GeneratedEndpointParameterType::Float => trimmed
            .parse::<f64>()
            .map(|value| value.to_string())
            .map_err(|_| format!("Expected float value, got '{}'.", raw_value)),
        GeneratedEndpointParameterType::Boolean => trimmed
            .parse::<bool>()
            .map(|value| value.to_string())
            .map_err(|_| format!("Expected boolean value, got '{}'.", raw_value)),
        GeneratedEndpointParameterType::Varchar
        | GeneratedEndpointParameterType::Date
        | GeneratedEndpointParameterType::Datetime => {
            if trimmed.is_empty() {
                return Err("String-like endpoint parameters cannot be empty.".to_string());
            }
            Ok(trimmed.to_string())
        }
    }
}

pub fn is_allowed_read_only_command(command: &Command) -> bool {
    matches!(
        command,
        Command::SelectTable { .. }
            | Command::SelectJoin { .. }
            | Command::SelectGraph { .. }
            | Command::SelectGraphEdges { .. }
            | Command::SelectVector { .. }
            | Command::SelectWithGraphVector { .. }
            | Command::FindVector { .. }
            | Command::Explain { .. }
            | Command::SysTables
            | Command::SysColumns
            | Command::SysGraphs
            | Command::SysVectors
            | Command::SysDatabases
            | Command::SysFiles
    )
}

#[utoipa::path(
    get,
    path = "/endpoints/{slug}",
    tag = "Generated Endpoints",
    security(("bearer_auth" = [])),
    params(
        ("slug" = String, Path, description = "Generated endpoint slug"),
        ("format" = Option<String>, Query, description = "Optional response format: json, xml, protobuf")
    ),
    responses(
        (status = 200, description = "Generated endpoint executed", body = PublicGeneratedEndpointResponse),
        (status = 400, description = "Validation or execution error", body = PublicGeneratedEndpointResponse),
        (status = 401, description = "Missing or invalid bearer token", body = PublicGeneratedEndpointResponse),
        (status = 403, description = "Permission denied", body = PublicGeneratedEndpointResponse),
        (status = 404, description = "Endpoint not found", body = PublicGeneratedEndpointResponse)
    )
)]
pub async fn execute_generated_endpoint(
    req: HttpRequest,
    db_mgr: web::Data<std::sync::Mutex<DatabaseManager>>,
    path: web::Path<String>,
    query: web::Query<HashMap<String, String>>,
) -> Result<HttpResponse> {
    let mut query_map = query.into_inner();
    let slug = path.into_inner();

    let requested_format = match query_map.remove("format") {
        Some(value) => parse_format(&value),
        None => format_from_accept_header(&req),
    };

    let mut mgr = db_mgr.lock().unwrap();
    let identity = match require_api_identity(&req, &mgr) {
        Ok(identity) => identity,
        Err(response) => {
            let payload = simple_public_response(
                slug,
                requested_format.unwrap_or(GeneratedEndpointResponseFormat::Json),
                false,
                "Missing or invalid authentication for generated endpoint.".to_string(),
            );
            return Ok(format_public_response(response.status(), payload));
        }
    };

    let endpoint = match mgr.config.get_user_endpoint(&slug).cloned() {
        Some(endpoint) => endpoint,
        None => {
            let payload = simple_public_response(
                slug,
                requested_format.unwrap_or(GeneratedEndpointResponseFormat::Json),
                false,
                "Generated endpoint was not found.".to_string(),
            );
            return Ok(format_public_response(
                actix_web::http::StatusCode::NOT_FOUND,
                payload,
            ));
        }
    };

    let format = match determine_response_format(
        requested_format,
        &endpoint.allowed_formats,
        endpoint.default_format,
    ) {
        Ok(format) => format,
        Err(message) => {
            let payload = simple_public_response(
                endpoint.slug.clone(),
                endpoint.default_format,
                false,
                message,
            );
            return Ok(format_public_response(
                actix_web::http::StatusCode::BAD_REQUEST,
                payload,
            ));
        }
    };

    let final_sql =
        match apply_endpoint_parameters(&endpoint.query_template, &endpoint.parameters, &query_map)
        {
            Ok(final_sql) => final_sql,
            Err(message) => {
                let payload = simple_public_response(endpoint.slug.clone(), format, false, message);
                return Ok(format_public_response(
                    actix_web::http::StatusCode::BAD_REQUEST,
                    payload,
                ));
            }
        };

    let command = parser::parse_command(&final_sql);
    if !is_allowed_read_only_command(&command) {
        let payload = simple_public_response(
            endpoint.slug.clone(),
            format,
            false,
            "Generated endpoints currently support read-only SELECT and system catalog queries only.".to_string(),
        );
        return Ok(format_public_response(
            actix_web::http::StatusCode::BAD_REQUEST,
            payload,
        ));
    }

    let username = match identity {
        Some(ApiIdentity { username }) => username,
        None => {
            let payload = simple_public_response(
                endpoint.slug.clone(),
                format,
                false,
                "A login is required for generated endpoints.".to_string(),
            );
            return Ok(format_public_response(
                actix_web::http::StatusCode::UNAUTHORIZED,
                payload,
            ));
        }
    };

    let result = execute_sql_as_api_user(&mut mgr, &final_sql, &username, Some(&endpoint.database));
    let rows = result.rows.unwrap_or_default();
    let row_count = rows.len();
    let payload = PublicGeneratedEndpointResponse {
        success: result.success,
        endpoint: endpoint.slug.clone(),
        format,
        message: result.message.clone(),
        columns: result.columns.unwrap_or_default(),
        rows: rows
            .into_iter()
            .map(|cells| PublicGeneratedEndpointRow { cells })
            .collect(),
        row_count,
    };

    let status = if payload.success {
        actix_web::http::StatusCode::OK
    } else if result.message.contains("does not have") {
        actix_web::http::StatusCode::FORBIDDEN
    } else {
        actix_web::http::StatusCode::BAD_REQUEST
    };

    Ok(format_public_response(status, payload))
}

pub fn configure_public(cfg: &mut web::ServiceConfig) {
    cfg.route(
        &format!("{}/{{slug}}", GENERATED_ENDPOINTS_PUBLIC_PREFIX),
        web::get().to(execute_generated_endpoint),
    );
}

fn determine_response_format(
    requested_format: Option<GeneratedEndpointResponseFormat>,
    allowed_formats: &[GeneratedEndpointResponseFormat],
    default_format: GeneratedEndpointResponseFormat,
) -> Result<GeneratedEndpointResponseFormat, String> {
    let format = requested_format.unwrap_or(default_format);
    if !allowed_formats.contains(&format) {
        return Err(format!(
            "Format '{}' is not allowed for this endpoint.",
            format_label(format)
        ));
    }
    Ok(format)
}

fn parse_format(value: &str) -> Option<GeneratedEndpointResponseFormat> {
    match value.trim().to_ascii_lowercase().as_str() {
        "json" => Some(GeneratedEndpointResponseFormat::Json),
        "xml" => Some(GeneratedEndpointResponseFormat::Xml),
        "protobuf" | "proto" | "pb" => Some(GeneratedEndpointResponseFormat::Protobuf),
        _ => None,
    }
}

fn format_from_accept_header(req: &HttpRequest) -> Option<GeneratedEndpointResponseFormat> {
    let value = req
        .headers()
        .get(header::ACCEPT)?
        .to_str()
        .ok()?
        .to_ascii_lowercase();
    if value.contains("application/x-protobuf") || value.contains("application/protobuf") {
        Some(GeneratedEndpointResponseFormat::Protobuf)
    } else if value.contains("application/xml") || value.contains("text/xml") {
        Some(GeneratedEndpointResponseFormat::Xml)
    } else if value.contains("application/json") {
        Some(GeneratedEndpointResponseFormat::Json)
    } else {
        None
    }
}

fn simple_public_response(
    endpoint: String,
    format: GeneratedEndpointResponseFormat,
    success: bool,
    message: String,
) -> PublicGeneratedEndpointResponse {
    PublicGeneratedEndpointResponse {
        success,
        endpoint,
        format,
        message,
        columns: Vec::new(),
        rows: Vec::new(),
        row_count: 0,
    }
}

fn format_public_response(
    status: actix_web::http::StatusCode,
    payload: PublicGeneratedEndpointResponse,
) -> HttpResponse {
    match payload.format {
        GeneratedEndpointResponseFormat::Json => HttpResponse::build(status).json(payload),
        GeneratedEndpointResponseFormat::Xml => {
            let body = quick_xml::se::to_string(&payload).unwrap_or_else(|_| {
                format!(
                    "<response><success>false</success><endpoint>{}</endpoint><format>xml</format><message>Failed to serialize XML response.</message><row_count>0</row_count></response>",
                    payload.endpoint
                )
            });
            HttpResponse::build(status)
                .content_type("application/xml; charset=utf-8")
                .body(body)
        }
        GeneratedEndpointResponseFormat::Protobuf => {
            let bytes = ProtobufGeneratedEndpointResponse::from(payload).encode_to_vec();
            HttpResponse::build(status)
                .content_type("application/x-protobuf")
                .body(bytes)
        }
    }
}

fn format_label(format: GeneratedEndpointResponseFormat) -> &'static str {
    match format {
        GeneratedEndpointResponseFormat::Json => "json",
        GeneratedEndpointResponseFormat::Xml => "xml",
        GeneratedEndpointResponseFormat::Protobuf => "protobuf",
    }
}

pub fn generated_endpoint_parameter_type_to_data_type(
    data_type: GeneratedEndpointParameterType,
) -> DataType {
    match data_type {
        GeneratedEndpointParameterType::Int => DataType::Int,
        GeneratedEndpointParameterType::Float => DataType::Float,
        GeneratedEndpointParameterType::Varchar => DataType::Varchar(255),
        GeneratedEndpointParameterType::Boolean => DataType::Boolean,
        GeneratedEndpointParameterType::Date => DataType::Date,
        GeneratedEndpointParameterType::Datetime => DataType::Datetime,
    }
}
