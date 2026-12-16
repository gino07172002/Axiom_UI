//! Bounded, pure, typed Expression Parser & Evaluator (`BEH-02`, `SKIN-01`).
//!
//! No `eval`, no host side effects, bounded AST depth, strict finite numeric checks,
//! and explicit whitelisted pure functions.

use crate::types::{Color, UiError};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MAX_EXPR_DEPTH: usize = 64;
pub const MAX_EXPR_OPS: usize = 4096;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ExprVal {
    Num(f64),
    Bool(bool),
    Str(String),
    List(Vec<ExprVal>),
    Map(IndexMap<String, ExprVal>),
}

impl ExprVal {
    pub fn as_num(&self) -> Result<f64, UiError> {
        match self {
            Self::Num(n) if n.is_finite() => Ok(*n),
            Self::Num(_) => Err(UiError::code("nonfinite", "nonfinite numeric value")),
            _ => Err(UiError::code(
                "type_mismatch",
                format!("expected number, got {self:?}"),
            )),
        }
    }

    pub fn as_bool(&self) -> Result<bool, UiError> {
        match self {
            Self::Bool(b) => Ok(*b),
            _ => Err(UiError::code(
                "type_mismatch",
                format!("expected bool, got {self:?}"),
            )),
        }
    }

    pub fn as_truthy(&self) -> bool {
        match self {
            Self::Bool(b) => *b,
            Self::Num(n) => *n != 0.0 && !n.is_nan(),
            Self::Str(s) => !s.is_empty(),
            Self::List(a) => !a.is_empty(),
            Self::Map(m) => !m.is_empty(),
        }
    }

    pub fn as_str(&self) -> Result<&str, UiError> {
        match self {
            Self::Str(s) => Ok(s),
            _ => Err(UiError::code(
                "type_mismatch",
                format!("expected string, got {self:?}"),
            )),
        }
    }

    pub fn to_display_string(&self) -> String {
        match self {
            Self::Str(s) => s.clone(),
            Self::Num(n) => crate::types::format_compact_f64(*n),
            Self::Bool(b) => b.to_string(),
            Self::List(l) => format!("[{} items]", l.len()),
            Self::Map(m) => format!("{{{} keys}}", m.len()),
        }
    }

