//! What a program consists of: rules, statements and expressions.

use alloc::boxed::Box;
use anyos_std::{String, Vec};

#[derive(Clone)]
pub(crate) enum Expr {
    Num(f64),
    Str(String),
    Field(Box<Expr>),
    Var(String),
    ArrayRef(String, Box<Expr>),
    BinOp(Box<Expr>, BinOp, Box<Expr>),
    UnaryOp(UnaryOp, Box<Expr>),
    Assign(Box<Expr>, Box<Expr>),
    CompoundAssign(Box<Expr>, BinOp, Box<Expr>),
    Incr(Box<Expr>, bool), // bool = pre (true) or post (false)
    Decr(Box<Expr>, bool),
    Match(Box<Expr>, String),
    NotMatch(Box<Expr>, String),
    Concat(Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
    Getline,
    In(String, Box<Expr>),
}

#[derive(Clone, Copy)]
pub(crate) enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    And,
    Or,
}

#[derive(Clone, Copy)]
pub(crate) enum UnaryOp {
    Neg,
    Not,
}

#[derive(Clone)]
pub(crate) enum Stmt {
    ExprStmt(Expr),
    Print(Vec<Expr>, Option<String>), // exprs, optional output file
    Printf(Vec<Expr>, Option<String>),
    If(Expr, Box<Stmt>, Option<Box<Stmt>>),
    While(Expr, Box<Stmt>),
    DoWhile(Box<Stmt>, Expr),
    For(Box<Stmt>, Expr, Box<Stmt>, Box<Stmt>),
    ForIn(String, String, Box<Stmt>),
    Block(Vec<Stmt>),
    Next,
    Exit(Option<Expr>),
    Delete(String, Expr),
}

#[derive(Clone)]
pub(crate) enum Pattern {
    Begin,
    End,
    Expr(Expr),
    Regex(String),
    All, // no pattern = match everything
}

#[derive(Clone)]
pub(crate) struct Rule {
    pub(crate) pattern: Pattern,
    pub(crate) action: Vec<Stmt>,
}
