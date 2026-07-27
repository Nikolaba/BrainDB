use chrono::{Datelike, Local, Timelike};

use crate::core::value::{parse_date_string, parse_datetime_string, DataType, Value};
use crate::parser::expr::{BinaryOp, Expression, Projection, SelectItem};
use crate::table::model::{Row, TableSchema};

pub fn cast_value(value: Value, target: &DataType) -> Value {
    match target {
        DataType::Int => match value {
            Value::Int(v) => Value::Int(v),
            Value::Float(v) => Value::Int(v as i32),
            Value::Varchar(s) | Value::Date(s) | Value::Datetime(s) => {
                s.trim().parse::<i32>().map(Value::Int).unwrap_or(Value::Null)
            }
            Value::Boolean(b) => Value::Int(if b { 1 } else { 0 }),
            _ => Value::Null,
        },
        DataType::Float => match value {
            Value::Float(v) => Value::Float(v),
            Value::Int(v) => Value::Float(v as f64),
            Value::Varchar(s) => s.trim().parse::<f64>().map(Value::Float).unwrap_or(Value::Null),
            _ => Value::Null,
        },
        DataType::Varchar(_) => match value {
            Value::Null => Value::Null,
            Value::Varchar(s) => Value::Varchar(s),
            Value::Int(v) => Value::Varchar(v.to_string()),
            Value::Float(v) => Value::Varchar(v.to_string()),
            Value::Boolean(v) => Value::Varchar(v.to_string()),
            Value::Date(s) | Value::Datetime(s) | Value::Image(s) => Value::Varchar(s),
            Value::Vector(v) => Value::Varchar(format!("{:?}", v)),
        },
        DataType::Boolean => match value {
            Value::Boolean(v) => Value::Boolean(v),
            Value::Int(v) => Value::Boolean(v != 0),
            Value::Varchar(s) => s.parse::<bool>().map(Value::Boolean).unwrap_or(Value::Null),
            _ => Value::Null,
        },
        DataType::Date => match value {
            Value::Date(s) => Value::Date(s),
            Value::Datetime(s) => parse_datetime_string(&s)
                .map(|dt| Value::Date(dt.date().format("%Y-%m-%d").to_string()))
                .unwrap_or(Value::Null),
            Value::Varchar(s) => Value::from_string(&s, &DataType::Date),
            _ => Value::Null,
        },
        DataType::Datetime => match value {
            Value::Datetime(s) => Value::Datetime(s),
            Value::Date(s) => parse_date_string(&s)
                .and_then(|d| d.and_hms_opt(0, 0, 0))
                .map(|dt| Value::Datetime(dt.format("%Y-%m-%d %H:%M:%S").to_string()))
                .unwrap_or(Value::Null),
            Value::Varchar(s) => Value::from_string(&s, &DataType::Datetime),
            _ => Value::Null,
        },
        DataType::Image => match value {
            Value::Image(s) | Value::Varchar(s) => Value::Image(s),
            _ => Value::Null,
        },
        DataType::Vector(_) => Value::Null,
    }
}