    pub fn is_same_scalar_kind(&self, other: &Self) -> bool {
        matches!(
            (self, other),
            (Self::Num(_), Self::Num(_))
                | (Self::Bool(_), Self::Bool(_))
                | (Self::Str(_), Self::Str(_))
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExprAst {
    Lit(ExprVal),
    Array(Vec<ExprAst>),
    Ref(Vec<String>),
    Call {
        name: String,
        args: Vec<ExprAst>,
    },
    Unary {
        op: UnaryOp,
        expr: Box<ExprAst>,
    },
    Binary {
        op: BinOp,
        lhs: Box<ExprAst>,
        rhs: Box<ExprAst>,
    },
    Ternary {
        cond: Box<ExprAst>,
        then_br: Box<ExprAst>,
        else_br: Box<ExprAst>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}

const ALLOWED_FUNCTIONS: &[&str] = &[
    "clamp", "min", "max", "abs", "round", "floor", "ceil", "cos", "sin", "angle", "mod", "format",
    "hsl", "sector", "at", "len",
];

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Str(String),
    Num(f64),
    Bool(bool),
    Ident(String),
    Op(String),
    LParen,
    RParen,
    LBracket,
    RBracket,
    Comma,
    Question,
    Colon,
    Bang,
}

fn lex_expr(src: &str) -> Result<Vec<Tok>, UiError> {
    let bytes = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b'"' {
            let start = i;
            i += 1;
            let mut esc = false;
            while i < bytes.len() {
                let c = bytes[i];
                if esc {
                    esc = false;
                } else if c == b'\\' {
                    esc = true;
                } else if c == b'"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            let slice = &src[start..i];
            let parsed: String = serde_json::from_str(slice)
                .map_err(|e| UiError::code("expr_syntax", format!("bad string {slice}: {e}")))?;
            out.push(Tok::Str(parsed));
            continue;
        }
        if b.is_ascii_digit() || (b == b'.' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit())
        {
            let start = i;
            let mut saw_dot = b == b'.';
            i += 1;
            while i < bytes.len() {
                let c = bytes[i];
                if c.is_ascii_digit() {
                    i += 1;
                } else if c == b'.' && !saw_dot {
                    saw_dot = true;
                    i += 1;
                } else if (c == b'e' || c == b'E') && i + 1 < bytes.len() {
                    i += 1;
                    if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
                        i += 1;
                    }
                } else {
                    break;
                }
            }
            let num: f64 = src[start..i].parse().map_err(|_| {
                UiError::code("expr_syntax", format!("bad number '{}'", &src[start..i]))
            })?;
            if !num.is_finite() {
                return Err(UiError::code("nonfinite", "nonfinite numeric literal"));
            }
            out.push(Tok::Num(num));
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            i += 1;
            while i < bytes.len() {
                let c = bytes[i];
                if c.is_ascii_alphanumeric() || c == b'_' || c == b'.' {
                    i += 1;
                } else {
                    break;
                }
            }
            let word = &src[start..i];
            match word {
                "true" => out.push(Tok::Bool(true)),
                "false" => out.push(Tok::Bool(false)),
                _ => out.push(Tok::Ident(word.to_string())),
            }
            continue;
        }
        // Multi-char operators
        let rest = &src[i..];
        let mut matched_op: Option<&str> = None;
        for op in ["===", "!==", "==", "!=", "<=", ">=", "&&", "||"] {
            if rest.starts_with(op) {
                matched_op = Some(op);
                break;
            }
        }
        if let Some(op) = matched_op {
            out.push(Tok::Op(op.to_string()));
            i += op.len();
            continue;
        }
        match b {
            b'(' => out.push(Tok::LParen),
            b')' => out.push(Tok::RParen),
            b'[' => out.push(Tok::LBracket),
            b']' => out.push(Tok::RBracket),
            b',' => out.push(Tok::Comma),
            b'?' => out.push(Tok::Question),
            b':' => out.push(Tok::Colon),
            b'!' => out.push(Tok::Bang),
            b'+' | b'-' | b'*' | b'/' | b'%' | b'<' | b'>' => {
                out.push(Tok::Op((b as char).to_string()))
            }
            _ => {
                return Err(UiError::code(
                    "expr_syntax",
                    format!("unexpected character '{}' in expression '{src}'", b as char),
                ));
            }
        }
        i += 1;
    }
    Ok(out)
}

struct Parser<'a> {
    toks: &'a [Tok],
    pos: usize,
    depth: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&'a Tok> {
        self.toks.get(self.pos)
    }

