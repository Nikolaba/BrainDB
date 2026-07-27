use std::sync::LazyLock;

use crate::auth::model::DatabaseRole;
use crate::memory::{MemoryTaskContext, MemoryTaskFocus};
use regex::Regex;

use crate::core::value::DataType;
use crate::parser::ast::{Command, JoinCondition, JoinType, WhereCondition};
use crate::programmability::model::Parameter;
use crate::table::model::{Column, TableSchema};

static SELECT_JOIN_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^select(?:\s+top\s+(\d+))?\s+\*\s+from\s+([a-zA-Z0-9_.]+)\s+(inner|left|right)\s+join\s+([a-zA-Z0-9_.]+)\s+on\s+([a-zA-Z0-9_.]+)\s*=\s*([a-zA-Z0-9_.]+)(?:\s+where\s+(.+?))?(?:\s+limit\s+(\d+))?$").unwrap()
});
static SELECT_GRAPH_VECTOR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^select\s+\*\s+from\s+([a-zA-Z0-9_.]+)\s+where\s+graph\s+([a-zA-Z0-9_.]+)\.([a-zA-Z0-9_]+)\s+in\s*\(\s*find\s+vector\s+([a-zA-Z0-9_.]+)\s+similar\s+to\s+'([^']+)'\s*\)$").unwrap()
});
static SELECT_TABLE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^select(?:\s+top\s+(\d+))?\s+\*\s+from\s+([a-zA-Z0-9_.]+)(?:\s+where\s+(.+?))?(?:\s+limit\s+(\d+))?$").unwrap()
});
static SELECT_GRAPH_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^select\s+\*\s+from\s+graph\s+([a-zA-Z0-9_.]+)(?:\s+where\s+(.+))?$").unwrap()
});
static SELECT_VECTOR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^select\s+\*\s+from\s+vector\s+([a-zA-Z0-9_.]+)(?:\s+where\s+(.+))?$").unwrap()
});
static EXPLAIN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^explain\s+(.+)$").unwrap());

fn merge_top_limit(top: Option<&str>, limit: Option<&str>) -> Option<usize> {
    let top_n = top.and_then(|s| s.parse::<usize>().ok());
    let limit_n = limit.and_then(|s| s.parse::<usize>().ok());
    match (top_n, limit_n) {
        (Some(t), Some(l)) => Some(t.min(l)),
        (Some(t), None) => Some(t),
        (None, Some(l)) => Some(l),
        (None, None) => None,
    }
}

