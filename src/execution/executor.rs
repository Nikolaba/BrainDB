use std::collections::HashMap;
use std::fs;
use std::path::Path;

use crate::auth::model::DatabaseRole;
use crate::auth::service::{
    create_login, first_accessible_database, grant_database_role, is_server_admin,
    login_has_database_role, set_login_api_enabled, set_login_tcp_enabled,
    visible_databases_for_login,
};
use crate::core::value::{DataType, Value};
use crate::database::manager::DatabaseManager;
use crate::execution::result::ExecutionResult;
use crate::graph::model::Edge;
use crate::memory::build_account_memory_runtime_rows;
use crate::parser::{self, Command, JoinType};
use crate::table::model::{Row, Table};
use crate::vector::vectorizer::{ImageVectorizer, StubVectorizer};

/// Physical join algorithm chosen by the executor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinStrategy {
    NestedLoop,
    HashJoin,
}

const HASH_JOIN_ROW_THRESHOLD: usize = 100;

pub fn choose_join_strategy(left_rows: usize, right_rows: usize) -> JoinStrategy {
    if left_rows > HASH_JOIN_ROW_THRESHOLD && right_rows > HASH_JOIN_ROW_THRESHOLD {
        JoinStrategy::HashJoin
    } else {
        JoinStrategy::NestedLoop
    }
}

#[derive(Debug, Clone)]
pub struct ApiExecutionContext {
    pub username: String,
    pub database_override: Option<String>,
    pub allow_run_script: bool,
}

pub fn execute_sql(mgr: &mut DatabaseManager, sql: &str) -> ExecutionResult {
    execute_sql_internal(mgr, sql, None)
}

pub fn execute_sql_as_api_user(
    mgr: &mut DatabaseManager,
    sql: &str,
    username: &str,
    database_override: Option<&str>,
) -> ExecutionResult {
    execute_sql_internal(
        mgr,
        sql,
        Some(ApiExecutionContext {
            username: username.to_string(),
            database_override: database_override.map(|db| db.to_string()),
            allow_run_script: false,
        }),
    )
}

pub fn execute_terminal_command_as_api_user(
    mgr: &mut DatabaseManager,
    command: &str,
    username: &str,
    database_override: Option<&str>,
) -> ExecutionResult {
    execute_sql_internal(
        mgr,
        command,
        Some(ApiExecutionContext {
            username: username.to_string(),
            database_override: database_override.map(|db| db.to_string()),
            allow_run_script: true,
        }),
    )
}

pub fn execute_sql_as_tcp_user(
    mgr: &mut DatabaseManager,
    sql: &str,
    username: &str,
    session_database: &mut Option<String>,
) -> ExecutionResult {
    match parser::parse_command(sql) {
        Command::UseDatabase { name } => {
            if mgr.config.get_database(&name).is_none() {
                return ExecutionResult::error(format!("Database '{}' does not exist", name));
            }
            if !login_has_database_role(&mgr.config, username, &name, DatabaseRole::Read) {
                return ExecutionResult::error(format!(
                    "Login '{}' does not have Read access on database '{}'.",
                    username, name
                ));
            }
            *session_database = Some(name.clone());
            ExecutionResult::success(format!("Switched session to database '{}'.", name))
        }
        _ => {
            if session_database.is_none() {
                *session_database = first_accessible_database(&mgr.config, username);
            }
            execute_sql_as_api_user(mgr, sql, username, session_database.as_deref())
        }
    }
}

fn execute_sql_internal(
    mgr: &mut DatabaseManager,
    sql: &str,
    api_context: Option<ApiExecutionContext>,
) -> ExecutionResult {
    let mut command_queue = vec![sql.to_string()];
    let mut last_result = ExecutionResult::success("No commands matched");

    while let Some(current_sql) = command_queue.first().cloned() {
        command_queue.remove(0);
        let command = parser::parse_command(&current_sql);

        if let Some(ref context) = api_context {
            if let Err(message) = authorize_api_command(mgr, context, &command) {
                return ExecutionResult::error(message);
            }
        }

        let override_db = api_context
            .as_ref()
            .and_then(|context| database_override_for_command(context, &command));

        last_result = with_database_override(mgr, override_db, |mgr| {
            execute_command(mgr, command, &mut command_queue, api_context.as_ref())
        });
        if last_result.should_exit {
            break;
        }
    }

    last_result
}

