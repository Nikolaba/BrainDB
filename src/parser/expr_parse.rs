//! Small expression / SELECT-list parser (CAST, functions, arithmetic).

use crate::core::value::{DataType, Value};
use crate::parser::expr::{BinaryOp, Expression, Projection, SelectItem};
use crate::parser::parse::{parse_data_type, parse_where_clause};

#[derive(Debug)]
struct Parser<'a> {
    input: &'a str,
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(input: &'a str) -> Self {
        Self { input, pos: 0 }
    }

    fn remaining(&self) -> &'a str {
        &self.input[self.pos..]
    }

    fn peek(&self) -> Option<char> {
        self.remaining().chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let mut iter = self.remaining().char_indices();
        let (_, ch) = iter.next()?;
        let next = iter.next().map(|(i, _)| i).unwrap_or(self.remaining().len());
        self.pos += next;
        Some(ch)
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(c) if c.is_whitespace()) {
            self.bump();
        }
    }

    fn eat_ident(&mut self) -> Option<&'a str> {
        self.skip_ws();
        let start = self.pos;
        let mut chars = self.remaining().chars();
        let first = chars.next()?;
        if !(first.is_ascii_alphabetic() || first == '_') {
            return None;
        }
        let mut len = first.len_utf8();
        for ch in chars {
            if ch.is_ascii_alphanumeric() || ch == '_' || ch == '.' {
                len += ch.len_utf8();
            } else {
                break;
            }
        }
        self.pos += len;
        Some(&self.input[start..self.pos])
    }

    fn expect_ident(&mut self, want: &str) -> bool {
        let start = self.pos;
        if let Some(id) = self.eat_ident() {
            if id.eq_ignore_ascii_case(want) {
                return true;
            }
        }
        self.pos = start;
        false
    }

    fn eat_number(&mut self) -> Option<Value> {
        self.skip_ws();
        let start = self.pos;
        let rem = self.remaining();
        let mut end = 0;
        let bytes = rem.as_bytes();
        if end < bytes.len() && (bytes[end] == b'+' || bytes[end] == b'-') {
            end += 1;
        }
        let num_start = end;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        if end == num_start {
            return None;
        }
        let mut is_float = false;
        if end < bytes.len() && bytes[end] == b'.' {
            is_float = true;
            end += 1;
            let frac_start = end;
            while end < bytes.len() && bytes[end].is_ascii_digit() {
                end += 1;
            }
            if end == frac_start {
                return None;
            }
        }
        self.pos += end;
        let text = &self.input[start..self.pos];
        if is_float {
            text.parse::<f64>().ok().map(Value::Float)
        } else {
            text.parse::<i32>().ok().map(Value::Int)
        }
    }

    fn eat_string(&mut self) -> Option<String> {
        self.skip_ws();
        if self.peek() != Some('\'') {
            return None;
        }
        self.bump();
        let start = self.pos;
        while let Some(ch) = self.peek() {
            if ch == '\'' {
                let s = self.input[start..self.pos].to_string();
                self.bump();
                return Some(s);
            }
            self.bump();
        }
        None
    }

    fn parse_primary(&mut self) -> Option<Expression> {
        self.skip_ws();
        if self.expect_ident("cast") {
            self.skip_ws();
            if self.peek() != Some('(') {
                return None;
            }
            self.bump();
            let expr = self.parse_expr()?;
            self.skip_ws();
            if !self.expect_ident("as") {
                return None;
            }
            self.skip_ws();
            let type_start = self.pos;
            // type token: int | float | bool | date | datetime | nvarchar(N)
            let type_name = self.eat_ident()?.to_string();
            let mut type_text = type_name;
            self.skip_ws();
            if self.peek() == Some('(') {
                let mut depth = 0;
                while let Some(ch) = self.peek() {
                    type_text.push(ch);
                    self.bump();
                    if ch == '(' {
                        depth += 1;
                    } else if ch == ')' {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                }
            }
            let _ = type_start;
            let target_type = parse_data_type(&type_text);
            self.skip_ws();
            if self.peek() != Some(')') {
                return None;
            }
            self.bump();
            return Some(Expression::Cast {
                expr: Box::new(expr),
                target_type,
            });
        }

        if let Some(s) = self.eat_string() {
            // Prefer date-looking strings as Varchar; CAST will convert.
            return Some(Expression::Literal(Value::Varchar(s)));
        }
        if let Some(n) = self.eat_number() {
            return Some(Expression::Literal(n));
        }

        if self.peek() == Some('(') {
            self.bump();
            let inner = self.parse_expr()?;
            self.skip_ws();
            if self.peek() != Some(')') {
                return None;
            }
            self.bump();
            return Some(inner);
        }

        let ident = self.eat_ident()?;
        self.skip_ws();
        if self.peek() == Some('(') {
            // function call
            self.bump();
            let mut args = Vec::new();
            self.skip_ws();
            if self.peek() != Some(')') {
                loop {
                    args.push(self.parse_expr()?);
                    self.skip_ws();
                    match self.peek() {
                        Some(',') => {
                            self.bump();
                        }
                        Some(')') => break,
                        _ => return None,
                    }
                }
            }
            self.bump(); // )
            return Some(Expression::Function {
                name: ident.to_string(),
                args,
            });
        }

        if ident.eq_ignore_ascii_case("true") {
            return Some(Expression::Literal(Value::Boolean(true)));
        }
        if ident.eq_ignore_ascii_case("false") {
            return Some(Expression::Literal(Value::Boolean(false)));
        }
        if ident.eq_ignore_ascii_case("null") {
            return Some(Expression::Literal(Value::Null));
        }

        Some(Expression::Column(ident.to_string()))
    }

    fn parse_term(&mut self) -> Option<Expression> {
        let mut left = self.parse_primary()?;
        loop {
            self.skip_ws();
            let op = match self.peek() {
                Some('*') => BinaryOp::Mul,
                Some('/') => BinaryOp::Div,
                _ => break,
            };
            self.bump();
            let right = self.parse_primary()?;
            left = Expression::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Some(left)
    }

    fn parse_expr(&mut self) -> Option<Expression> {
        let mut left = self.parse_term()?;
        loop {
            self.skip_ws();
            let op = match self.peek() {
                Some('+') => BinaryOp::Add,
                Some('-') => BinaryOp::Sub,
                _ => break,
            };
            self.bump();
            let right = self.parse_term()?;
            left = Expression::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        Some(left)
    }

    fn parse_select_item(&mut self) -> Option<SelectItem> {
        let expr = self.parse_expr()?;
        self.skip_ws();
        let alias = if self.expect_ident("as") {
            self.eat_ident().map(|s| s.to_string())
        } else if let Some(id) = {
            // optional bare alias (not a keyword)
            let start = self.pos;
            let id = self.eat_ident();
            match id {
                Some(name)
                    if !name.eq_ignore_ascii_case("from")
                        && !name.eq_ignore_ascii_case("where")
                        && !name.eq_ignore_ascii_case("limit") =>
                {
                    Some(name.to_string())
                }
                _ => {
                    self.pos = start;
                    None
                }
            }
        } {
            Some(id)
        } else {
            None
        };
        Some(SelectItem { expr, alias })
    }

    fn parse_projection(&mut self) -> Option<Projection> {
        self.skip_ws();
        if self.peek() == Some('*') {
            self.bump();
            return Some(Projection::Star);
        }
        let mut items = Vec::new();
        loop {
            items.push(self.parse_select_item()?);
            self.skip_ws();
            if self.peek() == Some(',') {
                self.bump();
                continue;
            }
            break;
        }
        Some(Projection::Items(items))
    }
}

/// Parse `SELECT [TOP n] <projection> FROM table [WHERE ...] [LIMIT n]`
pub fn try_parse_select_with_projection(input: &str) -> Option<(Projection, String, Option<crate::parser::WhereCondition>, Option<usize>)> {
    let mut p = Parser::new(input);
    if !p.expect_ident("select") {
        return None;
    }
    p.skip_ws();
    let mut limit = None;
    if p.expect_ident("top") {
        p.skip_ws();
        let n = p.eat_number()?;
        match n {
            Value::Int(i) if i >= 0 => limit = Some(i as usize),
            _ => return None,
        }
    }
    let projection = p.parse_projection()?;
    if !p.expect_ident("from") {
        return None;
    }
    let table = p.eat_ident()?.to_string();
    p.skip_ws();
    let mut where_clause = None;
    if p.expect_ident("where") {
        let where_sql = p.remaining().trim();
        // Strip trailing LIMIT if present
        let (where_part, lim) = split_trailing_limit(where_sql);
        if let Some(n) = lim {
            limit = Some(limit.map(|t| t.min(n)).unwrap_or(n));
        }
        where_clause = Some(parse_where_clause(where_part));
        return Some((projection, table, where_clause, limit));
    }
    if p.expect_ident("limit") {
        p.skip_ws();
        if let Some(Value::Int(i)) = p.eat_number() {
            let n = i as usize;
            limit = Some(limit.map(|t| t.min(n)).unwrap_or(n));
        }
    } else {
        let rem = p.remaining().trim();
        let (body, lim) = split_trailing_limit(rem);
        if !body.is_empty() && lim.is_none() {
            // unexpected trailing junk for projection select
            if !body.is_empty() {
                return None;
            }
        }
        if let Some(n) = lim {
            limit = Some(limit.map(|t| t.min(n)).unwrap_or(n));
        }
    }
    Some((projection, table, where_clause, limit))
}

fn split_trailing_limit(sql: &str) -> (&str, Option<usize>) {
    let lower = sql.to_ascii_lowercase();
    if let Some(idx) = lower.rfind(" limit ") {
        let (left, right) = sql.split_at(idx);
        let n = right.trim()[5..].trim().parse::<usize>().ok();
        (left.trim(), n)
    } else {
        (sql.trim(), None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_cast_expr() {
        let mut p = Parser::new("CAST(age AS FLOAT)");
        let expr = p.parse_expr().unwrap();
        match expr {
            Expression::Cast {
                target_type: DataType::Float,
                ..
            } => {}
            _ => panic!("expected cast"),
        }
    }

    #[test]
    fn parse_arithmetic() {
        let mut p = Parser::new("age * 2 + 1");
        let expr = p.parse_expr().unwrap();
        assert!(matches!(expr, Expression::Binary { op: BinaryOp::Add, .. }));
    }
}