    fn take(&mut self) -> Option<&'a Tok> {
        let t = self.toks.get(self.pos)?;
        self.pos += 1;
        Some(t)
    }

    fn expect(&mut self, expected: &Tok) -> Result<(), UiError> {
        match self.take() {
            Some(t) if t == expected => Ok(()),
            other => Err(UiError::code(
                "expr_syntax",
                format!("expected {expected:?}, got {other:?}"),
            )),
        }
    }

    fn parse_prec(&mut self, min_bp: u8) -> Result<ExprAst, UiError> {
        self.depth += 1;
        if self.depth > MAX_EXPR_DEPTH {
            return Err(UiError::code(
                "expr_depth",
                "expression exceeded max AST depth",
            ));
        }
        let mut lhs = self.parse_atom()?;
        while let Some(Tok::Op(op_str)) = self.peek() {
            let Some((bp, bin_op)) = bin_op_prec(op_str) else {
                break;
            };
            if bp < min_bp {
                break;
            }
            self.take();
            let rhs = self.parse_prec(bp + 1)?;
            lhs = ExprAst::Binary {
                op: bin_op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        if min_bp == 0 && matches!(self.peek(), Some(Tok::Question)) {
            self.take();
            let then_br = self.parse_prec(0)?;
            self.expect(&Tok::Colon)?;
            let else_br = self.parse_prec(0)?;
            lhs = ExprAst::Ternary {
                cond: Box::new(lhs),
                then_br: Box::new(then_br),
                else_br: Box::new(else_br),
            };
        }
        self.depth -= 1;
        Ok(lhs)
    }

    fn parse_atom(&mut self) -> Result<ExprAst, UiError> {
        let Some(tok) = self.take() else {
            return Err(UiError::code("expr_syntax", "missing operand"));
        };
        match tok {
            Tok::LParen => {
                let inner = self.parse_prec(0)?;
                self.expect(&Tok::RParen)?;
                Ok(inner)
            }
            Tok::LBracket => {
                let mut items = Vec::new();
                if !matches!(self.peek(), Some(Tok::RBracket)) {
                    loop {
                        items.push(self.parse_prec(0)?);
                        if matches!(self.peek(), Some(Tok::Comma)) {
                            self.take();
                        } else {
                            break;
                        }
                    }
                }
                self.expect(&Tok::RBracket)?;
                Ok(ExprAst::Array(items))
            }
            Tok::Bang => Ok(ExprAst::Unary {
                op: UnaryOp::Not,
                expr: Box::new(self.parse_atom()?),
            }),
            Tok::Op(op) if op == "-" => Ok(ExprAst::Unary {
                op: UnaryOp::Neg,
                expr: Box::new(self.parse_atom()?),
            }),
            Tok::Str(s) => Ok(ExprAst::Lit(ExprVal::Str(s.clone()))),
            Tok::Num(n) => Ok(ExprAst::Lit(ExprVal::Num(*n))),
            Tok::Bool(b) => Ok(ExprAst::Lit(ExprVal::Bool(*b))),
            Tok::Ident(name) => {
                if matches!(self.peek(), Some(Tok::LParen)) {
                    if !ALLOWED_FUNCTIONS.contains(&name.as_str()) {
                        return Err(UiError::code(
                            "unknown_function",
                            format!("function '{name}' is not in the pure whitelist"),
                        ));
                    }
                    self.take(); // '('
                    let mut args = Vec::new();
                    if !matches!(self.peek(), Some(Tok::RParen)) {
                        loop {
                            args.push(self.parse_prec(0)?);
                            if matches!(self.peek(), Some(Tok::Comma)) {
                                self.take();
                            } else {
                                break;
                            }
                        }
                    }
                    self.expect(&Tok::RParen)?;
                    Ok(ExprAst::Call {
                        name: name.clone(),
                        args,
                    })
                } else {
                    let segs: Vec<String> = name.split('.').map(String::from).collect();
                    if segs.iter().any(|s| s.is_empty()) {
                        return Err(UiError::code(
                            "expr_syntax",
                            format!("invalid reference '{name}'"),
                        ));
                    }
                    Ok(ExprAst::Ref(segs))
                }
            }
            other => Err(UiError::code(
                "expr_syntax",
                format!("unexpected token {other:?}"),
            )),
        }
    }
}

fn bin_op_prec(op: &str) -> Option<(u8, BinOp)> {
    match op {
        "||" => Some((1, BinOp::Or)),
        "&&" => Some((2, BinOp::And)),
        "==" | "===" => Some((3, BinOp::Eq)),
        "!=" | "!==" => Some((3, BinOp::Ne)),
        "<" => Some((4, BinOp::Lt)),
        ">" => Some((4, BinOp::Gt)),
        "<=" => Some((4, BinOp::Le)),
        ">=" => Some((4, BinOp::Ge)),
        "+" => Some((5, BinOp::Add)),
        "-" => Some((5, BinOp::Sub)),
        "*" => Some((6, BinOp::Mul)),
        "/" => Some((6, BinOp::Div)),
        "%" => Some((6, BinOp::Rem)),
        _ => None,
    }
}

/// Parse a pure restricted expression string into `ExprAst` (`BEH-02`).
pub fn parse_expr(src: &str) -> Result<ExprAst, UiError> {
    let toks = lex_expr(src)?;
    if toks.is_empty() {
        return Err(UiError::code("expr_syntax", "empty expression"));
    }
    let mut p = Parser {
        toks: &toks,
        pos: 0,
        depth: 0,
    };
    let ast = p.parse_prec(0)?;
    if p.pos != toks.len() {
        return Err(UiError::code(
            "expr_syntax",
            format!("trailing expression tokens in '{src}'"),
        ));
    }
    Ok(ast)
}

/// Evaluation environment holding named scopes (`s` state, `e` event, `b` behavior args, loop locals).
#[derive(Debug, Clone, Default)]
pub struct ExprEnv {
    pub vars: BTreeMap<String, ExprVal>,
}

impl ExprEnv {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, k: impl Into<String>, v: ExprVal) {
        self.vars.insert(k.into(), v);
    }

    pub fn lookup(&self, path: &[String]) -> Result<ExprVal, UiError> {
        let Some(first) = path.first() else {
            return Err(UiError::code("unknown_ref", "empty reference path"));
        };
        let mut cur = self.vars.get(first).ok_or_else(|| {
            UiError::code(
                "unknown_ref",
                format!("unknown reference '{}'", path.join(".")),
            )
        })?;
        for seg in &path[1..] {
            match cur {
                ExprVal::Map(m) => {
                    cur = m.get(seg).ok_or_else(|| {
                        UiError::code(
                            "unknown_ref",
                            format!("unknown field '{seg}' in '{}'", path.join(".")),
                        )
                    })?;
                }
                _ => {
                    return Err(UiError::code(
                        "unknown_ref",
                        format!("cannot access '.{seg}' on non-map in '{}'", path.join(".")),
                    ));
                }
            }
        }
        Ok(cur.clone())
    }
}

