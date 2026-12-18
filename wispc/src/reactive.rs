//! Reactivity analysis: which values are known at compile time (so their widgets
//! compile to plain HTML) and which variables need the deep proxy.

use std::collections::HashMap;

use crate::ast::{ExprKind, Item, StrSeg, VarKind};
use crate::ast::Expr;
use crate::types::{Res, Ty};
use crate::Checked;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Int(i64),
    Float(f64),
    Str(String),
    Bool(bool),
    Color(String),
    List(Vec<Value>),
    Enum(String),
    Theme(String),
    Null,
}

/// Formats a float the way JavaScript's `String(x)` does for ordinary values.
pub fn js_num(f: f64) -> String {
    if f.is_nan() {
        "NaN".into()
    } else if f.is_infinite() {
        if f > 0.0 { "Infinity".into() } else { "-Infinity".into() }
    } else {
        format!("{f}")
    }
}

impl Value {
    /// The text this value shows as, matching the generated JavaScript.
    pub fn display(&self) -> String {
        match self {
            Value::Int(n) => n.to_string(),
            Value::Float(f) => js_num(*f),
            Value::Str(s) | Value::Color(s) | Value::Enum(s) => s.clone(),
            Value::Bool(b) => b.to_string(),
            Value::List(xs) => xs.iter().map(|x| x.display()).collect::<Vec<_>>().join(","),
            Value::Theme(_) => String::new(),
            Value::Null => "null".into(),
        }
    }

    fn num(&self) -> Option<f64> {
        match self {
            Value::Int(n) => Some(*n as f64),
            Value::Float(f) => Some(*f),
            _ => None,
        }
    }
}

/// Values of widget parameters known at compile time.
pub type Env = HashMap<String, Value>;

/// Does a variable of this type hold a list, map or object, and so need the deep proxy?
pub fn needs_proxy(t: &Ty) -> bool {
    match t {
        Ty::List(_) | Ty::Map(..) | Ty::Class(..) => true,
        Ty::Opt(inner) => needs_proxy(inner),
        _ => false,
    }
}

const MAX_CONST_DEPTH: u32 = 32;

/// Evaluates `e` at compile time, or returns `None` if it depends on runtime state.
pub fn eval(c: &Checked, env: &Env, e: &Expr) -> Option<Value> {
    ev(c, env, e, 0)
}

fn ev(c: &Checked, env: &Env, e: &Expr, depth: u32) -> Option<Value> {
    if depth > MAX_CONST_DEPTH {
        return None;
    }
    let sub = |x: &Expr| ev(c, env, x, depth + 1);
    Some(match &e.kind {
        ExprKind::Int(n) => Value::Int(*n),
        ExprKind::Float(f) => Value::Float(*f),
        ExprKind::Bool(b) => Value::Bool(*b),
        ExprKind::Null => Value::Null,
        ExprKind::Color(h) => Value::Color(format!("#{h}")),
        ExprKind::Theme(t) => Value::Theme(t.clone()),
        ExprKind::Str(segs) => {
            let mut s = String::new();
            for seg in segs {
                match seg {
                    StrSeg::Lit(l) => s += l,
                    StrSeg::Expr(x) => s += &sub(x)?.display(),
                }
            }
            Value::Str(s)
        }
        ExprKind::Name(n) => match c.info.res.get(&e.id)? {
            Res::Param => env.get(n)?.clone(),
            Res::NamedColor => Value::Color(n.clone()),
            Res::Enum => Value::Enum(n.clone()),
            Res::Global(k, name) => {
                let init = c.prog.files[*k].items.iter().find_map(|i| match i {
                    Item::Var(v) if v.kind == VarKind::Const && v.name == *name => v.init.as_ref(),
                    _ => None,
                })?;
                ev(c, &Env::new(), init, depth + 1)?
            }
            _ => return None,
        },
        ExprKind::List(xs) => Value::List(xs.iter().map(sub).collect::<Option<_>>()?),
        ExprKind::Unary(op, a) => match (*op, sub(a)?) {
            ("not", Value::Bool(b)) => Value::Bool(!b),
            ("-", Value::Int(n)) => Value::Int(n.checked_neg()?),
            ("-", Value::Float(f)) => Value::Float(-f),
            _ => return None,
        },
        ExprKind::Ternary(cond, a, b) => match sub(cond)? {
            Value::Bool(true) => sub(a)?,
            Value::Bool(false) => sub(b)?,
            _ => return None,
        },
        ExprKind::Binary(op, a, b) => {
            let (x, y) = (sub(a)?, sub(b)?);
            binary(op, x, y)?
        }
        _ => return None,
    })
}

fn binary(op: &str, x: Value, y: Value) -> Option<Value> {
    use Value::*;
    Some(match (op, &x, &y) {
        ("and", Bool(a), Bool(b)) => Bool(*a && *b),
        ("or", Bool(a), Bool(b)) => Bool(*a || *b),
        ("+", Str(a), Str(b)) => Str(format!("{a}{b}")),
        ("==", ..) => Bool(eq(&x, &y)?),
        ("!=", ..) => Bool(!eq(&x, &y)?),
        ("<" | "<=" | ">" | ">=", Str(a), Str(b)) => Bool(match op {
            "<" => a < b,
            "<=" => a <= b,
            ">" => a > b,
            _ => a >= b,
        }),
        ("+" | "-" | "*" | "%", Int(a), Int(b)) => Int(match op {
            "+" => a.checked_add(*b)?,
            "-" => a.checked_sub(*b)?,
            "*" => a.checked_mul(*b)?,
            _ => a.checked_rem(*b)?,
        }),
        _ => {
            let (a, b) = (x.num()?, y.num()?);
            match op {
                "+" => Float(a + b),
                "-" => Float(a - b),
                "*" => Float(a * b),
                "/" => Float(a / b),
                "%" => Float(a % b),
                "**" => Float(a.powf(b)),
                "<" => Bool(a < b),
                "<=" => Bool(a <= b),
                ">" => Bool(a > b),
                ">=" => Bool(a >= b),
                _ => return None,
            }
        }
    })
}

fn eq(x: &Value, y: &Value) -> Option<bool> {
    match (x.num(), y.num()) {
        (Some(a), Some(b)) => Some(a == b),
        _ => match (x, y) {
            (Value::List(_), _) | (_, Value::List(_)) | (Value::Theme(_), _) | (_, Value::Theme(_)) => None,
            _ => Some(x == y),
        },
    }
}
