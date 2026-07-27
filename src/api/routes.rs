use actix_web::web;
use utoipa::OpenApi;
use utoipa_swagger_ui::SwaggerUi;

use crate::api::handlers::{
    admin, agent, auth, catalog, docs, health, query, storage, terminal, user_endpoints,
};
use crate::api::openapi::ApiDoc;

pub fn configure(cfg: &mut web::ServiceConfig) {
    cfg.service(SwaggerUi::new("/api/docs/{_:.*}").url("/api/openapi.json", ApiDoc::openapi()))
        .route("/api/auth/login", web::post().to(auth::login))
        .route("/api/auth/profile", web::get().to(auth::profile))
        .route("/api/admin/overview", web::get().to(admin::overview))
        .route(
            "/api/admin/logins",
            web::post().to(admin::create_or_bootstrap_login),
        )
        .route(
            "/api/admin/logins/{username}",
            web::put().to(admin::update_login),
        )
        .route(
            "/api/admin/generated-endpoint-settings",
            web::get().to(user_endpoints::get_generated_endpoint_settings),
        )
        .route(
            "/api/admin/generated-endpoint-settings",
            web::put().to(user_endpoints::update_generated_endpoint_settings),
        )
        .route(
            "/api/user-endpoints",
            web::get().to(user_endpoints::list_generated_endpoints),
        )
        .route(
            "/api/user-endpoints",
            web::post().to(user_endpoints::create_generated_endpoint),
        )
        .route(
            "/api/user-endpoints/{slug}",
            web::put().to(user_endpoints::update_generated_endpoint),
        )
        .route(
            "/api/user-endpoints/{slug}",
            web::delete().to(user_endpoints::delete_generated_endpoint),
        )
        .route("/api/databases", web::get().to(catalog::list_databases))
        .route(
            "/api/databases/{name}",
            web::delete().to(catalog::drop_database),
        )
        .route(
            "/api/databases/{name}/tables",
            web::get().to(catalog::list_tables),
        )
        .route(
            "/api/databases/{name}/graphs",
            web::get().to(catalog::list_graphs),
        )
        .route(
            "/api/databases/{name}/vectors",
            web::get().to(catalog::list_vectors),
        )
        .route(
            "/api/databases/{name}/procedures",
            web::get().to(catalog::list_procedures),
        )
        .route(
            "/api/databases/{name}/functions",
            web::get().to(catalog::list_functions),
        )
        .route("/api/query", web::post().to(query::execute_query))
        .route("/api/explain", web::post().to(query::explain_query))
        .route("/api/health", web::get().to(health::cluster_health))
        .route("/api/agent/session", web::post().to(agent::create_session))
        .route("/api/agent/query", web::post().to(agent::agent_query))
        .route(
            "/api/agent/experience",
            web::post().to(agent::store_agent_experience),
        )
        .route(
            "/api/terminal/execute",
            web::post().to(terminal::execute_terminal),
        )
        .route(
            "/api/loadToStorage",
            web::post().to(storage::load_to_storage),
        )
        .route("/api/help", web::get().to(docs::get_help_docs));
}