fn execute_command(
    mgr: &mut DatabaseManager,
    command: Command,
    command_queue: &mut Vec<String>,
    api_context: Option<&ApiExecutionContext>,
) -> ExecutionResult {
    match command {
        Command::CreateDatabase { name, path } => match mgr.create_database(name.clone(), path) {
            Ok(_) => {
                let _ = mgr.save_config();
                ExecutionResult::success(format!("Database '{}' created.", name))
            }
            Err(e) => ExecutionResult::error(e),
        },
        Command::DropDatabase { name } => match mgr.drop_database(&name) {
            Ok(_) => {
                let _ = mgr.save_config();
                ExecutionResult::success(format!("Database '{}' dropped.", name))
            }
            Err(e) => ExecutionResult::error(e),
        },
        Command::UseDatabase { name } => match mgr.use_database(name.clone()) {
            Ok(_) => {
                let _ = mgr.save_config();
                ExecutionResult::success(format!("Switched to database '{}'.", name))
            }
            Err(e) => ExecutionResult::error(e),
        },
        Command::CreateLogin { username, password } => {
            match create_login(&mut mgr.config, username.clone(), &password) {
                Ok(_) => {
                    let _ = mgr.save_config();
                    ExecutionResult::success(format!("Login '{}' created.", username))
                }
                Err(e) => ExecutionResult::error(e),
            }
        }
        Command::AlterLoginApi { username, enabled } => {
            match set_login_api_enabled(&mut mgr.config, &username, enabled) {
                Ok(_) => {
                    let _ = mgr.save_config();
                    let state = if enabled { "enabled" } else { "disabled" };
                    ExecutionResult::success(format!("API {} for login '{}'.", state, username))
                }
                Err(e) => ExecutionResult::error(e),
            }
        }
        Command::AlterLoginTcp { username, enabled } => {
            match set_login_tcp_enabled(&mut mgr.config, &username, enabled) {
                Ok(_) => {
                    let _ = mgr.save_config();
                    let state = if enabled { "enabled" } else { "disabled" };
                    ExecutionResult::success(format!("TCP {} for login '{}'.", state, username))
                }
                Err(e) => ExecutionResult::error(e),
            }
        }
        Command::GrantDatabaseRole {
            username,
            database,
            role,
        } => match grant_database_role(&mut mgr.config, &username, &database, role) {
            Ok(_) => {
                let _ = mgr.save_config();
                ExecutionResult::success(format!(
                    "Granted {:?} on database '{}' to '{}'.",
                    role, database, username
                ))
            }
            Err(e) => ExecutionResult::error(e),
        },
        Command::CreateTable { name, schema } => {
            if let Some(db) = mgr.get_current_database_mut() {
                match db.create_table(name.clone(), schema) {
                    Ok(_) => ExecutionResult::success(format!("Table '{}' created.", name)),
                    Err(e) => ExecutionResult::error(e),
                }
            } else {
                no_database_selected()
            }
        }
        Command::CreateProcedure {
            name,
            parameters,
            body,
        } => {
            if let Some(db) = mgr.get_current_database_mut() {
                match db.create_procedure(name.clone(), parameters, body) {
                    Ok(_) => ExecutionResult::success(format!("Procedure '{}' created.", name)),
                    Err(e) => ExecutionResult::error(e),
                }
            } else {
                no_database_selected()
            }
        }
        Command::CreateFunction {
            name,
            parameters,
            return_type,
            body,
        } => {
            if let Some(db) = mgr.get_current_database_mut() {
                match db.create_function(name.clone(), parameters, return_type, body) {
                    Ok(_) => ExecutionResult::success(format!("Function '{}' created.", name)),
                    Err(e) => ExecutionResult::error(e),
                }
            } else {
                no_database_selected()
            }
        }
        Command::CallProcedure { name, arguments } => {
            if let Some(db) = mgr.get_current_database() {
                match db.prepare_procedure_statements(&name, &arguments) {
                    Ok(stmts) => {
                        command_queue.splice(0..0, stmts);
                        ExecutionResult::success(format!("Procedure '{}' expanded.", name))
                    }
                    Err(e) => ExecutionResult::error(e),
                }
            } else {
                no_database_selected()
            }
        }
        Command::DropTable { name } => {
            if let Some(db) = mgr.get_current_database_mut() {
                match db.drop_table(&name) {
                    Ok(_) => ExecutionResult::success(format!("Table '{}' dropped.", name)),
                    Err(e) => ExecutionResult::error(e),
                }
            } else {
                no_database_selected()
            }
        }
        Command::TruncateTable { name } => {
            if let Some(db) = mgr.get_current_database_mut() {
                match db.truncate_table(&name) {
                    Ok(_) => ExecutionResult::success(format!("Table '{}' truncated.", name)),
                    Err(e) => ExecutionResult::error(e),
                }
            } else {
                no_database_selected()
            }
        }
        Command::DeleteFrom {
            table_name,
            where_clause,
        } => {
            if let Some(db) = mgr.get_current_database_mut() {
                match db.delete_rows(&table_name, where_clause.as_ref()) {
                    Ok(count) => ExecutionResult::success(format!(
                        "Deleted {} row(s) from '{}'.",
                        count, table_name
                    )),
                    Err(e) => ExecutionResult::error(e),
                }
            } else {
                no_database_selected()
            }
        }
        Command::InsertInto {
            table_name,
            values,
            add_vector,
        } => {
            let (storage_path, vector_dimension) = current_vector_defaults(mgr);
            if let Some(db) = mgr.get_current_database_mut() {
                let result = if add_vector {
                    let vectorizer = StubVectorizer::new(vector_dimension);
                    db.insert_row_with_vectorization(
                        &table_name,
                        values,
                        true,
                        Some(&vectorizer),
                        &storage_path,
                        vector_dimension,
                    )
                } else {
                    db.insert_row(&table_name, values)
                };

                match result {
                    Ok(_) => {
                        ExecutionResult::success(format!("Row inserted into '{}'.", table_name))
                    }
                    Err(e) => ExecutionResult::error(e),
                }
            } else {
                no_database_selected()
            }
        }
        Command::CreateGraphEdge { name } => {
            if let Some(db) = mgr.get_current_database_mut() {
                match db.create_graph(name.clone()) {
                    Ok(_) => ExecutionResult::success(format!("Graph '{}' created.", name)),
                    Err(e) => ExecutionResult::error(e),
                }
            } else {
                no_database_selected()
            }
        }
        Command::CreateVector { name } => {
            let (_, vector_dimension) = current_vector_defaults(mgr);
            if let Some(db) = mgr.get_current_database_mut() {
                match db.create_vector_collection(name.clone(), vector_dimension) {
                    Ok(_) => {
                        ExecutionResult::success(format!("Vector collection '{}' created.", name))
                    }
                    Err(e) => ExecutionResult::error(e),
                }
            } else {
                no_database_selected()
            }
        }
        Command::InsertEdge {
            graph_name,
            from_table,
            from_id,
            relationship,
            to_table,
            to_id,
        } => {
            if let Some(db) = mgr.get_current_database_mut() {
                let from_id_val = Value::from_string(&from_id, &DataType::Int);
                let to_id_val = Value::from_string(&to_id, &DataType::Int);

                match db.insert_edge(
                    &graph_name,
                    &from_table,
                    from_id_val,
                    &relationship,
                    &to_table,
                    to_id_val,
                ) {
                    Ok(_) => ExecutionResult::success(format!(
                        "Edge inserted into graph '{}'.",
                        graph_name
                    )),
                    Err(e) => ExecutionResult::error(e),
                }
            } else {
                no_database_selected()
            }
        }
        Command::InsertVector {
            collection_name,
            table_ref,
            row_id,
            vector,
        } => {
            if let Some(db) = mgr.get_current_database_mut() {
                let row_id_val = row_id.map(|id| Value::from_string(&id, &DataType::Int));
                match db.insert_vector(&collection_name, table_ref, row_id_val, vector) {
                    Ok(_) => ExecutionResult::success(format!(
                        "Vector inserted into collection '{}'.",
                        collection_name
                    )),
                    Err(e) => ExecutionResult::error(e),
                }
            } else {
                no_database_selected()
            }
        }
        Command::SelectTable {
            name,
            where_clause,
            limit,
            projection,
        } => {
            if let Some(db) = mgr.get_current_database() {
                match db.get_table(&name) {
                    Ok(table) => {
                        let strategy = table.scan_strategy(where_clause.as_ref());
                        let mut matched =
                            table.collect_matching_rows(&strategy, where_clause.as_ref());
                        if let Some(n) = limit {
                            matched.truncate(n);
                        }
                        let (columns, rows) = crate::execution::expr_eval::project_rows(
                            &projection,
                            &matched,
                            &table.schema,
                        );

                        ExecutionResult::success_with_rows(
                            format!("{} row(s) returned", rows.len()),
                            columns,
                            rows,
                        )
                    }
                    Err(e) => ExecutionResult::error(e),
                }
            } else {
                no_database_selected()
            }
        }
        Command::SelectJoin {
            left_table,
            right_table,
            join_type,
            join_condition,
            where_clause: _,
            limit,
        } => {
            if let Some(db) = mgr.get_current_database() {
                let left = match db.get_table(&left_table) {
                    Ok(t) => t,
                    Err(e) => return ExecutionResult::error(e),
                };
                let right = match db.get_table(&right_table) {
                    Ok(t) => t,
                    Err(e) => return ExecutionResult::error(e),
                };

                let left_col_name = join_condition
                    .left_column
                    .split('.')
                    .last()
                    .unwrap_or(&join_condition.left_column);
                let right_col_name = join_condition
                    .right_column
                    .split('.')
                    .last()
                    .unwrap_or(&join_condition.right_column);

                let left_idx = match left
                    .schema
                    .columns
                    .iter()
                    .position(|c| c.name == left_col_name)
                {
                    Some(idx) => idx,
                    None => return ExecutionResult::error("Join columns not found in tables"),
                };
                let right_idx = match right
                    .schema
                    .columns
                    .iter()
                    .position(|c| c.name == right_col_name)
                {
                    Some(idx) => idx,
                    None => return ExecutionResult::error("Join columns not found in tables"),
                };

                let mut columns = Vec::new();
                for col in &left.schema.columns {
                    columns.push(format!("{}.{}", left_table, col.name));
                }
                for col in &right.schema.columns {
                    columns.push(format!("{}.{}", right_table, col.name));
                }

                let strategy = choose_join_strategy(left.rows.len(), right.rows.len());
                let result_rows = match (join_type, strategy) {
                    (JoinType::Inner, JoinStrategy::HashJoin) => {
                        execute_hash_join_inner(left, right, left_idx, right_idx)
                    }
                    (JoinType::Left, JoinStrategy::HashJoin) => {
                        execute_hash_join_left(left, right, left_idx, right_idx)
                    }
                    (JoinType::Right, JoinStrategy::HashJoin) => {
                        execute_hash_join_right(left, right, left_idx, right_idx)
                    }
                    (JoinType::Inner, JoinStrategy::NestedLoop) => {
                        execute_nested_loop_inner(left, right, left_idx, right_idx)
                    }
                    (JoinType::Left, JoinStrategy::NestedLoop) => {
                        execute_nested_loop_left(left, right, left_idx, right_idx)
                    }
                    (JoinType::Right, JoinStrategy::NestedLoop) => {
                        execute_nested_loop_right(left, right, left_idx, right_idx)
                    }
                };

                let mut rows = result_rows
                    .into_iter()
                    .map(|row| row.into_iter().map(|v| format!("{:?}", v)).collect())
                    .collect::<Vec<Vec<String>>>();
                if let Some(n) = limit {
                    rows.truncate(n);
                }

                ExecutionResult::success_with_rows(
                    format!("{} row(s) returned", rows.len()),
                    columns,
                    rows,
                )
            } else {
                no_database_selected()
            }
        }
        Command::SelectGraph { name, where_clause } => {
            if let Some(db) = mgr.get_current_database() {
                match db.get_graph(&name) {
                    Ok(graph) => {
                        let mut filtered_edges: Vec<&Edge> = graph.edges.iter().collect();
                        if let Some(where_cond) = &where_clause {
                            filtered_edges.retain(|edge| {
                                match where_cond.column.to_ascii_lowercase().as_str() {
                                    "relationship" => {
                                        let val = Value::Varchar(edge.relationship.clone());
                                        let target = Value::Varchar(where_cond.value.clone());
                                        val.compare(&where_cond.operator, &target)
                                    }
                                    "from_table" => {
                                        let val = Value::Varchar(edge.from_table.clone());
                                        let target = Value::Varchar(where_cond.value.clone());
                                        val.compare(&where_cond.operator, &target)
                                    }
                                    _ => false,
                                }
                            });
                        }

                        let columns = vec![
                            "from_table".to_string(),
                            "from_id".to_string(),
                            "relationship".to_string(),
                            "to_table".to_string(),
                            "to_id".to_string(),
                        ];
                        let rows = filtered_edges
                            .iter()
                            .map(|edge| {
                                vec![
                                    edge.from_table.clone(),
                                    format!("{:?}", edge.from_id),
                                    edge.relationship.clone(),
                                    edge.to_table.clone(),
                                    format!("{:?}", edge.to_id),
                                ]
                            })
                            .collect::<Vec<Vec<String>>>();

                        ExecutionResult::success_with_rows(
                            format!("{} edge(s) returned", rows.len()),
                            columns,
                            rows,
                        )
                    }
                    Err(e) => ExecutionResult::error(e),
                }
            } else {
                no_database_selected()
            }
        }
        Command::SelectGraphEdges {
            graph_name,
            where_clause,
        } => execute_command(
            mgr,
            Command::SelectGraph {
                name: graph_name,
                where_clause,
            },
            command_queue,
            api_context,
        ),
        Command::SelectVector {
            name,
            where_clause: _,
        } => {
            if let Some(db) = mgr.get_current_database() {
                match db.get_vector_collection(&name) {
                    Ok(vec_col) => {
                        let columns = vec![
                            "index".to_string(),
                            "table_ref".to_string(),
                            "row_id".to_string(),
                            "vector".to_string(),
                        ];
                        let rows = vec_col
                            .entries
                            .iter()
                            .enumerate()
                            .map(|(idx, entry)| {
                                vec![
                                    idx.to_string(),
                                    entry.table_ref.clone().unwrap_or("NULL".to_string()),
                                    entry
                                        .row_id
                                        .as_ref()
                                        .map(|v| format!("{:?}", v))
                                        .unwrap_or("NULL".to_string()),
                                    format!(
                                        "[{}]",
                                        entry
                                            .vector
                                            .iter()
                                            .map(|v| format!("{:.3}", v))
                                            .collect::<Vec<_>>()
                                            .join(", ")
                                    ),
                                ]
                            })
                            .collect::<Vec<Vec<String>>>();

                        ExecutionResult::success_with_rows(
                            format!("{} entry(s) returned", rows.len()),
                            columns,
                            rows,
                        )
                    }
                    Err(e) => ExecutionResult::error(e),
                }
            } else {
                no_database_selected()
            }
        }
        Command::SelectWithGraphVector {
            target_table,
            graph_name,
            relationship,
            vector_collection,
            image_path,
        } => {
            if let Some(db) = mgr.get_current_database() {
                let dimension = match db.get_vector_collection(&vector_collection) {
                    Ok(c) => c.dimension,
                    Err(e) => return ExecutionResult::error(e),
                };
                let vectorizer = StubVectorizer::new(dimension);
                let target_vec = match vectorizer.vectorize_image(&image_path) {
                    Ok(v) => v,
                    Err(e) => return ExecutionResult::error(e),
                };

                // Push-down: ask HNSW for a small candidate set, then use adjacency
                // index + PK lookup instead of full-table scans.
                const CANDIDATE_K: usize = 16;
                let similar_vectors = match db.find_similar_vectors(
                    &vector_collection,
                    &target_vec,
                    Some(CANDIDATE_K),
                ) {
                    Ok(v) => v,
                    Err(e) => return ExecutionResult::error(e),
                };

                if similar_vectors.is_empty() {
                    return ExecutionResult::success_with_rows(
                        "0 row(s) returned (no similar vectors found)",
                        vec![],
                        vec![],
                    );
                }

                let table = match db.get_table(&target_table) {
                    Ok(t) => t,
                    Err(e) => return ExecutionResult::error(e),
                };

                let mut valid_ids: Vec<Value> = Vec::new();
                for (_score, entry) in &similar_vectors {
                    let Some(closest_id) = entry.row_id.as_ref() else {
                        continue;
                    };
                    let related_nodes =
                        match db.find_related_nodes(&graph_name, &relationship, closest_id) {
                            Ok(nodes) => nodes,
                            Err(e) => return ExecutionResult::error(e),
                        };
                    for (tbl, id) in related_nodes {
                        if tbl == target_table && !valid_ids.contains(&id) {
                            valid_ids.push(id);
                        }
                    }
                    // Early exit once we have matches from the closest useful candidate.
                    if !valid_ids.is_empty() {
                        break;
                    }
                }

                if valid_ids.is_empty() {
                    return ExecutionResult::success_with_rows(
                        "0 row(s) returned (no related nodes in target table)",
                        vec![],
                        vec![],
                    );
                }

                let columns = table
                    .schema
                    .columns
                    .iter()
                    .map(|c| c.name.clone())
                    .collect::<Vec<_>>();

                // Push-down: resolve target rows via PK index (O(|ids|)) not O(N) scan.
                let mut rows = Vec::with_capacity(valid_ids.len());
                for id in &valid_ids {
                    if let Some(row_idx) = table.lookup_by_pk(id) {
                        if let Some(row) = table.rows.get(row_idx) {
                            rows.push(
                                row.values
                                    .iter()
                                    .map(|v| format!("{:?}", v))
                                    .collect::<Vec<_>>(),
                            );
                        }
                    }
                }

                ExecutionResult::success_with_rows(
                    format!("{} row(s) returned", rows.len()),
                    columns,
                    rows,
                )
            } else {
                no_database_selected()
            }
        }
        Command::FindVector {
            collection_name,
            image_path,
        } => {
            if let Some(db) = mgr.get_current_database() {
                let dimension = match db.get_vector_collection(&collection_name) {
                    Ok(col) => col.dimension,
                    Err(e) => return ExecutionResult::error(e),
                };
                let vectorizer = StubVectorizer::new(dimension);
                let target_vec = match vectorizer.vectorize_image(&image_path) {
                    Ok(v) => v,
                    Err(e) => return ExecutionResult::error(e),
                };

                match db.find_similar_vectors(&collection_name, &target_vec, Some(10)) {
                    Ok(similar_vectors) => {
                        let columns = vec![
                            "similarity_score".to_string(),
                            "table_ref".to_string(),
                            "row_id".to_string(),
                        ];
                        let rows = similar_vectors
                            .into_iter()
                            .map(|(score, entry)| {
                                vec![
                                    format!("{:.4}", score),
                                    entry.table_ref.clone().unwrap_or("NULL".to_string()),
                                    entry
                                        .row_id
                                        .as_ref()
                                        .map(|v| format!("{:?}", v))
                                        .unwrap_or("NULL".to_string()),
                                ]
                            })
                            .collect::<Vec<Vec<String>>>();
                        ExecutionResult::success_with_rows(
                            format!("{} similar vector(s) found", rows.len()),
                            columns,
                            rows,
                        )
                    }
                    Err(e) => ExecutionResult::error(e),
                }
            } else {
                no_database_selected()
            }
        }
        Command::Explain { inner } => {
            if let Some(db) = mgr.get_current_database() {
                match crate::execution::planner::plan_query(db, &inner) {
                    Some(plan) => {
                        let (columns, rows) = crate::execution::planner::explain_to_rows(&plan);
                        ExecutionResult::success_with_rows(
                            format!("Query plan (estimated_cost={})", plan.estimated_cost),
                            columns,
                            rows,
                        )
                    }
                    None => ExecutionResult::error(
                        "EXPLAIN is only supported for SELECT / JOIN queries.".to_string(),
                    ),
                }
            } else {
                no_database_selected()
            }
        }
        Command::SysTables => {
            if let Some(db) = mgr.get_current_database() {
                let columns = vec!["table_name".to_string(), "columns".to_string()];
                let rows = db
                    .tables
                    .iter()
                    .map(|(name, table)| vec![name.clone(), table.schema.columns.len().to_string()])
                    .collect::<Vec<Vec<String>>>();
                ExecutionResult::success_with_rows(
                    format!("{} table(s) returned", rows.len()),
                    columns,
                    rows,
                )
            } else {
                no_database_selected()
            }
        }
        Command::SysColumns => {
            if let Some(db) = mgr.get_current_database() {
                let columns = vec![
                    "table_name".to_string(),
                    "column_name".to_string(),
                    "data_type".to_string(),
                ];
                let mut rows = Vec::new();
                for (table_name, table) in &db.tables {
                    for col in &table.schema.columns {
                        rows.push(vec![
                            table_name.clone(),
                            col.name.clone(),
                            format!("{:?}", col.data_type),
                        ]);
                    }
                }
                ExecutionResult::success_with_rows(
                    format!("{} column(s) returned", rows.len()),
                    columns,
                    rows,
                )
            } else {
                no_database_selected()
            }
        }
        Command::SysGraphs => {
            if let Some(db) = mgr.get_current_database() {
                let columns = vec!["graph_name".to_string(), "edges".to_string()];
                let rows = db
                    .graphs
                    .iter()
                    .map(|(name, graph)| vec![name.clone(), graph.edges.len().to_string()])
                    .collect::<Vec<Vec<String>>>();
                ExecutionResult::success_with_rows(
                    format!("{} graph(s) returned", rows.len()),
                    columns,
                    rows,
                )
            } else {
                no_database_selected()
            }
        }
        Command::SysVectors => {
            if let Some(db) = mgr.get_current_database() {
                let columns = vec![
                    "vector_name".to_string(),
                    "dimension".to_string(),
                    "entries".to_string(),
                ];
                let rows = db
                    .vectors
                    .iter()
                    .map(|(name, vec_col)| {
                        vec![
                            name.clone(),
                            vec_col.dimension.to_string(),
                            vec_col.entries.len().to_string(),
                        ]
                    })
                    .collect::<Vec<Vec<String>>>();
                ExecutionResult::success_with_rows(
                    format!("{} vector collection(s) returned", rows.len()),
                    columns,
                    rows,
                )
            } else {
                no_database_selected()
            }
        }
        Command::SysMemoryAccounts {
            top_k,
            task_context,
        } => {
            if let Some(db) = mgr.get_current_database() {
                match build_account_memory_runtime_rows(db, top_k, task_context.as_ref()) {
                    Ok(runtime_rows) => {
                        let columns = vec![
                            "entity_id".to_string(),
                            "memory_card".to_string(),
                            "gate_path".to_string(),
                            "top_retrieval_score".to_string(),
                            "admitted_ref_count".to_string(),
                        ];
                        let rows = runtime_rows
                            .into_iter()
                            .map(|row| {
                                vec![
                                    row.entity_id,
                                    row.memory_card,
                                    row.gate_path,
                                    format!("{:.4}", row.top_retrieval_score),
                                    row.admitted_ref_count.to_string(),
                                ]
                            })
                            .collect::<Vec<Vec<String>>>();
                        ExecutionResult::success_with_rows(
                            format!("{} memory runtime row(s) returned", rows.len()),
                            columns,
                            rows,
                        )
                    }
                    Err(error) => ExecutionResult::error(error),
                }
            } else {
                no_database_selected()
            }
        }
        Command::SysDatabases => {
            let visible_databases =
                api_context.map(|ctx| visible_databases_for_login(&mgr.config, &ctx.username));
            let columns = vec![
                "database_name".to_string(),
                "data_file".to_string(),
                "created_at".to_string(),
                "size_bytes".to_string(),
            ];
            let rows = mgr
                .config
                .databases
                .iter()
                .filter(|db_info| {
                    visible_databases
                        .as_ref()
                        .map(|visible| visible.contains(&db_info.name))
                        .unwrap_or(true)
                })
                .map(|db_info| {
                    vec![
                        db_info.name.clone(),
                        db_info.data_file.clone(),
                        db_info.created_at.clone(),
                        db_info.size_bytes.to_string(),
                    ]
                })
                .collect::<Vec<Vec<String>>>();
            ExecutionResult::success_with_rows(
                format!("{} database(s) returned", rows.len()),
                columns,
                rows,
            )
        }
        Command::SysFiles => {
            let visible_databases =
                api_context.map(|ctx| visible_databases_for_login(&mgr.config, &ctx.username));
            let columns = vec![
                "database_name".to_string(),
                "file_type".to_string(),
                "file_path".to_string(),
                "size_bytes".to_string(),
            ];
            let rows = mgr
                .config
                .databases
                .iter()
                .filter(|db_info| {
                    visible_databases
                        .as_ref()
                        .map(|visible| visible.contains(&db_info.name))
                        .unwrap_or(true)
                })
                .map(|db_info| {
                    vec![
                        db_info.name.clone(),
                        "DATA".to_string(),
                        db_info.data_file.clone(),
                        db_info.size_bytes.to_string(),
                    ]
                })
                .collect::<Vec<Vec<String>>>();
            ExecutionResult::success_with_rows(
                format!("{} file(s) returned", rows.len()),
                columns,
                rows,
            )
        }
        Command::LoadToStorage => match mgr.save_current_database() {
            Ok(_) => {
                let _ = mgr.save_config();
                ExecutionResult::success(format!(
                    "Database '{}' saved to storage.",
                    mgr.config.current_database
                ))
            }
            Err(e) => ExecutionResult::error(format!("Error saving database: {}", e)),
        },
        Command::RunScript { path } => match load_bql_script_commands(&path) {
            Ok(commands) if commands.is_empty() => {
                ExecutionResult::error(format!("No executable commands found in '{}'.", path))
            }
            Ok(commands) => {
                command_queue.splice(0..0, commands);
                ExecutionResult::success(format!("Loaded script '{}'.", path))
            }
            Err(e) => ExecutionResult::error(e),
        },
        Command::Exit => {
            let _ = mgr.save_all();
            ExecutionResult::exit("Exiting...")
        }
        Command::Unknown(cmd) => ExecutionResult::error(format!("Unknown command: {}", cmd)),
    }
}