pub fn parse_command(input: &str) -> Command {
    let input = input.trim();

    if input.eq_ignore_ascii_case("exit") {
        return Command::Exit;
    }

    if input.eq_ignore_ascii_case("loadToStorage") {
        return Command::LoadToStorage;
    }

    if let Some(captures) = EXPLAIN_RE.captures(input) {
        let inner_sql = captures.get(1).unwrap().as_str().trim();
        let inner = parse_command(inner_sql);
        return Command::Explain {
            inner: Box::new(inner),
        };
    }

    let run_script_regex = Regex::new("(?i)^run\\s+['\"]([^'\"]+\\.bql)['\"]$").unwrap();
    if let Some(captures) = run_script_regex.captures(input) {
        let path = captures.get(1).unwrap().as_str().to_string();
        return Command::RunScript { path };
    }

    if input.eq_ignore_ascii_case("select * from sys.tables") {
        return Command::SysTables;
    }
    if input.eq_ignore_ascii_case("select * from sys.columns") {
        return Command::SysColumns;
    }
    if input.eq_ignore_ascii_case("select * from sys.graphs") {
        return Command::SysGraphs;
    }
    if input.eq_ignore_ascii_case("select * from sys.vectors") {
        return Command::SysVectors;
    }
    let sys_memory_accounts_regex = Regex::new(
        r"(?i)^select(?:\s+top\s+(\d+))?\s+\*\s+from\s+sys\.memory_accounts(?:\s+for\s+account\s+'?([a-zA-Z0-9_.:-]+)'?\s+focus\s+(company|visited))?$",
    )
    .unwrap();
    if let Some(captures) = sys_memory_accounts_regex.captures(input) {
        let top_k = captures
            .get(1)
            .and_then(|m| m.as_str().parse::<usize>().ok());
        let task_context = match (captures.get(2), captures.get(3)) {
            (Some(account_id), Some(focus)) => Some(MemoryTaskContext {
                account_id: account_id.as_str().to_string(),
                focus: parse_memory_task_focus(focus.as_str()).expect("validated task focus"),
            }),
            _ => None,
        };
        return Command::SysMemoryAccounts {
            top_k,
            task_context,
        };
    }
    if input.eq_ignore_ascii_case("select * from sys.databases") {
        return Command::SysDatabases;
    }
    if input.eq_ignore_ascii_case("select * from sys.files") {
        return Command::SysFiles;
    }

    // Fast path for SELECT — avoid compiling dozens of unrelated regexes per query.
    if input.len() >= 6 && input[..6].eq_ignore_ascii_case("select") {
        if let Some(cmd) = try_parse_select(input) {
            return cmd;
        }
    }

    let create_db_regex =
        Regex::new(r"(?i)^create\s+database\s+([a-zA-Z0-9_]+)(?:\s+at\s+'([^']+)')?$").unwrap();
    if let Some(captures) = create_db_regex.captures(input) {
        let name = captures.get(1).unwrap().as_str().to_string();
        let path = captures.get(2).map(|m| m.as_str().to_string());
        return Command::CreateDatabase { name, path };
    }

    let drop_db_regex = Regex::new(r"(?i)^drop\s+database\s+([a-zA-Z0-9_]+)$").unwrap();
    if let Some(captures) = drop_db_regex.captures(input) {
        let name = captures.get(1).unwrap().as_str().to_string();
        return Command::DropDatabase { name };
    }

    let use_db_regex = Regex::new(r"(?i)^use\s+(?:database\s+)?([a-zA-Z0-9_]+)$").unwrap();
    if let Some(captures) = use_db_regex.captures(input) {
        let name = captures.get(1).unwrap().as_str().to_string();
        return Command::UseDatabase { name };
    }

    let create_login_regex =
        Regex::new(r"(?i)^create\s+login\s+([a-zA-Z0-9_]+)\s+with\s+password\s+'([^']+)'$")
            .unwrap();
    if let Some(captures) = create_login_regex.captures(input) {
        let username = captures.get(1).unwrap().as_str().to_string();
        let password = captures.get(2).unwrap().as_str().to_string();
        return Command::CreateLogin { username, password };
    }

    let alter_login_api_regex =
        Regex::new(r"(?i)^alter\s+login\s+([a-zA-Z0-9_]+)\s+(enable|disable)\s+api$").unwrap();
    if let Some(captures) = alter_login_api_regex.captures(input) {
        let username = captures.get(1).unwrap().as_str().to_string();
        let enabled = captures
            .get(2)
            .map(|m| m.as_str().eq_ignore_ascii_case("enable"))
            .unwrap_or(false);
        return Command::AlterLoginApi { username, enabled };
    }

    let alter_login_tcp_regex =
        Regex::new(r"(?i)^alter\s+login\s+([a-zA-Z0-9_]+)\s+(enable|disable)\s+tcp$").unwrap();
    if let Some(captures) = alter_login_tcp_regex.captures(input) {
        let username = captures.get(1).unwrap().as_str().to_string();
        let enabled = captures
            .get(2)
            .map(|m| m.as_str().eq_ignore_ascii_case("enable"))
            .unwrap_or(false);
        return Command::AlterLoginTcp { username, enabled };
    }

    let grant_database_role_regex = Regex::new(
        r"(?i)^grant\s+(read|write|owner)\s+on\s+database\s+([a-zA-Z0-9_]+)\s+to\s+([a-zA-Z0-9_]+)$",
    )
    .unwrap();
    if let Some(captures) = grant_database_role_regex.captures(input) {
        let role = match captures
            .get(1)
            .map(|m| m.as_str().to_lowercase())
            .unwrap_or_default()
            .as_str()
        {
            "read" => DatabaseRole::Read,
            "write" => DatabaseRole::Write,
            "owner" => DatabaseRole::Owner,
            _ => DatabaseRole::Read,
        };
        let database = captures.get(2).unwrap().as_str().to_string();
        let username = captures.get(3).unwrap().as_str().to_string();
        return Command::GrantDatabaseRole {
            username,
            database,
            role,
        };
    }

    let insert_regex = Regex::new(
        r"(?i)^insert\s+into\s+([a-zA-Z0-9_.]+)\s+(?:values\s*)?\((.+)\)(?:\s+add\s+vector)?$",
    )
    .unwrap();
    if let Some(captures) = insert_regex.captures(input) {
        let table_name = captures.get(1).unwrap().as_str().to_string();
        let values_str = captures.get(2).unwrap().as_str();
        let add_vector = input.to_lowercase().contains("add vector");

        let mut values = Vec::new();
        let mut current_value = String::new();
        let mut in_quotes = false;
        let mut chars = values_str.chars().peekable();

        while let Some(ch) = chars.next() {
            match ch {
                '\'' => in_quotes = !in_quotes,
                ',' if !in_quotes => {
                    values.push(current_value.trim().to_string());
                    current_value.clear();
                }
                _ => current_value.push(ch),
            }
        }

        if !current_value.trim().is_empty() {
            values.push(current_value.trim().to_string());
        }

        return Command::InsertInto {
            table_name,
            values,
            add_vector,
        };
    }

    let insert_graph_regex = Regex::new(r"(?i)^insert\s+into\s+graph\s+([a-zA-Z0-9_.]+)\s*\(\s*([a-zA-Z0-9_.]+)\s*,\s*([^,]+)\s*,\s*'([^']+)'\s*,\s*([a-zA-Z0-9_.]+)\s*,\s*([^)]+)\s*\)$").unwrap();
    if let Some(captures) = insert_graph_regex.captures(input) {
        let graph_name = captures.get(1).unwrap().as_str().to_string();
        let from_table = captures.get(2).unwrap().as_str().to_string();
        let from_id = captures.get(3).unwrap().as_str().trim().to_string();
        let relationship = captures.get(4).unwrap().as_str().to_string();
        let to_table = captures.get(5).unwrap().as_str().to_string();
        let to_id = captures.get(6).unwrap().as_str().trim().to_string();

        return Command::InsertEdge {
            graph_name,
            from_table,
            from_id,
            relationship,
            to_table,
            to_id,
        };
    }

    let insert_vector_regex = Regex::new(r"(?i)^insert\s+into\s+vector\s+([a-zA-Z0-9_.]+)\s*\(\s*([^,]+)\s*,\s*([^,]+)\s*,\s*\[([^\]]+)\]\s*\)$").unwrap();
    if let Some(captures) = insert_vector_regex.captures(input) {
        let collection_name = captures.get(1).unwrap().as_str().to_string();
        let table_ref_str = captures.get(2).unwrap().as_str().trim();
        let row_id_str = captures.get(3).unwrap().as_str().trim();
        let vector_str = captures.get(4).unwrap().as_str();

        let table_ref = if table_ref_str.eq_ignore_ascii_case("null") {
            None
        } else {
            Some(table_ref_str.to_string())
        };

        let row_id = if row_id_str.eq_ignore_ascii_case("null") {
            None
        } else {
            Some(row_id_str.to_string())
        };

        let vector: Vec<f32> = vector_str
            .split(',')
            .filter_map(|s| s.trim().parse::<f32>().ok())
            .collect();

        return Command::InsertVector {
            collection_name,
            table_ref,
            row_id,
            vector,
        };
    }

    let create_table_regex =
        Regex::new(r"(?i)^create\s+table\s+([a-zA-Z0-9_.]+)\s*\((.+)\)$").unwrap();
    if let Some(captures) = create_table_regex.captures(input) {
        let name = captures.get(1).unwrap().as_str().to_string();
        let columns_part = captures.get(2).unwrap().as_str();
        let columns = parse_columns(columns_part);
        let schema = TableSchema {
            name: name.clone(),
            columns,
        };
        return Command::CreateTable { name, schema };
    }

    let drop_table_regex = Regex::new(r"(?i)^drop\s+table\s+([a-zA-Z0-9_.]+)$").unwrap();
    if let Some(captures) = drop_table_regex.captures(input) {
        let name = captures.get(1).unwrap().as_str().to_string();
        return Command::DropTable { name };
    }

    let truncate_table_regex = Regex::new(r"(?i)^truncate\s+table\s+([a-zA-Z0-9_.]+)$").unwrap();
    if let Some(captures) = truncate_table_regex.captures(input) {
        let name = captures.get(1).unwrap().as_str().to_string();
        return Command::TruncateTable { name };
    }

    let delete_from_regex =
        Regex::new(r"(?i)^delete\s+from\s+([a-zA-Z0-9_.]+)(?:\s+where\s+(.+))?$").unwrap();
    if let Some(captures) = delete_from_regex.captures(input) {
        let table_name = captures.get(1).unwrap().as_str().to_string();
        let where_clause = captures.get(2).map(|m| parse_where_clause(m.as_str()));
        return Command::DeleteFrom {
            table_name,
            where_clause,
        };
    }

    let join_regex = Regex::new(r"(?i)^select(?:\s+top\s+(\d+))?\s+\*\s+from\s+([a-zA-Z0-9_.]+)\s+(inner|left|right)\s+join\s+([a-zA-Z0-9_.]+)\s+on\s+([a-zA-Z0-9_.]+)\s*=\s*([a-zA-Z0-9_.]+)(?:\s+where\s+(.+?))?(?:\s+limit\s+(\d+))?$").unwrap();
    if let Some(captures) = join_regex.captures(input) {
        let limit = merge_top_limit(
            captures.get(1).map(|m| m.as_str()),
            captures.get(8).map(|m| m.as_str()),
        );
        let left_table = captures.get(2).unwrap().as_str().to_string();
        let join_type_str = captures.get(3).unwrap().as_str().to_lowercase();
        let right_table = captures.get(4).unwrap().as_str().to_string();
        let left_column = captures.get(5).unwrap().as_str().to_string();
        let right_column = captures.get(6).unwrap().as_str().to_string();
        let where_str = captures.get(7).map(|m| m.as_str());

        let join_type = match join_type_str.as_str() {
            "inner" => JoinType::Inner,
            "left" => JoinType::Left,
            "right" => JoinType::Right,
            _ => JoinType::Inner,
        };

        let join_condition = JoinCondition {
            left_column,
            right_column,
        };
        let where_clause = where_str.map(parse_where_clause);

        return Command::SelectJoin {
            left_table,
            right_table,
            join_type,
            join_condition,
            where_clause,
            limit,
        };
    }

    let create_graph_regex = Regex::new(r"(?i)^create\s+graph\s+edge\s+([a-zA-Z0-9_.]+)$").unwrap();
    if let Some(captures) = create_graph_regex.captures(input) {
        let name = captures.get(1).unwrap().as_str().to_string();
        return Command::CreateGraphEdge { name };
    }

    let create_vector_regex = Regex::new(r"(?i)^create\s+vector\s+([a-zA-Z0-9_.]+)$").unwrap();
    if let Some(captures) = create_vector_regex.captures(input) {
        let name = captures.get(1).unwrap().as_str().to_string();
        return Command::CreateVector { name };
    }

    let select_graph_vector_regex = Regex::new(r"(?i)^select\s+\*\s+from\s+([a-zA-Z0-9_.]+)\s+where\s+graph\s+([a-zA-Z0-9_.]+)\.([a-zA-Z0-9_]+)\s+in\s*\(\s*find\s+vector\s+([a-zA-Z0-9_.]+)\s+similar\s+to\s+'([^']+)'\s*\)$").unwrap();
    if let Some(captures) = select_graph_vector_regex.captures(input) {
        let target_table = captures.get(1).unwrap().as_str().to_string();
        let graph_name = captures.get(2).unwrap().as_str().to_string();
        let relationship = captures.get(3).unwrap().as_str().to_string();
        let vector_collection = captures.get(4).unwrap().as_str().to_string();
        let image_path = captures.get(5).unwrap().as_str().to_string();

        return Command::SelectWithGraphVector {
            target_table,
            graph_name,
            relationship,
            vector_collection,
            image_path,
        };
    }

    let select_table_regex =
        Regex::new(r"(?i)^select(?:\s+top\s+(\d+))?\s+\*\s+from\s+([a-zA-Z0-9_.]+)(?:\s+where\s+(.+?))?(?:\s+limit\s+(\d+))?$").unwrap();
    if let Some(captures) = select_table_regex.captures(input) {
        let limit = merge_top_limit(
            captures.get(1).map(|m| m.as_str()),
            captures.get(4).map(|m| m.as_str()),
        );
        let name = captures.get(2).unwrap().as_str().to_string();
        let where_clause = captures.get(3).map(|m| parse_where_clause(m.as_str()));
        return Command::SelectTable {
            name,
            where_clause,
            limit,
            projection: crate::parser::expr::Projection::Star,
        };
    }

    let select_graph_regex =
        Regex::new(r"(?i)^select\s+\*\s+from\s+graph\s+([a-zA-Z0-9_.]+)(?:\s+where\s+(.+))?$")
            .unwrap();
    if let Some(captures) = select_graph_regex.captures(input) {
        let name = captures.get(1).unwrap().as_str().to_string();
        let where_clause = captures.get(2).map(|m| parse_where_clause(m.as_str()));
        return Command::SelectGraph { name, where_clause };
    }

    let select_vector_regex =
        Regex::new(r"(?i)^select\s+\*\s+from\s+vector\s+([a-zA-Z0-9_.]+)(?:\s+where\s+(.+))?$")
            .unwrap();
    if let Some(captures) = select_vector_regex.captures(input) {
        let name = captures.get(1).unwrap().as_str().to_string();
        let where_clause = captures.get(2).map(|m| parse_where_clause(m.as_str()));
        return Command::SelectVector { name, where_clause };
    }

    let find_vector_regex =
        Regex::new(r"(?i)^find\s+vector\s+([a-zA-Z0-9_.]+)\s+similar\s+to\s+'([^']+)'$").unwrap();
    if let Some(captures) = find_vector_regex.captures(input) {
        let collection_name = captures.get(1).unwrap().as_str().to_string();
        let image_path = captures.get(2).unwrap().as_str().to_string();
        return Command::FindVector {
            collection_name,
            image_path,
        };
    }

    let create_proc_regex = Regex::new(
        r"(?is)^create\s+procedure\s+([a-zA-Z0-9_.]+)\s*\((.*?)\)\s+as\s+begin\s+(.+)\s+end$",
    )
    .unwrap();
    if let Some(captures) = create_proc_regex.captures(input) {
        let name = captures.get(1).unwrap().as_str().to_string();
        let params_str = captures.get(2).unwrap().as_str();
        let body = captures.get(3).unwrap().as_str().trim().to_string();
        let parameters = parse_parameters(params_str);
        return Command::CreateProcedure {
            name,
            parameters,
            body,
        };
    }

    let create_func_regex =
        Regex::new(r"(?is)^create\s+function\s+([a-zA-Z0-9_.]+)\s*\((.*?)\)\s+returns\s+([a-zA-Z0-9_()]+)\s+as\s+begin\s+(.+)\s+end$")
            .unwrap();
    if let Some(captures) = create_func_regex.captures(input) {
        let name = captures.get(1).unwrap().as_str().to_string();
        let params_str = captures.get(2).unwrap().as_str();
        let return_type_str = captures.get(3).unwrap().as_str();
        let body = captures.get(4).unwrap().as_str().trim().to_string();
        let parameters = parse_parameters(params_str);
        let return_type = parse_data_type(return_type_str);
        return Command::CreateFunction {
            name,
            parameters,
            return_type,
            body,
        };
    }

    let call_regex =
        Regex::new(r"(?i)^(?:call|exec)\s+([a-zA-Z0-9_.]+)(?:\s*\((.*?)\)|\s+(.*))?$").unwrap();
    if let Some(captures) = call_regex.captures(input) {
        let name = captures.get(1).unwrap().as_str().to_string();
        let args_str = captures
            .get(2)
            .map(|m| m.as_str())
            .unwrap_or_else(|| captures.get(3).map(|m| m.as_str()).unwrap_or(""));

        let mut arguments = Vec::new();
        let mut current_value = String::new();
        let mut in_quotes = false;
        let mut chars = args_str.chars().peekable();

        while let Some(ch) = chars.next() {
            match ch {
                '\'' => {
                    in_quotes = !in_quotes;
                    current_value.push(ch);
                }
                ',' if !in_quotes => {
                    arguments.push(current_value.trim().to_string());
                    current_value.clear();
                }
                _ => current_value.push(ch),
            }
        }
        if !current_value.trim().is_empty() {
            arguments.push(current_value.trim().to_string());
        }

        return Command::CallProcedure { name, arguments };
    }

    Command::Unknown(input.to_string())
}

