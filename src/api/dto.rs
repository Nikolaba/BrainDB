use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::auth::model::DatabaseRole;
use crate::terminal::TerminalRuntime;
use crate::user_endpoints::{
    GeneratedEndpointParameterSource, GeneratedEndpointParameterType,
    GeneratedEndpointResponseFormat,
};

#[derive(Debug, Serialize, ToSchema)]
pub struct DatabaseInfo {
    pub name: String,
    pub file_path: String,
    pub size_bytes: u64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TableInfo {
    pub name: String,
    pub columns: usize,
    pub rows: usize,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct GraphInfo {
    pub name: String,
    pub nodes: usize,
    pub edges: usize,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct VectorInfo {
    pub name: String,
    pub dimension: usize,
    pub count: usize,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ProcedureInfo {
    pub name: String,
    pub parameters: usize,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct FunctionInfo {
    pub name: String,
    pub parameters: usize,
    pub return_type: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct QueryRequest {
    pub sql: String,
    pub database: Option<String>,
    /// Optional preferred cluster node id (also accepted via `X-BrainDB-Preferred-Node`).
    pub preferred_node: Option<u64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct QueryResponse {
    pub success: bool,
    pub message: String,
    pub columns: Option<Vec<String>>,
    pub rows: Option<Vec<Vec<String>>>,
    /// Read/Write classification used by the replica router.
    pub query_kind: Option<String>,
    /// Node the router would send this query to (advisory in single-process mode).
    pub routed_node: Option<u64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ExplainStepDto {
    pub op: String,
    pub detail: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ExplainResponse {
    pub success: bool,
    pub message: String,
    pub estimated_cost: Option<usize>,
    pub summary: Option<String>,
    pub steps: Option<Vec<ExplainStepDto>>,
    pub tree: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct LoadStorageRequest {
    pub database: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LoginResponse {
    pub token: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AuthProfileResponse {
    pub username: String,
    pub is_server_admin: bool,
    pub api_enabled: bool,
    pub tcp_enabled: bool,
    pub python_enabled: bool,
    pub powershell_enabled: bool,
    pub endpoint_authoring_enabled: bool,
    pub generated_endpoints_enabled: bool,
    pub generated_endpoints_base_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LoginGrantInfo {
    pub database: String,
    pub role: DatabaseRole,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AdminLoginInfo {
    pub username: String,
    pub api_enabled: bool,
    pub tcp_enabled: bool,
    pub python_enabled: bool,
    pub powershell_enabled: bool,
    pub endpoint_authoring_enabled: bool,
    pub grants: Vec<LoginGrantInfo>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ServerRuntimeInfo {
    pub https_enabled: bool,
    pub https_host: String,
    pub https_port: u16,
    pub tcp_enabled: bool,
    pub tcp_host: String,
    pub tcp_port: u16,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AdminOverviewResponse {
    pub bootstrap_required: bool,
    pub current_user: Option<String>,
    pub is_server_admin: bool,
    pub server: ServerRuntimeInfo,
    pub databases: Vec<String>,
    pub logins: Vec<AdminLoginInfo>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateLoginRequest {
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub api_enabled: bool,
    #[serde(default)]
    pub tcp_enabled: bool,
    #[serde(default)]
    pub python_enabled: bool,
    #[serde(default)]
    pub powershell_enabled: bool,
    #[serde(default)]
    pub endpoint_authoring_enabled: bool,
    #[serde(default)]
    pub grants: Vec<LoginGrantInfo>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateLoginRequest {
    pub password: Option<String>,
    #[serde(default)]
    pub api_enabled: bool,
    #[serde(default)]
    pub tcp_enabled: bool,
    #[serde(default)]
    pub python_enabled: bool,
    #[serde(default)]
    pub powershell_enabled: bool,
    #[serde(default)]
    pub endpoint_authoring_enabled: bool,
    #[serde(default)]
    pub grants: Vec<LoginGrantInfo>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct GeneratedEndpointListenerSettings {
    pub enabled: bool,
    pub https_enabled: bool,
    pub host: String,
    pub port: u16,
    pub tls_cert_path: String,
    pub tls_key_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct GeneratedEndpointParameterInfo {
    pub name: String,
    pub data_type: GeneratedEndpointParameterType,
    pub source: GeneratedEndpointParameterSource,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct GeneratedEndpointInfo {
    pub name: String,
    pub slug: String,
    pub database: String,
    pub query_template: String,
    pub parameters: Vec<GeneratedEndpointParameterInfo>,
    pub default_format: GeneratedEndpointResponseFormat,
    pub allowed_formats: Vec<GeneratedEndpointResponseFormat>,
    pub created_by: String,
    pub created_at: String,
    pub updated_at: String,
    pub preview_url: String,
    pub can_manage: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateGeneratedEndpointRequest {
    pub name: String,
    pub slug: String,
    pub database: String,
    pub query_template: String,
    #[serde(default)]
    pub parameters: Vec<GeneratedEndpointParameterInfo>,
    #[serde(default = "crate::user_endpoints::default_generated_endpoint_format")]
    pub default_format: GeneratedEndpointResponseFormat,
    #[serde(default)]
    pub allowed_formats: Vec<GeneratedEndpointResponseFormat>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateGeneratedEndpointRequest {
    pub name: String,
    pub slug: String,
    pub database: String,
    pub query_template: String,
    #[serde(default)]
    pub parameters: Vec<GeneratedEndpointParameterInfo>,
    #[serde(default = "crate::user_endpoints::default_generated_endpoint_format")]
    pub default_format: GeneratedEndpointResponseFormat,
    #[serde(default)]
    pub allowed_formats: Vec<GeneratedEndpointResponseFormat>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ApiMessageResponse {
    pub success: bool,
    pub message: String,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ApiErrorDetailResponse {
    pub error: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct TerminalCommandRequest {
    #[serde(default)]
    pub runtime: TerminalRuntime,
    pub command: String,
    pub database: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TerminalCommandResponse {
    pub runtime: TerminalRuntime,
    pub success: bool,
    pub message: String,
    pub columns: Option<Vec<String>>,
    pub rows: Option<Vec<Vec<String>>>,
    pub stdout: Option<String>,
    pub stderr: Option<String>,
    pub exit_code: Option<i32>,
    pub current_database: String,
}