fn no_database_selected() -> ExecutionResult {
    ExecutionResult::error("No database selected.")
}

fn authorize_api_command(
    mgr: &DatabaseManager,
    context: &ApiExecutionContext,
    command: &Command,
) -> Result<(), String> {
    match command {
        Command::CreateDatabase { .. } => {
            if is_server_admin(&mgr.config, &context.username) {
                Ok(())
            } else {
                Err("This command is not allowed through remote access.".to_string())
            }
        }
        Command::DropDatabase { .. }
        | Command::UseDatabase { .. }
        | Command::CreateLogin { .. }
        | Command::AlterLoginApi { .. }
        | Command::AlterLoginTcp { .. }
        | Command::Exit => Err("This command is not allowed through remote access.".to_string()),
        Command::RunScript { .. } => {
            if context.allow_run_script && is_server_admin(&mgr.config, &context.username) {
                Ok(())
            } else {
                Err(
                    "This command is only allowed through the web terminal for server admins."
                        .to_string(),
                )
            }
        }
        Command::GrantDatabaseRole { database, .. } => {
            require_database_role(mgr, &context.username, database, DatabaseRole::Owner)
        }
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
        | Command::SysMemoryAccounts { .. } => {
            let database = database_name_for_contextual_command(mgr, context)?;
            require_database_role(mgr, &context.username, &database, DatabaseRole::Read)
        }
        Command::CreateTable { .. }
        | Command::CreateProcedure { .. }
        | Command::CreateFunction { .. }
        | Command::CallProcedure { .. }
        | Command::DropTable { .. }
        | Command::TruncateTable { .. }
        | Command::DeleteFrom { .. }
        | Command::InsertInto { .. }
        | Command::CreateGraphEdge { .. }
        | Command::CreateVector { .. }
        | Command::InsertEdge { .. }
        | Command::InsertVector { .. }
        | Command::LoadToStorage => {
            let database = database_name_for_contextual_command(mgr, context)?;
            require_database_role(mgr, &context.username, &database, DatabaseRole::Write)
        }
        Command::SysDatabases | Command::SysFiles | Command::Unknown(_) => Ok(()),
    }
}