/// Evaluate a parsed `ExprAst` under `env` with strict finite numeric & step budgets (`BEH-02`).
pub fn eval_expr(ast: &ExprAst, env: &ExprEnv) -> Result<ExprVal, UiError> {
    let mut budget = MAX_EXPR_OPS;
    eval_inner(ast, env, &mut budget)
}

/// Evaluate an `ExprAst` sharing a caller-managed aggregate step budget across nested repeats
/// and multi-command dispatches (`P1.7`).
pub fn eval_expr_budgeted(
    ast: &ExprAst,
    env: &ExprEnv,
    remaining_ops: &mut usize,
) -> Result<ExprVal, UiError> {
    eval_inner(ast, env, remaining_ops)
}

fn eval_inner(ast: &ExprAst, env: &ExprEnv, budget: &mut usize) -> Result<ExprVal, UiError> {
    if *budget == 0 {
        return Err(UiError::code(
            "budget_exceeded",
            "expression op budget exceeded",
        ));
    }
    *budget -= 1;

    match ast {
        ExprAst::Lit(v) => Ok(v.clone()),
        ExprAst::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(eval_inner(item, env, budget)?);
            }
            Ok(ExprVal::List(out))
        }
        ExprAst::Ref(path) => env.lookup(path),
        ExprAst::Unary { op, expr } => {
            let v = eval_inner(expr, env, budget)?;
            match op {
                UnaryOp::Neg => {
                    let n = -v.as_num()?;
                    check_finite(n)?;
                    Ok(ExprVal::Num(n))
                }
                UnaryOp::Not => Ok(ExprVal::Bool(!v.as_truthy())),
            }
        }
        ExprAst::Ternary {
            cond,
            then_br,
            else_br,
        } => {
            if eval_inner(cond, env, budget)?.as_truthy() {
                eval_inner(then_br, env, budget)
            } else {
                eval_inner(else_br, env, budget)
            }
        }
        ExprAst::Binary { op, lhs, rhs } => {
            let lv = eval_inner(lhs, env, budget)?;
            if *op == BinOp::And {
                return if !lv.as_truthy() {
                    Ok(ExprVal::Bool(false))
                } else {
                    Ok(ExprVal::Bool(eval_inner(rhs, env, budget)?.as_truthy()))
                };
            }
            if *op == BinOp::Or {
                return if lv.as_truthy() {
                    Ok(ExprVal::Bool(true))
                } else {
                    Ok(ExprVal::Bool(eval_inner(rhs, env, budget)?.as_truthy()))
                };
            }
            let rv = eval_inner(rhs, env, budget)?;
            match op {
                BinOp::Eq => Ok(ExprVal::Bool(expr_eq(&lv, &rv))),
                BinOp::Ne => Ok(ExprVal::Bool(!expr_eq(&lv, &rv))),
                BinOp::Add => match (&lv, &rv) {
                    (ExprVal::Str(a), b) => {
                        Ok(ExprVal::Str(format!("{a}{}", b.to_display_string())))
                    }
                    (a, ExprVal::Str(b)) => {
                        Ok(ExprVal::Str(format!("{}{b}", a.to_display_string())))
                    }
                    _ => {
                        let r = lv.as_num()? + rv.as_num()?;
                        check_finite(r)?;
                        Ok(ExprVal::Num(r))
                    }
                },
                BinOp::Sub => {
                    let r = lv.as_num()? - rv.as_num()?;
                    check_finite(r)?;
                    Ok(ExprVal::Num(r))
                }
                BinOp::Mul => {
                    let r = lv.as_num()? * rv.as_num()?;
                    check_finite(r)?;
                    Ok(ExprVal::Num(r))
                }
                BinOp::Div => {
                    let r = lv.as_num()? / rv.as_num()?;
                    check_finite(r)?;
                    Ok(ExprVal::Num(r))
                }
                BinOp::Rem => {
                    let r = lv.as_num()? % rv.as_num()?;
                    check_finite(r)?;
                    Ok(ExprVal::Num(r))
                }
                BinOp::Lt => Ok(ExprVal::Bool(lv.as_num()? < rv.as_num()?)),
                BinOp::Gt => Ok(ExprVal::Bool(lv.as_num()? > rv.as_num()?)),
                BinOp::Le => Ok(ExprVal::Bool(lv.as_num()? <= rv.as_num()?)),
                BinOp::Ge => Ok(ExprVal::Bool(lv.as_num()? >= rv.as_num()?)),
                BinOp::And | BinOp::Or => unreachable!(),
            }
        }
        ExprAst::Call { name, args } => {
            let mut vals = Vec::with_capacity(args.len());
            for a in args {
                vals.push(eval_inner(a, env, budget)?);
            }
            eval_builtin(name, &vals)
        }
    }
}

