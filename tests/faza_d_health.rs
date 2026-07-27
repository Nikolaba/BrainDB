use std::sync::Mutex;

use actix_web::{test, web, App};

use BrainDB_NEW::api;
use BrainDB_NEW::distributed::health::ClusterRuntime;

#[actix_web::test]
async fn health_endpoint_returns_cluster_status() {
    let cluster = web::Data::new(Mutex::new(ClusterRuntime::three_node_local(22100)));
    let app = test::init_service(
        App::new()
            .app_data(cluster)
            .configure(api::configure),
    )
    .await;

    let req = test::TestRequest::get().uri("/api/health").to_request();
    let body: serde_json::Value = test::call_and_read_body_json(&app, req).await;
    assert!(body.get("nodes").is_some());
    assert!(body.get("leader_id").is_some());
    assert_eq!(body["healthy_majority"], true);
    assert_eq!(body["heartbeat_interval_secs"], 5);
}