fn require_database_role(
    mgr: &DatabaseManager,
    username: &str,
    database: &str,
    required: DatabaseRole,
) -> Result<(), String> {
    if login_has_database_role(&mgr.config, username, database, required) {
        Ok(())
    } else {
        Err(format!(
            "Login '{}' does not have {:?} access on database '{}'.",
            username, required, database
        ))
    }
}

fn database_name_for_contextual_command(
    mgr: &DatabaseManager,
    context: &ApiExecutionContext,
) -> Result<String, String> {
    context
        .database_override
        .clone()
        .or_else(|| Some(mgr.config.current_database.clone()))
        .filter(|db| !db.is_empty())
        .ok_or_else(|| "No database selected.".to_string())
}

fn database_override_for_command<'a>(
    context: &'a ApiExecutionContext,
    command: &Command,
) -> Option<&'a str> {
    match command {
        Command::CreateTable { .. }
        | Command::CreateProcedure { .. }
        | Command::CreateFunction { .. }
        | Command::CallProcedure { .. }
        | Command::DropTable { .. }
        | Command::TruncateTable { .. }
        | Command::DeleteFrom { .. }
        | Command::InsertInto { .. }
        | Command::CreateGraphEdge { .. }
        | Command::CreateVector { .. }
        | Command::InsertEdge { .. }
        | Command::InsertVector { .. }
        | Command::SelectTable { .. }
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
        | Command::SysMemoryAccounts { .. }
        | Command::LoadToStorage
        | Command::RunScript { .. } => context.database_override.as_deref(),
        _ => None,
    }
}