fn parse_memory_task_focus(value: &str) -> Option<MemoryTaskFocus> {
    match value.to_ascii_lowercase().as_str() {
        "company" => Some(MemoryTaskFocus::Company),
        "visited" => Some(MemoryTaskFocus::Visited),
        _ => None,
    }
}

pub fn parse_where_clause(where_str: &str) -> WhereCondition {
    let operators = vec!["!=", ">=", "<=", "=", ">", "<"];

    for op in operators {
        if let Some(pos) = where_str.find(op) {
            let column = where_str[..pos].trim().to_string();
            let value = where_str[pos + op.len()..].trim().to_string();
            return WhereCondition {
                column,
                operator: op.to_string(),
                value,
            };
        }
    }

    WhereCondition {
        column: where_str.to_string(),
        operator: "=".to_string(),
        value: "true".to_string(),
    }
}

fn parse_columns(columns_str: &str) -> Vec<Column> {
    let mut columns = Vec::new();
    for col_def in columns_str.split(',') {
        let col_def = col_def.trim();
        let parts: Vec<&str> = col_def.split_whitespace().collect();
        if parts.len() >= 2 {
            let col_name = parts[0].to_string();
            let type_str = parts[1..].join(" ");
            let data_type = parse_data_type(&type_str);
            columns.push(Column {
                name: col_name,
                data_type,
                is_primary_key: false,
            });
        }
    }
    columns
}

