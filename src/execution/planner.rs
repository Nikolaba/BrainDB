use serde::{Deserialize, Serialize};

use crate::database::state::Database;
use crate::execution::executor::{choose_join_strategy, JoinStrategy};
use crate::parser::{Command, JoinType, WhereCondition};
use crate::table::model::ScanStrategy;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum PlanStep {
    IndexScan {
        table: String,
        index: String,
        key: String,
    },
    SeqScan {
        table: String,
    },
    HashJoin {
        left_table: String,
        right_table: String,
        on: (String, String),
        join_type: String,
    },
    NestedLoopJoin {
        left_table: String,
        right_table: String,
        on: (String, String),
        join_type: String,
    },
    Filter {
        predicate: String,
    },
    Project {
        columns: Vec<String>,
    },
    /// Nested vector→graph→table pipeline with early filtering.
    NestedVectorGraph {
        target_table: String,
        graph_name: String,
        relationship: String,
        vector_collection: String,
    },
    PushDownFilter {
        description: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueryPlan {
    pub steps: Vec<PlanStep>,
    pub estimated_cost: usize,
    pub summary: String,
}

pub struct CostModel;

impl CostModel {
    pub fn estimate_scan(row_count: usize, strategy: &ScanStrategy) -> usize {
        match strategy {
            ScanStrategy::FullTable => row_count.max(1),
            ScanStrategy::PrimaryKeyLookup(_) => 1,
            ScanStrategy::IndexRange(_) => (row_count / 10).max(1),
        }
    }

    pub fn estimate_join(left_cost: usize, right_cost: usize, strategy: JoinStrategy) -> usize {
        match strategy {
            JoinStrategy::NestedLoop => left_cost.saturating_mul(right_cost),
            JoinStrategy::HashJoin => left_cost.saturating_add(right_cost),
        }
    }
}

/// Build a physical plan for SELECT / JOIN commands. Other commands return None.
pub fn plan_query(db: &Database, command: &Command) -> Option<QueryPlan> {
    match command {
        Command::SelectTable {
            name,
            where_clause,
            limit: _,
            projection: _,
        } => {
            let table = db.get_table(name).ok()?;
            let strategy = table.scan_strategy(where_clause.as_ref());
            let scan_cost = CostModel::estimate_scan(table.rows.len(), &strategy);

            let mut steps = Vec::new();
            match &strategy {
                ScanStrategy::PrimaryKeyLookup(key) => {
                    steps.push(PlanStep::IndexScan {
                        table: name.clone(),
                        index: "pk".to_string(),
                        key: format!("{:?}", key),
                    });
                }
                ScanStrategy::FullTable | ScanStrategy::IndexRange(_) => {
                    steps.push(PlanStep::SeqScan {
                        table: name.clone(),
                    });
                    if let Some(cond) = where_clause {
                        steps.push(PlanStep::Filter {
                            predicate: format_predicate(cond),
                        });
                    }
                }
            }
            steps.push(PlanStep::Project {
                columns: table
                    .schema
                    .columns
                    .iter()
                    .map(|c| c.name.clone())
                    .collect(),
            });

            let summary = format_plan_tree(&steps, scan_cost);
            Some(QueryPlan {
                steps,
                estimated_cost: scan_cost,
                summary,
            })
        }
        Command::SelectJoin {
            left_table,
            right_table,
            join_type,
            join_condition,
            ..
        } => {
            let left = db.get_table(left_table).ok()?;
            let right = db.get_table(right_table).ok()?;
            let strategy = choose_join_strategy(left.rows.len(), right.rows.len());
            let left_cost = CostModel::estimate_scan(left.rows.len(), &ScanStrategy::FullTable);
            let right_cost = CostModel::estimate_scan(right.rows.len(), &ScanStrategy::FullTable);
            let join_cost = CostModel::estimate_join(left_cost, right_cost, strategy);

            let join_type_str = match join_type {
                JoinType::Inner => "inner",
                JoinType::Left => "left",
                JoinType::Right => "right",
            }
            .to_string();

            let on = (
                join_condition.left_column.clone(),
                join_condition.right_column.clone(),
            );

            let mut steps = vec![
                PlanStep::SeqScan {
                    table: left_table.clone(),
                },
                PlanStep::SeqScan {
                    table: right_table.clone(),
                },
            ];
            steps.push(match strategy {
                JoinStrategy::HashJoin => PlanStep::HashJoin {
                    left_table: left_table.clone(),
                    right_table: right_table.clone(),
                    on,
                    join_type: join_type_str,
                },
                JoinStrategy::NestedLoop => PlanStep::NestedLoopJoin {
                    left_table: left_table.clone(),
                    right_table: right_table.clone(),
                    on,
                    join_type: join_type_str,
                },
            });

            let summary = format_plan_tree(&steps, join_cost);
            Some(QueryPlan {
                steps,
                estimated_cost: join_cost,
                summary,
            })
        }
        Command::SelectWithGraphVector {
            target_table,
            graph_name,
            relationship,
            vector_collection,
            ..
        } => {
            let table = db.get_table(target_table).ok()?;
            let steps = vec![
                PlanStep::NestedVectorGraph {
                    target_table: target_table.clone(),
                    graph_name: graph_name.clone(),
                    relationship: relationship.clone(),
                    vector_collection: vector_collection.clone(),
                },
                PlanStep::PushDownFilter {
                    description: format!(
                        "HNSW top-k → adjacency({graph_name}.{relationship}) → PK lookup on {target_table}"
                    ),
                },
                PlanStep::Project {
                    columns: table
                        .schema
                        .columns
                        .iter()
                        .map(|c| c.name.clone())
                        .collect(),
                },
            ];
            let cost = 16 + 1; // HNSW candidates + adjacency/PK
            let summary = format_plan_tree(&steps, cost);
            Some(QueryPlan {
                steps,
                estimated_cost: cost,
                summary,
            })
        }
        _ => None,
    }
}

fn format_predicate(cond: &WhereCondition) -> String {
    format!("{} {} {}", cond.column, cond.operator, cond.value)
}

pub fn format_plan_tree(steps: &[PlanStep], cost: usize) -> String {
    let mut lines = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        let prefix = if i + 1 == steps.len() {
            "└── "
        } else if i == 0 {
            ""
        } else {
            "├── "
        };
        let line = match step {
            PlanStep::IndexScan { table, index, key } => {
                format!(
                    "{prefix}IndexScan({table}.{index} = {key}) (cost: {cost})"
                )
            }
            PlanStep::SeqScan { table } => {
                format!("{prefix}SeqScan({table})")
            }
            PlanStep::HashJoin {
                left_table,
                right_table,
                on,
                join_type,
            } => format!(
                "{prefix}HashJoin[{join_type}] {left_table} ⋈ {right_table} ON {} = {} (cost: {cost})",
                on.0, on.1
            ),
            PlanStep::NestedLoopJoin {
                left_table,
                right_table,
                on,
                join_type,
            } => format!(
                "{prefix}NestedLoopJoin[{join_type}] {left_table} ⋈ {right_table} ON {} = {} (cost: {cost})",
                on.0, on.1
            ),
            PlanStep::Filter { predicate } => format!("{prefix}Filter({predicate})"),
            PlanStep::Project { columns } => {
                format!("{prefix}Project([{}])", columns.join(", "))
            }
            PlanStep::NestedVectorGraph {
                target_table,
                graph_name,
                relationship,
                vector_collection,
            } => format!(
                "{prefix}NestedVectorGraph(vec={vector_collection} → graph={graph_name}.{relationship} → {target_table}) (cost: {cost})"
            ),
            PlanStep::PushDownFilter { description } => {
                format!("{prefix}PushDownFilter({description})")
            }
        };
        lines.push(line);
    }
    lines.join("\n")
}

pub fn explain_to_rows(plan: &QueryPlan) -> (Vec<String>, Vec<Vec<String>>) {
    let columns = vec![
        "step".to_string(),
        "detail".to_string(),
        "estimated_cost".to_string(),
    ];
    let mut rows = Vec::new();
    for (i, step) in plan.steps.iter().enumerate() {
        let (kind, detail) = match step {
            PlanStep::IndexScan { table, index, key } => (
                "IndexScan".to_string(),
                format!("{table}.{index} = {key}"),
            ),
            PlanStep::SeqScan { table } => ("SeqScan".to_string(), table.clone()),
            PlanStep::HashJoin {
                left_table,
                right_table,
                on,
                join_type,
            } => (
                "HashJoin".to_string(),
                format!("{join_type} {left_table} ⋈ {right_table} ON {} = {}", on.0, on.1),
            ),
            PlanStep::NestedLoopJoin {
                left_table,
                right_table,
                on,
                join_type,
            } => (
                "NestedLoopJoin".to_string(),
                format!("{join_type} {left_table} ⋈ {right_table} ON {} = {}", on.0, on.1),
            ),
            PlanStep::Filter { predicate } => ("Filter".to_string(), predicate.clone()),
            PlanStep::Project { columns } => ("Project".to_string(), columns.join(", ")),
            PlanStep::NestedVectorGraph {
                target_table,
                graph_name,
                relationship,
                vector_collection,
            } => (
                "NestedVectorGraph".to_string(),
                format!("{vector_collection} → {graph_name}.{relationship} → {target_table}"),
            ),
            PlanStep::PushDownFilter { description } => {
                ("PushDownFilter".to_string(), description.clone())
            }
        };
        let cost = if i == 0 {
            plan.estimated_cost.to_string()
        } else {
            String::new()
        };
        rows.push(vec![kind, detail, cost]);
    }
    rows.push(vec![
        "SUMMARY".to_string(),
        plan.summary.clone(),
        plan.estimated_cost.to_string(),
    ]);
    (columns, rows)
}