fn with_database_override<T>(
    mgr: &mut DatabaseManager,
    override_db: Option<&str>,
    action: impl FnOnce(&mut DatabaseManager) -> T,
) -> T {
    if let Some(database) = override_db {
        let previous = mgr.config.current_database.clone();
        if previous != database {
            mgr.config.current_database = database.to_string();
            let result = action(mgr);
            mgr.config.current_database = previous;
            result
        } else {
            action(mgr)
        }
    } else {
        action(mgr)
    }
}

fn current_vector_defaults(mgr: &DatabaseManager) -> (String, usize) {
    mgr.config
        .get_database(&mgr.config.current_database)
        .map(|db| {
            (
                db.vectorization.image_storage_path.clone(),
                db.vectorization.image_vector_dimension,
            )
        })
        .unwrap_or_else(|| ("./images".to_string(), 512))
}

fn load_bql_script_commands(path: &str) -> Result<Vec<String>, String> {
    let normalized_path = Path::new(path);
    let extension = normalized_path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    if !extension.eq_ignore_ascii_case("bql") {
        return Err("Only .bql files can be executed with run.".to_string());
    }

    let contents = fs::read_to_string(normalized_path)
        .map_err(|error| format!("Failed to read script '{}': {}", path, error))?;
    Ok(split_bql_commands(&contents))
}

