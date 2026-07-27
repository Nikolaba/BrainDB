use actix_web::{web, HttpResponse, Result};
use std::sync::Mutex;

use crate::distributed::health::{ClusterHealth, ClusterRuntime};

#[utoipa::path(
    get,
    path = "/api/health",
    tag = "Health",
    responses(
        (status = 200, description = "Cluster health snapshot", body = ClusterHealth)
    )
)]
pub async fn cluster_health(
    cluster: web::Data<Mutex<ClusterRuntime>>,
) -> Result<HttpResponse> {
    let mut runtime = cluster.lock().unwrap();
    runtime.tick();
    let health = runtime.health();
    Ok(HttpResponse::Ok().json(health))
}
