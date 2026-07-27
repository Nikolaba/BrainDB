use chrono::{NaiveDate, NaiveDateTime};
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

/// Date/Datetime stay ISO strings for stable bincode/JSON snapshots.
/// Parsed/validated via `chrono` helpers.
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
            DataType::Date => parse_date_string(normalized)
                .map(|d| Value::Date(d.format("%Y-%m-%d").to_string()))
                .unwrap_or(Value::Null),
            DataType::Datetime => parse_datetime_string(normalized)
                .map(|d| Value::Datetime(d.format("%Y-%m-%d %H:%M:%S").to_string()))
                .unwrap_or(Value::Null),
            DataType::Image => Value::Image(normalized.to_string()),
            _ => Value::Null,
        }
    }

    pub fn as_naive_date(&self) -> Option<NaiveDate> {
        match self {
            Value::Date(s) => parse_date_string(s),
            Value::Datetime(s) => parse_datetime_string(s).map(|dt| dt.date()),
            Value::Varchar(s) => parse_date_string(s).or_else(|| {
                parse_datetime_string(s).map(|dt| dt.date())
            }),
            _ => None,
        }
    }

    pub fn as_naive_datetime(&self) -> Option<NaiveDateTime> {
        match self {
            Value::Datetime(s) => parse_datetime_string(s),
            Value::Date(s) => parse_date_string(s).and_then(|d| d.and_hms_opt(0, 0, 0)),
            Value::Varchar(s) => parse_datetime_string(s).or_else(|| {
                parse_date_string(s).and_then(|d| d.and_hms_opt(0, 0, 0))
            }),
            _ => None,
        }
    }

    pub fn as_string(&self) -> Option<String> {
        match self {
            Value::Varchar(s) | Value::Date(s) | Value::Datetime(s) | Value::Image(s) => {
                Some(s.clone())
            }
            Value::Int(v) => Some(v.to_string()),
            Value::Float(v) => Some(v.to_string()),
            Value::Boolean(v) => Some(v.to_string()),
            Value::Null => None,
            Value::Vector(_) => None,
        }
    }

    pub fn compare(&self, op: &str, other: &Value) -> bool {
        // Prefer chronological compare for date-like values.
        if let (Some(a), Some(b)) = (self.as_naive_datetime(), other.as_naive_datetime()) {
            return match op {
                "=" => a == b,
                "!=" => a != b,
                ">" => a > b,
                "<" => a < b,
                ">=" => a >= b,
                "<=" => a <= b,
                _ => false,
            };
        }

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
            (Value::Int(a), Value::Float(b)) => {
                let a = *a as f64;
                match op {
                    "=" => (a - b).abs() < f64::EPSILON,
                    "!=" => (a - b).abs() >= f64::EPSILON,
                    ">" => a > *b,
                    "<" => a < *b,
                    ">=" => a >= *b,
                    "<=" => a <= *b,
                    _ => false,
                }
            }
            (Value::Float(a), Value::Int(b)) => {
                let b = *b as f64;
                match op {
                    "=" => (a - b).abs() < f64::EPSILON,
                    "!=" => (a - b).abs() >= f64::EPSILON,
                    ">" => *a > b,
                    "<" => *a < b,
                    ">=" => *a >= b,
                    "<=" => *a <= b,
                    _ => false,
                }
            }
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

pub fn parse_date_string(s: &str) -> Option<NaiveDate> {
    let s = s.trim();
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .ok()
        .or_else(|| NaiveDate::parse_from_str(s, "%Y/%m/%d").ok())
}

pub fn parse_datetime_string(s: &str) -> Option<NaiveDateTime> {
    let s = s.trim();
    const FMTS: &[&str] = &[
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%d %H:%M",
        "%Y/%m/%d %H:%M:%S",
    ];
    for fmt in FMTS {
        if let Ok(dt) = NaiveDateTime::parse_from_str(s, fmt) {
            return Some(dt);
        }
    }
    // Date-only → midnight
    parse_date_string(s).and_then(|d| d.and_hms_opt(0, 0, 0))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date_from_string_normalizes() {
        let v = Value::from_string("2024-06-15", &DataType::Date);
        assert_eq!(v, Value::Date("2024-06-15".into()));
        assert!(v.as_naive_date().is_some());
    }

    #[test]
    fn datetime_compare_across_types() {
        let a = Value::Datetime("2024-06-15 14:30:00".into());
        let b = Value::from_string("2024-01-01", &DataType::Date);
        assert!(a.compare(">", &b));
    }
}
