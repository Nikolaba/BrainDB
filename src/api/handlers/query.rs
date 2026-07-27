use actix_web::{web, HttpRequest, HttpResponse, Result};
use std::sync::Mutex;

use crate::api::dto::{
    ApiMessageResponse, ExplainResponse, ExplainStepDto, QueryRequest, QueryResponse,
};
use crate::api::security::require_api_identity;
use crate::database::manager::DatabaseManager;
use crate::distributed::read_replica::{classify_sql, parse_preferred_node, QueryKind};
use crate::execution::executor::{execute_sql, execute_sql_as_api_user};
use crate::execution::planner::{plan_query, PlanStep};
use crate::parser;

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

    let preferred = query
        .preferred_node
        .or_else(|| parse_preferred_node(req.headers().get("X-BrainDB-Preferred-Node").and_then(|v| v.to_str().ok())));
    let kind = classify_sql(&query.sql);
    // Single-process advisory routing metadata (multi-node runtime uses QueryRouter).
    let routed_node = preferred.or(Some(1));

    let response = QueryResponse {
        success: result.success,
        message: result.message,
        columns: result.columns,
        rows: result.rows,
        query_kind: Some(match kind {
            QueryKind::Read => "read".into(),
            QueryKind::Write => "write".into(),
        }),
        routed_node,
    };

    if response.success {
        Ok(HttpResponse::Ok().json(response))
    } else if is_authorization_error(&response.message) {
        Ok(HttpResponse::Forbidden().json(response))
    } else {
        Ok(HttpResponse::BadRequest().json(response))
    }
}

#[utoipa::path(
    post,
    path = "/api/explain",
    tag = "Query",
    security(("bearer_auth" = [])),
    request_body = QueryRequest,
    responses(
        (status = 200, description = "Query plan", body = ExplainResponse),
        (status = 400, description = "Explain failed", body = ExplainResponse),
        (status = 401, description = "Missing or invalid bearer token", body = ApiMessageResponse)
    )
)]
pub async fn explain_query(
    req: HttpRequest,
    db_mgr: web::Data<Mutex<DatabaseManager>>,
    query: web::Json<QueryRequest>,
) -> Result<HttpResponse> {
    let mut mgr = db_mgr.lock().unwrap();
    if let Err(response) = require_api_identity(&req, &mgr) {
        return Ok(response);
    }

    let previous_database = mgr.config.current_database.clone();
    if let Some(ref database) = query.database {
        mgr.config.current_database = database.clone();
    }

    let sql = query.sql.trim();
    let inner_sql = sql
        .strip_prefix("EXPLAIN")
        .or_else(|| sql.strip_prefix("explain"))
        .map(|s| s.trim())
        .unwrap_or(sql);

    let command = parser::parse_command(inner_sql);
    let response = if let Some(db) = mgr.get_current_database() {
        match plan_query(db, &command) {
            Some(plan) => {
                let steps = plan
                    .steps
                    .iter()
                    .map(|step| ExplainStepDto {
                        op: plan_step_op(step).to_string(),
                        detail: plan_step_detail(step),
                    })
                    .collect();
                ExplainResponse {
                    success: true,
                    message: format!("Query plan (estimated_cost={})", plan.estimated_cost),
                    estimated_cost: Some(plan.estimated_cost),
                    summary: Some(plan.summary.clone()),
                    steps: Some(steps),
                    tree: Some(plan.summary),
                }
            }
            None => ExplainResponse {
                success: false,
                message:
                    "EXPLAIN is only supported for SELECT / JOIN / nested vector-graph queries."
                        .to_string(),
                estimated_cost: None,
                summary: None,
                steps: None,
                tree: None,
            },
        }
    } else {
        ExplainResponse {
            success: false,
            message: "No database selected.".to_string(),
            estimated_cost: None,
            summary: None,
            steps: None,
            tree: None,
        }
    };

    mgr.config.current_database = previous_database;

    if response.success {
        Ok(HttpResponse::Ok().json(response))
    } else {
        Ok(HttpResponse::BadRequest().json(response))
    }
}

fn plan_step_op(step: &PlanStep) -> &'static str {
    match step {
        PlanStep::IndexScan { .. } => "IndexScan",
        PlanStep::SeqScan { .. } => "SeqScan",
        PlanStep::HashJoin { .. } => "HashJoin",
        PlanStep::NestedLoopJoin { .. } => "NestedLoopJoin",
        PlanStep::Filter { .. } => "Filter",
        PlanStep::Project { .. } => "Project",
        PlanStep::NestedVectorGraph { .. } => "NestedVectorGraph",
        PlanStep::PushDownFilter { .. } => "PushDownFilter",
    }
}

fn plan_step_detail(step: &PlanStep) -> String {
    match step {
        PlanStep::IndexScan { table, index, key } => format!("{table}.{index} = {key}"),
        PlanStep::SeqScan { table } => table.clone(),
        PlanStep::HashJoin {
            left_table,
            right_table,
            on,
            join_type,
        }
        | PlanStep::NestedLoopJoin {
            left_table,
            right_table,
            on,
            join_type,
        } => format!("{join_type} {left_table} ⋈ {right_table} ON {} = {}", on.0, on.1),
        PlanStep::Filter { predicate } => predicate.clone(),
        PlanStep::Project { columns } => columns.join(", "),
        PlanStep::NestedVectorGraph {
            target_table,
            graph_name,
            relationship,
            vector_collection,
        } => format!("{vector_collection} → {graph_name}.{relationship} → {target_table}"),
        PlanStep::PushDownFilter { description } => description.clone(),
    }
}

fn is_authorization_error(message: &str) -> bool {
    message.contains("does not have") || message.contains("not allowed through remote access")
}
