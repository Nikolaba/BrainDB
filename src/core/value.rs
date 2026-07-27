use serde::{Deserialize, Serialize};
use std::hash::{Hash, Hasher};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum DataType {
    Int,
    Float,
    Varchar(usize),
    Boolean,
    Date,
    Datetime,
    Vector(usize),
    Image,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum Value {
    Int(i32),
    Float(f64),
    Varchar(String),
    Boolean(bool),
    Date(String),
    Datetime(String),
    Vector(Vec<f32>),
    Image(String),
    Null,
}

impl Eq for Value {}

impl Hash for Value {
    fn hash<H: Hasher>(&self, state: &mut H) {
        std::mem::discriminant(self).hash(state);
        match self {
            Value::Int(v) => v.hash(state),
            Value::Float(v) => v.to_bits().hash(state),
            Value::Varchar(v) => v.hash(state),
            Value::Boolean(v) => v.hash(state),
            Value::Date(v) => v.hash(state),
            Value::Datetime(v) => v.hash(state),
            Value::Vector(v) => {
                for f in v {
                    f.to_bits().hash(state);
                }
            }
            Value::Image(v) => v.hash(state),
            Value::Null => {}
        }
    }
}

impl Value {
    pub fn from_string(s: &str, data_type: &DataType) -> Self {
        let normalized = strip_wrapping_quotes(s.trim());
        match data_type {
            DataType::Int => normalized
                .parse::<i32>()
                .map(Value::Int)
                .unwrap_or(Value::Null),
            DataType::Float => normalized
                .parse::<f64>()
                .map(Value::Float)
                .unwrap_or(Value::Null),
            DataType::Varchar(_) => Value::Varchar(normalized.to_string()),
            DataType::Boolean => normalized
                .parse::<bool>()
                .map(Value::Boolean)
                .unwrap_or(Value::Null),
            DataType::Date => Value::Date(normalized.to_string()),
            DataType::Datetime => Value::Datetime(normalized.to_string()),
            DataType::Image => Value::Image(normalized.to_string()),
            _ => Value::Null,
        }
    }

    pub fn compare(&self, op: &str, other: &Value) -> bool {
        match (self, other) {
            (Value::Int(a), Value::Int(b)) => match op {
                "=" => a == b,
                "!=" => a != b,
                ">" => a > b,
                "<" => a < b,
                ">=" => a >= b,
                "<=" => a <= b,
                _ => false,
            },
            (Value::Float(a), Value::Float(b)) => match op {
                "=" => (a - b).abs() < f64::EPSILON,
                "!=" => (a - b).abs() >= f64::EPSILON,
                ">" => a > b,
                "<" => a < b,
                ">=" => a >= b,
                "<=" => a <= b,
                _ => false,
            },
            (Value::Varchar(a), Value::Varchar(b)) => match op {
                "=" => a == b,
                "!=" => a != b,
                _ => false,
            },
            (Value::Date(a), Value::Date(b)) => match op {
                "=" => a == b,
                "!=" => a != b,
                ">" => a > b,
                "<" => a < b,
                ">=" => a >= b,
                "<=" => a <= b,
                _ => false,
            },
            (Value::Datetime(a), Value::Datetime(b)) => match op {
                "=" => a == b,
                "!=" => a != b,
                ">" => a > b,
                "<" => a < b,
                ">=" => a >= b,
                "<=" => a <= b,
                _ => false,
            },
            (Value::Boolean(a), Value::Boolean(b)) => match op {
                "=" => a == b,
                "!=" => a != b,
                _ => false,
            },
            _ => false,
        }
    }
}

fn strip_wrapping_quotes(value: &str) -> &str {
    let bytes = value.as_bytes();
    if bytes.len() >= 2 {
        let first = bytes[0];
        let last = bytes[bytes.len() - 1];
        if (first == b'\'' && last == b'\'') || (first == b'"' && last == b'"') {
            return &value[1..value.len() - 1];
        }
    }

    value
}