fn split_bql_commands(contents: &str) -> Vec<String> {
    let mut commands = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;

    for line in contents.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("--") {
            continue;
        }

        for ch in line.chars() {
            match ch {
                '\'' => {
                    in_quotes = !in_quotes;
                    current.push(ch);
                }
                ';' if !in_quotes => {
                    let candidate = current.trim();
                    if !candidate.is_empty() {
                        commands.push(candidate.to_string());
                    }
                    current.clear();
                }
                _ => current.push(ch),
            }
        }
        current.push('\n');
    }

    let candidate = current.trim();
    if !candidate.is_empty() {
        commands.push(candidate.to_string());
    }

    commands
}

fn merge_joined_rows(left: &Row, right: &Row) -> Vec<Value> {
    let mut combined = left.values.clone();
    combined.extend(right.values.clone());
    combined
}

fn null_pad_right(left: &Row, right_cols: usize) -> Vec<Value> {
    let mut combined = left.values.clone();
    for _ in 0..right_cols {
        combined.push(Value::Varchar("NULL".to_string()));
    }
    combined
}

fn null_pad_left(left_cols: usize, right: &Row) -> Vec<Value> {
    let mut combined = Vec::new();
    for _ in 0..left_cols {
        combined.push(Value::Varchar("NULL".to_string()));
    }
    combined.extend(right.values.clone());
    combined
}