fn expr_eq(a: &ExprVal, b: &ExprVal) -> bool {
    match (a, b) {
        (ExprVal::Num(x), ExprVal::Num(y)) => (x - y).abs() < 1e-12,
        _ => a == b,
    }
}

fn check_finite(n: f64) -> Result<(), UiError> {
    if n.is_finite() {
        Ok(())
    } else {
        Err(UiError::code(
            "nonfinite",
            "expression produced nonfinite number",
        ))
    }
}

fn eval_builtin(name: &str, args: &[ExprVal]) -> Result<ExprVal, UiError> {
    let need = |n: usize| -> Result<(), UiError> {
        if args.len() == n {
            Ok(())
        } else {
            Err(UiError::code(
                "arity_error",
                format!("{name}() expects {n} args, got {}", args.len()),
            ))
        }
    };
    match name {
        "clamp" => {
            need(3)?;
            let x = args[0].as_num()?;
            let lo = args[1].as_num()?;
            let hi = args[2].as_num()?;
            Ok(ExprVal::Num(x.clamp(lo, hi)))
        }
        "min" => {
            need(2)?;
            Ok(ExprVal::Num(args[0].as_num()?.min(args[1].as_num()?)))
        }
        "max" => {
            need(2)?;
            Ok(ExprVal::Num(args[0].as_num()?.max(args[1].as_num()?)))
        }
        "abs" => {
            need(1)?;
            Ok(ExprVal::Num(args[0].as_num()?.abs()))
        }
        "round" => {
            need(1)?;
            Ok(ExprVal::Num(args[0].as_num()?.round()))
        }
        "floor" => {
            need(1)?;
            Ok(ExprVal::Num(args[0].as_num()?.floor()))
        }
        "ceil" => {
            need(1)?;
            Ok(ExprVal::Num(args[0].as_num()?.ceil()))
        }
        "cos" => {
            need(1)?;
            let r = args[0].as_num()?.to_radians().cos();
            check_finite(r)?;
            Ok(ExprVal::Num(r))
        }
        "sin" => {
            need(1)?;
            let r = args[0].as_num()?.to_radians().sin();
            check_finite(r)?;
            Ok(ExprVal::Num(r))
        }
        "angle" => {
            need(2)?;
            let x = args[0].as_num()?;
            let y = args[1].as_num()?;
            let deg = y.atan2(x).to_degrees();
            check_finite(deg)?;
            Ok(ExprVal::Num(deg))
        }
        "mod" => {
            need(2)?;
            let x = args[0].as_num()?;
            let n = args[1].as_num()?;
            if n == 0.0 {
                return Err(UiError::code("nonfinite", "mod by zero"));
            }
            let r = ((x % n) + n) % n;
            check_finite(r)?;
            Ok(ExprVal::Num(r))
        }
        "format" => {
            if args.is_empty() || args.len() > 2 {
                return Err(UiError::code("arity_error", "format() expects 1 or 2 args"));
            }
            let n = args[0].as_num()?;
            let dec = if args.len() == 2 {
                args[1].as_num()?.clamp(0.0, 8.0) as usize
            } else {
                0
            };
            Ok(ExprVal::Str(format!("{n:.dec$}")))
        }
        "hsl" => {
            need(3)?;
            let h = args[0].as_num()? as f32;
            let s = args[1].as_num()? as f32;
            let l = args[2].as_num()? as f32;
            Ok(ExprVal::Str(Color::from_hsl(h, s, l).to_hex()))
        }
        "sector" => {
            need(6)?;
            let cx = args[0].as_num()?;
            let cy = args[1].as_num()?;
            let r = args[2].as_num()?;
            let inner = args[3].as_num()?;
            let a = args[4].as_num()?;
            let b = args[5].as_num()?;
            let pt = |rad_r: f64, deg: f64| {
                (
                    cx + rad_r * deg.to_radians().cos(),
                    cy + rad_r * deg.to_radians().sin(),
                )
            };
            let p = pt(r, a);
            let q = pt(r, b);
            let u = pt(inner, b);
            let v = pt(inner, a);
            let large = if b - a > 180.0 { 1 } else { 0 };
            Ok(ExprVal::Str(format!(
                "M {} {} A {} {} 0 {} 1 {} {} L {} {} A {} {} 0 {} 0 {} {} Z",
                p.0, p.1, r, r, large, q.0, q.1, u.0, u.1, inner, inner, large, v.0, v.1
            )))
        }
        "at" => {
            need(2)?;
            let ExprVal::List(list) = &args[0] else {
                return Err(UiError::code(
                    "type_mismatch",
                    "at() expects array as arg 0",
                ));
            };
            let idx = args[1].as_num()?;
            if idx < 0.0 || idx.fract() != 0.0 || (idx as usize) >= list.len() {
                return Err(UiError::code(
                    "index_out_of_bounds",
                    format!("at() index {idx} out of range"),
                ));
            }
            Ok(list[idx as usize].clone())
        }
        "len" => {
            need(1)?;
            match &args[0] {
                ExprVal::List(l) => Ok(ExprVal::Num(l.len() as f64)),
                ExprVal::Str(s) => Ok(ExprVal::Num(s.chars().count() as f64)),
                _ => Err(UiError::code(
                    "type_mismatch",
                    "len() expects array or string",
                )),
            }
        }
        _ => Err(UiError::code(
            "unknown_function",
            format!("unknown function '{name}'"),
        )),
    }
}
