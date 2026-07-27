use serde::{Deserialize, Serialize};

use crate::auth::model::DatabaseRole;
use crate::core::value::DataType;
use crate::memory::MemoryTaskContext;
use crate::parser::expr::Projection;
use crate::programmability::model::Parameter;
use crate::table::model::TableSchema;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WhereCondition {
    pub column: String,
    pub operator: String,
    pub value: String,
}

#[derive(Debug, Clone)]
pub enum JoinType {
    Inner,
    Left,
    Right,
}

#[derive(Debug, Clone)]
pub struct JoinCondition {
    pub left_column: String,
    pub right_column: String,
}

pub enum Command {
    CreateTable {
        name: String,
        schema: TableSchema,
    },
    DropTable {
        name: String,
    },
    TruncateTable {
        name: String,
    },
    DeleteFrom {
        table_name: String,
        where_clause: Option<WhereCondition>,
    },
    CreateGraphEdge {
        name: String,
    },
    CreateVector {
        name: String,
    },
    CreateProcedure {
        name: String,
        parameters: Vec<Parameter>,
        body: String,
    },
    CreateFunction {
        name: String,
        parameters: Vec<Parameter>,
        return_type: DataType,
        body: String,
    },
    CallProcedure {
        name: String,
        arguments: Vec<String>,
    },
    CreateDatabase {
        name: String,
        path: Option<String>,
    },
    DropDatabase {
        name: String,
    },
    UseDatabase {
        name: String,
    },
    CreateLogin {
        username: String,
        password: String,
    },
    AlterLoginApi {
        username: String,
        enabled: bool,
    },
    AlterLoginTcp {
        username: String,
        enabled: bool,
    },
    GrantDatabaseRole {
        username: String,
        database: String,
        role: DatabaseRole,
    },
    InsertInto {
        table_name: String,
        values: Vec<String>,
        add_vector: bool,
    },
    InsertEdge {
        graph_name: String,
        from_table: String,
        from_id: String,
        relationship: String,
        to_table: String,
        to_id: String,
    },
    InsertVector {
        collection_name: String,
        table_ref: Option<String>,
        row_id: Option<String>,
        vector: Vec<f32>,
    },
    SelectTable {
        name: String,
        where_clause: Option<WhereCondition>,
        /// `SELECT TOP n` / `LIMIT n`
        limit: Option<usize>,
        projection: Projection,
    },
    SelectJoin {
        left_table: String,
        right_table: String,
        join_type: JoinType,
        join_condition: JoinCondition,
        where_clause: Option<WhereCondition>,
        limit: Option<usize>,
    },
    SelectGraph {
        name: String,
        where_clause: Option<WhereCondition>,
    },
    SelectGraphEdges {
        graph_name: String,
        where_clause: Option<WhereCondition>,
    },
    SelectVector {
        name: String,
        where_clause: Option<WhereCondition>,
    },
    SelectWithGraphVector {
        target_table: String,
        graph_name: String,
        relationship: String,
        vector_collection: String,
        image_path: String,
    },
    FindVector {
        collection_name: String,
        image_path: String,
    },
    Explain {
        inner: Box<Command>,
    },
    SysTables,
    SysColumns,
    SysGraphs,
    SysVectors,
    SysMemoryAccounts {
        top_k: Option<usize>,
        task_context: Option<MemoryTaskContext>,
    },
    SysDatabases,
    SysFiles,
    LoadToStorage,
    RunScript {
        path: String,
    },
    Unknown(String),
    Exit,
}