fn build_join_hash<'a>(
    table: &'a Table,
    key_idx: usize,
) -> HashMap<Value, Vec<&'a Row>> {
    let mut map: HashMap<Value, Vec<&Row>> = HashMap::new();
    for row in &table.rows {
        if let Some(key) = row.values.get(key_idx) {
            map.entry(key.clone()).or_default().push(row);
        }
    }
    map
}

fn execute_hash_join_inner(
    left: &Table,
    right: &Table,
    left_idx: usize,
    right_idx: usize,
) -> Vec<Vec<Value>> {
    // Build on the smaller side, probe with the larger.
    let build_right = right.rows.len() <= left.rows.len();
    let mut result = Vec::new();

    if build_right {
        let hash = build_join_hash(right, right_idx);
        for left_row in &left.rows {
            if let Some(key) = left_row.values.get(left_idx) {
                if let Some(matches) = hash.get(key) {
                    for right_row in matches {
                        result.push(merge_joined_rows(left_row, right_row));
                    }
                }
            }
        }
    } else {
        let hash = build_join_hash(left, left_idx);
        for right_row in &right.rows {
            if let Some(key) = right_row.values.get(right_idx) {
                if let Some(matches) = hash.get(key) {
                    for left_row in matches {
                        result.push(merge_joined_rows(left_row, right_row));
                    }
                }
            }
        }
    }
    result
}

