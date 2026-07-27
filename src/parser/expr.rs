use crate::core::value::{DataType, Value};

/// Projection list for SELECT.
#[derive(Debug, Clone)]
pub enum Projection {
    Star,
    Items(Vec<SelectItem>),
}

#[derive(Debug, Clone)]
pub struct SelectItem {
    pub expr: Expression,
    pub alias: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Expression {
    Literal(Value),
    Column(String),
    Binary {
        op: BinaryOp,
        left: Box<Expression>,
        right: Box<Expression>,
    },
    Function {
        name: String,
        args: Vec<Expression>,
    },
    Cast {
        expr: Box<Expression>,
        target_type: DataType,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
}

impl SelectItem {
    pub fn output_name(&self, index: usize) -> String {
        if let Some(alias) = &self.alias {
            return alias.clone();
        }
        match &self.expr {
            Expression::Column(name) => name.clone(),
            Expression::Function { name, .. } => name.clone(),
            Expression::Cast { .. } => format!("cast_{}", index + 1),
            _ => format!("expr_{}", index + 1),
        }
    }
}