fn parse_parameters(params_str: &str) -> Vec<Parameter> {
    let mut params = Vec::new();
    if params_str.trim().is_empty() {
        return params;
    }
    for param_def in params_str.split(',') {
        let param_def = param_def.trim();
        let parts: Vec<&str> = param_def.split_whitespace().collect();
        if parts.len() >= 2 {
            let name = parts[0].to_string();
            let type_str = parts[1..].join(" ");
            let data_type = parse_data_type(&type_str);
            params.push(Parameter { name, data_type });
        }
    }
    params
}

pub fn parse_data_type(type_str: &str) -> DataType {
    let type_str = type_str.to_lowercase();
    if type_str.starts_with("int") {
        DataType::Int
    } else if type_str.starts_with("nvarchar") {
        let re = Regex::new(r"nvarchar\((\d+)\)").unwrap();
        if let Some(caps) = re.captures(&type_str) {
            let len = caps.get(1).unwrap().as_str().parse().unwrap_or(50);
            DataType::Varchar(len)
        } else {
            DataType::Varchar(50)
        }
    } else if type_str.starts_with("float") || type_str.starts_with("decimal") {
        DataType::Float
    } else if type_str.starts_with("bool") || type_str.starts_with("bit") {
        DataType::Boolean
    } else if type_str.starts_with("datetime") {
        DataType::Datetime
    } else if type_str.starts_with("date") {
        DataType::Date
    } else if type_str.starts_with("image") {
        DataType::Image
    } else {
        DataType::Varchar(255)
    }
}