fn execute_hash_join_left(
    left: &Table,
    right: &Table,
    left_idx: usize,
    right_idx: usize,
) -> Vec<Vec<Value>> {
    let hash = build_join_hash(right, right_idx);
    let right_cols = right.schema.columns.len();
    let mut result = Vec::new();
    for left_row in &left.rows {
        let mut matched = false;
        if let Some(key) = left_row.values.get(left_idx) {
            if let Some(matches) = hash.get(key) {
                for right_row in matches {
                    result.push(merge_joined_rows(left_row, right_row));
                    matched = true;
                }
            }
        }
        if !matched {
            result.push(null_pad_right(left_row, right_cols));
        }
    }
    result
}

fn execute_hash_join_right(
    left: &Table,
    right: &Table,
    left_idx: usize,
    right_idx: usize,
) -> Vec<Vec<Value>> {
    let hash = build_join_hash(left, left_idx);
    let left_cols = left.schema.columns.len();
    let mut result = Vec::new();
    for right_row in &right.rows {
        let mut matched = false;
        if let Some(key) = right_row.values.get(right_idx) {
            if let Some(matches) = hash.get(key) {
                for left_row in matches {
                    result.push(merge_joined_rows(left_row, right_row));
                    matched = true;
                }
            }
        }
        if !matched {
            result.push(null_pad_left(left_cols, right_row));
        }
    }
    result
}

fn execute_nested_loop_inner(
    left: &Table,
    right: &Table,
    left_idx: usize,
    right_idx: usize,
) -> Vec<Vec<Value>> {
    let mut result = Vec::new();
    for left_row in &left.rows {
        for right_row in &right.rows {
            if left_row.values[left_idx] == right_row.values[right_idx] {
                result.push(merge_joined_rows(left_row, right_row));
            }
        }
    }
    result
}

fn execute_nested_loop_left(
    left: &Table,
    right: &Table,
    left_idx: usize,
    right_idx: usize,
) -> Vec<Vec<Value>> {
    let right_cols = right.schema.columns.len();
    let mut result = Vec::new();
    for left_row in &left.rows {
        let mut matched = false;
        for right_row in &right.rows {
            if left_row.values[left_idx] == right_row.values[right_idx] {
                result.push(merge_joined_rows(left_row, right_row));
                matched = true;
            }
        }
        if !matched {
            result.push(null_pad_right(left_row, right_cols));
        }
    }
    result
}

fn execute_nested_loop_right(
    left: &Table,
    right: &Table,
    left_idx: usize,
    right_idx: usize,
) -> Vec<Vec<Value>> {
    let left_cols = left.schema.columns.len();
    let mut result = Vec::new();
    for right_row in &right.rows {
        let mut matched = false;
        for left_row in &left.rows {
            if left_row.values[left_idx] == right_row.values[right_idx] {
                result.push(merge_joined_rows(left_row, right_row));
                matched = true;
            }
        }
        if !matched {
            result.push(null_pad_left(left_cols, right_row));
        }
    }
    result
}