pub fn eval_function(name: &str, args: &[Value]) -> Value {
    // SQL.4 function registry: date parts, NOW, and basic string helpers.
    match name.to_ascii_uppercase().as_str() {
        "YEAR" => args
            .first()
            .and_then(|v| v.as_naive_date())
            .map(|d| Value::Int(d.year() as i32))
            .unwrap_or(Value::Null),
        "MONTH" => args
            .first()
            .and_then(|v| v.as_naive_date())
            .map(|d| Value::Int(d.month() as i32))
            .unwrap_or(Value::Null),
        "DAY" => args
            .first()
            .and_then(|v| v.as_naive_date())
            .map(|d| Value::Int(d.day() as i32))
            .unwrap_or(Value::Null),
        "HOUR" => args
            .first()
            .and_then(|v| v.as_naive_datetime())
            .map(|d| Value::Int(d.hour() as i32))
            .unwrap_or(Value::Null),
        "MINUTE" => args
            .first()
            .and_then(|v| v.as_naive_datetime())
            .map(|d| Value::Int(d.minute() as i32))
            .unwrap_or(Value::Null),
        "SECOND" => args
            .first()
            .and_then(|v| v.as_naive_datetime())
            .map(|d| Value::Int(d.second() as i32))
            .unwrap_or(Value::Null),
        "NOW" => {
            let now = Local::now().naive_local();
            Value::Datetime(now.format("%Y-%m-%d %H:%M:%S").to_string())
        }
        "LEN" | "LENGTH" => args
            .first()
            .and_then(|v| v.as_string())
            .map(|s| Value::Int(s.len() as i32))
            .unwrap_or(Value::Null),
        "UPPER" => args
            .first()
            .and_then(|v| v.as_string())
            .map(|s| Value::Varchar(s.to_uppercase()))
            .unwrap_or(Value::Null),
        "LOWER" => args
            .first()
            .and_then(|v| v.as_string())
            .map(|s| Value::Varchar(s.to_lowercase()))
            .unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

fn as_number(v: &Value) -> Option<f64> {
    match v {
        Value::Int(i) => Some(*i as f64),
        Value::Float(f) => Some(*f),
        Value::Varchar(s) => s.parse().ok(),
        _ => None,
    }
}

fn apply_binary(op: BinaryOp, left: Value, right: Value) -> Value {
    // SQL.5: arithmetic (+ - * /) with Null on divide-by-zero; + also concatenates strings.
    if matches!(op, BinaryOp::Add) {
        let left_num = as_number(&left);
        let right_num = as_number(&right);
        if left_num.is_none() || right_num.is_none() {
            if let (Some(a), Some(b)) = (left.as_string(), right.as_string()) {
                return Value::Varchar(format!("{a}{b}"));
            }
        }
    }

    let (Some(l), Some(r)) = (as_number(&left), as_number(&right)) else {
        return Value::Null;
    };
    let both_int = matches!(left, Value::Int(_)) && matches!(right, Value::Int(_));
    match op {
        BinaryOp::Add => {
            if both_int {
                Value::Int((l + r) as i32)
            } else {
                Value::Float(l + r)
            }
        }
        BinaryOp::Sub => {
            if both_int {
                Value::Int((l - r) as i32)
            } else {
                Value::Float(l - r)
            }
        }
        BinaryOp::Mul => {
            if both_int {
                Value::Int((l * r) as i32)
            } else {
                Value::Float(l * r)
            }
        }
        BinaryOp::Div => {
            if r == 0.0 {
                Value::Null
            } else if both_int && (l as i32) % (r as i32) == 0 {
                Value::Int((l / r) as i32)
            } else {
                Value::Float(l / r)
            }
        }
    }
}

pub fn eval_expression(expr: &Expression, row: &Row, schema: &TableSchema) -> Value {
    match expr {
        Expression::Literal(v) => v.clone(),
        Expression::Column(name) => {
            let idx = schema
                .columns
                .iter()
                .position(|c| c.name.eq_ignore_ascii_case(name));
            match idx.and_then(|i| row.values.get(i)) {
                Some(v) => v.clone(),
                None => Value::Null,
            }
        }
        Expression::Binary { op, left, right } => {
            let l = eval_expression(left, row, schema);
            let r = eval_expression(right, row, schema);
            apply_binary(*op, l, r)
        }
        Expression::Function { name, args } => {
            let vals: Vec<Value> = args
                .iter()
                .map(|a| eval_expression(a, row, schema))
                .collect();
            eval_function(name, &vals)
        }
        Expression::Cast { expr, target_type } => {
            let v = eval_expression(expr, row, schema);
            cast_value(v, target_type)
        }
    }
}

pub fn project_row(
    projection: &Projection,
    row: &Row,
    schema: &TableSchema,
) -> (Vec<String>, Vec<String>) {
    match projection {
        Projection::Star => {
            let cols = schema.columns.iter().map(|c| c.name.clone()).collect();
            let values = row.values.iter().map(|v| format!("{:?}", v)).collect();
            (cols, values)
        }
        Projection::Items(items) => {
            let cols: Vec<String> = items
                .iter()
                .enumerate()
                .map(|(i, item)| item.output_name(i))
                .collect();
            let values: Vec<String> = items
                .iter()
                .map(|item| format!("{:?}", eval_expression(&item.expr, row, schema)))
                .collect();
            (cols, values)
        }
    }
}

pub fn project_rows(
    projection: &Projection,
    rows: &[&Row],
    schema: &TableSchema,
) -> (Vec<String>, Vec<Vec<String>>) {
    if rows.is_empty() {
        let cols: Vec<String> = match projection {
            Projection::Star => schema.columns.iter().map(|c| c.name.clone()).collect(),
            Projection::Items(items) => items
                .iter()
                .enumerate()
                .map(|(i, item)| item.output_name(i))
                .collect(),
        };
        return (cols, Vec::new());
    }
    let mut out_rows = Vec::with_capacity(rows.len());
    let mut cols = None;
    for row in rows {
        let (c, v) = project_row(projection, row, schema);
        if cols.is_none() {
            cols = Some(c);
        }
        out_rows.push(v);
    }
    (cols.unwrap_or_default(), out_rows)
}