fn try_parse_select(input: &str) -> Option<Command> {
    if let Some(captures) = SELECT_JOIN_RE.captures(input) {
        let limit = merge_top_limit(
            captures.get(1).map(|m| m.as_str()),
            captures.get(8).map(|m| m.as_str()),
        );
        let left_table = captures.get(2).unwrap().as_str().to_string();
        let join_type_str = captures.get(3).unwrap().as_str().to_lowercase();
        let right_table = captures.get(4).unwrap().as_str().to_string();
        let left_column = captures.get(5).unwrap().as_str().to_string();
        let right_column = captures.get(6).unwrap().as_str().to_string();
        let where_str = captures.get(7).map(|m| m.as_str());

        let join_type = match join_type_str.as_str() {
            "inner" => JoinType::Inner,
            "left" => JoinType::Left,
            "right" => JoinType::Right,
            _ => JoinType::Inner,
        };

        return Some(Command::SelectJoin {
            left_table,
            right_table,
            join_type,
            join_condition: JoinCondition {
                left_column,
                right_column,
            },
            where_clause: where_str.map(parse_where_clause),
            limit,
        });
    }

    if let Some(captures) = SELECT_GRAPH_VECTOR_RE.captures(input) {
        return Some(Command::SelectWithGraphVector {
            target_table: captures.get(1).unwrap().as_str().to_string(),
            graph_name: captures.get(2).unwrap().as_str().to_string(),
            relationship: captures.get(3).unwrap().as_str().to_string(),
            vector_collection: captures.get(4).unwrap().as_str().to_string(),
            image_path: captures.get(5).unwrap().as_str().to_string(),
        });
    }

    if let Some(captures) = SELECT_GRAPH_RE.captures(input) {
        return Some(Command::SelectGraph {
            name: captures.get(1).unwrap().as_str().to_string(),
            where_clause: captures.get(2).map(|m| parse_where_clause(m.as_str())),
        });
    }

    if let Some(captures) = SELECT_VECTOR_RE.captures(input) {
        return Some(Command::SelectVector {
            name: captures.get(1).unwrap().as_str().to_string(),
            where_clause: captures.get(2).map(|m| parse_where_clause(m.as_str())),
        });
    }

    // Projection-aware SELECT (TOP/LIMIT, *, CAST, arithmetic, functions).
    if let Some((projection, name, where_clause, limit)) =
        crate::parser::expr_parse::try_parse_select_with_projection(input)
    {
        return Some(Command::SelectTable {
            name,
            where_clause,
            limit,
            projection,
        });
    }

    if let Some(captures) = SELECT_TABLE_RE.captures(input) {
        let limit = merge_top_limit(
            captures.get(1).map(|m| m.as_str()),
            captures.get(4).map(|m| m.as_str()),
        );
        return Some(Command::SelectTable {
            name: captures.get(2).unwrap().as_str().to_string(),
            where_clause: captures.get(3).map(|m| parse_where_clause(m.as_str())),
            limit,
            projection: crate::parser::expr::Projection::Star,
        });
    }

    None
}
