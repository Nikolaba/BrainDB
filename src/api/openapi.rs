use utoipa::openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme};
use utoipa::{Modify, OpenApi};

pub struct SecurityAddon;

impl Modify for SecurityAddon {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let components = openapi.components.get_or_insert_with(Default::default);
        components.add_security_scheme(
            "bearer_auth",
            SecurityScheme::Http(
                HttpBuilder::new()
                    .scheme(HttpAuthScheme::Bearer)
                    .bearer_format("JWT")
                    .build(),
            ),
        );
    }
}

#[derive(OpenApi)]
#[openapi(
    paths(
        crate::api::handlers::auth::login,
        crate::api::handlers::auth::profile,
        crate::api::handlers::admin::overview,
        crate::api::handlers::admin::create_or_bootstrap_login,
        crate::api::handlers::admin::update_login,
        crate::api::handlers::user_endpoints::get_generated_endpoint_settings,
        crate::api::handlers::user_endpoints::update_generated_endpoint_settings,
        crate::api::handlers::user_endpoints::list_generated_endpoints,
        crate::api::handlers::user_endpoints::create_generated_endpoint,
        crate::api::handlers::user_endpoints::update_generated_endpoint,
        crate::api::handlers::user_endpoints::delete_generated_endpoint,
        crate::api::handlers::catalog::list_databases,
        crate::api::handlers::catalog::drop_database,
        crate::api::handlers::catalog::list_tables,
        crate::api::handlers::catalog::list_graphs,
        crate::api::handlers::catalog::list_vectors,
        crate::api::handlers::catalog::list_procedures,
        crate::api::handlers::catalog::list_functions,
        crate::api::handlers::query::execute_query,
        crate::api::handlers::query::explain_query,
        crate::api::handlers::health::cluster_health,
        crate::api::handlers::agent::create_session,
        crate::api::handlers::agent::agent_query,
        crate::api::handlers::agent::store_agent_experience,
        crate::api::handlers::terminal::execute_terminal,
        crate::user_endpoints::execute_generated_endpoint,
        crate::api::handlers::storage::load_to_storage,
        crate::api::handlers::docs::get_help_docs
    ),
    components(
        schemas(
            crate::auth::model::DatabaseRole,
            crate::terminal::TerminalRuntime,
            crate::user_endpoints::GeneratedEndpointParameterType,
            crate::user_endpoints::GeneratedEndpointParameterSource,
            crate::user_endpoints::GeneratedEndpointResponseFormat,
            crate::user_endpoints::GeneratedEndpointParameter,
            crate::user_endpoints::GeneratedEndpointDefinition,
            crate::user_endpoints::PublicGeneratedEndpointRow,
            crate::user_endpoints::PublicGeneratedEndpointResponse,
            crate::api::dto::DatabaseInfo,
            crate::api::dto::TableInfo,
            crate::api::dto::GraphInfo,
            crate::api::dto::VectorInfo,
            crate::api::dto::ProcedureInfo,
            crate::api::dto::FunctionInfo,
            crate::api::dto::QueryRequest,
            crate::api::dto::QueryResponse,
            crate::api::dto::ExplainStepDto,
            crate::api::dto::ExplainResponse,
            crate::agent::dto::CreateSessionResponse,
            crate::agent::dto::EmotionalState,
            crate::agent::dto::Intent,
            crate::agent::dto::AgentQuery,
            crate::agent::dto::MemoryRecord,
            crate::agent::dto::AgentResponse,
            crate::agent::dto::ExperiencePayload,
            crate::agent::dto::StoreResult,
            crate::distributed::health::ClusterHealth,
            crate::distributed::health::NodeHealth,
            crate::distributed::health::NodeHealthStatus,
            crate::api::dto::LoadStorageRequest,
            crate::api::dto::LoginRequest,
            crate::api::dto::LoginResponse,
            crate::api::dto::AuthProfileResponse,
            crate::api::dto::LoginGrantInfo,
            crate::api::dto::AdminLoginInfo,
            crate::api::dto::ServerRuntimeInfo,
            crate::api::dto::AdminOverviewResponse,
            crate::api::dto::CreateLoginRequest,
            crate::api::dto::UpdateLoginRequest,
            crate::api::dto::GeneratedEndpointListenerSettings,
            crate::api::dto::GeneratedEndpointParameterInfo,
            crate::api::dto::GeneratedEndpointInfo,
            crate::api::dto::CreateGeneratedEndpointRequest,
            crate::api::dto::UpdateGeneratedEndpointRequest,
            crate::api::dto::ApiMessageResponse,
            crate::api::dto::ApiErrorDetailResponse,
            crate::api::dto::TerminalCommandRequest,
            crate::api::dto::TerminalCommandResponse
        )
    ),
    modifiers(&SecurityAddon),
    tags(
        (name = "Auth", description = "Authentication endpoints"),
        (name = "Admin", description = "User and server administration endpoints"),
        (name = "Catalog", description = "Database object catalog endpoints"),
        (name = "Query", description = "SQL execution endpoints"),
        (name = "Agent", description = "Cognitive agent memory API"),
        (name = "Health", description = "Cluster health and failover monitoring"),
        (name = "Terminal", description = "Web terminal endpoints"),
        (name = "Generated Endpoints", description = "Generated endpoint management and dispatch"),
        (name = "Storage", description = "Persistence endpoints"),
        (name = "Docs", description = "Built-in documentation endpoints")
    ),
    info(
        title = "BrainDB API",
        version = "0.1.0",
        description = "OpenAPI definition for the BrainDB web API."
    )
)]
pub struct ApiDoc;
