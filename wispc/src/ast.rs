//! The syntax tree. Built once by the parser and never mutated: later passes keep
//! their results in side tables keyed by node `Id`.

use crate::diag::Span;

pub type Id = u32;

#[derive(Debug, Clone)]
pub struct File {
    pub imports: Vec<Import>,
    pub externs: Vec<Extern>,
    /// The `app` block (name, icons, ...) used by `wisp build --pwa`.
    pub app: Option<App>,
    pub themes: Vec<Theme>,
    pub widgets: Vec<Widget>,
    /// Helpers attached to the widget, in source order.
    pub items: Vec<Item>,
    pub styles: Option<Styles>,
}

#[derive(Debug, Clone)]
pub struct Import {
    pub path: String,
    pub alias: Option<String>,
    pub span: Span,
}

/// `extern "./host/x.js"`: functions and widgets written in JavaScript.
#[derive(Debug, Clone)]
pub struct Extern {
    pub path: String,
    /// Bodies are empty.
    pub fns: Vec<FnDecl>,
    pub widgets: Vec<ExternWidget>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct ExternWidget {
    pub name: String,
    pub params: Vec<Param>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct App {
    pub props: Vec<Prop>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Theme {
    pub name: Option<String>,
    pub tokens: Vec<Prop>,
    pub span: Span,
}

/// `name: value`, used by theme tokens and style rules.
#[derive(Debug, Clone)]
pub struct Prop {
    pub name: String,
    pub value: Expr,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Styles {
    pub rules: Vec<StyleRule>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct StyleRule {
    pub id: String,
    pub props: Vec<Prop>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum Item {
    Fn(FnDecl),
    Class(ClassDecl),
    Var(VarDecl),
    Print(Expr),
}

#[derive(Debug, Clone)]
pub struct Widget {
    pub name: String,
    pub params: Vec<Param>,
    pub vars: Vec<VarDecl>,
    pub fns: Vec<FnDecl>,
    pub view: Vec<View>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Param {
    pub name: String,
    pub ty: TypeExpr,
    pub default: Option<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum TypeExpr {
    Named { name: String, args: Vec<TypeExpr>, nullable: bool, span: Span },
    Fn { params: Vec<TypeExpr>, ret: Box<TypeExpr>, span: Span },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VarKind {
    Var,
    Let,
    Const,
}

#[derive(Debug, Clone)]
pub struct VarDecl {
    pub id: Id,
    pub kind: VarKind,
    pub name: String,
    pub ty: Option<TypeExpr>,
    pub init: Option<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct FnDecl {
    pub name: String,
    pub params: Vec<Param>,
    pub ret: Option<TypeExpr>,
    pub body: Vec<Stmt>,
    pub is_static: bool,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct ClassDecl {
    pub name: String,
    pub parent: Option<(String, Span)>,
    pub fields: Vec<VarDecl>,
    pub ctor: Option<FnDecl>,
    /// Instance and static methods (`is_static`).
    pub methods: Vec<FnDecl>,
    /// `get name -> T`: params empty, `ret` set.
    pub getters: Vec<FnDecl>,
    /// `set name(v: T)`: one param.
    pub setters: Vec<FnDecl>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum View {
    Invoke(Invoke),
    Show { negate: bool, cond: Expr, then: Vec<View>, els: Vec<View>, span: Span },
    For { var: String, iter: Expr, key: Option<Expr>, body: Vec<View>, span: Span },
    /// `combo` is the key combination of a `key "ctrl+s"` clause, normalised by the checker.
    Handler { event: &'static str, param: Option<(String, Span)>, combo: Option<(String, Span)>, body: Vec<Stmt>, span: Span },
}

#[derive(Debug, Clone)]
pub struct Invoke {
    pub id: Id,
    /// `None` for `@children`.
    pub target: Option<String>,
    pub target_span: Span,
    pub args: Vec<Arg>,
    pub body: Vec<View>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Arg {
    pub name: Option<(String, Span)>,
    pub value: Expr,
}

#[derive(Debug, Clone)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum StmtKind {
    Var(VarDecl),
    Fn(FnDecl),
    If(Expr, Vec<Stmt>, Vec<Stmt>),
    While(Expr, Vec<Stmt>),
    For(String, Expr, Vec<Stmt>),
    Return(Option<Expr>),
    Print(Expr),
    Assign(Expr, &'static str, Expr),
    /// `x++` / `x--`
    Step(Expr, &'static str),
    Expr(Expr),
}

#[derive(Debug, Clone)]
pub struct Expr {
    pub id: Id,
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum ExprKind {
    Int(i64),
    Float(f64),
    Str(Vec<StrSeg>),
    Color(String),
    Bool(bool),
    Null,
    This,
    Super,
    Name(String),
    Theme(String),
    Unary(&'static str, Box<Expr>),
    Binary(&'static str, Box<Expr>, Box<Expr>),
    Ternary(Box<Expr>, Box<Expr>, Box<Expr>),
    Call(Box<Expr>, Vec<Expr>),
    Member(Box<Expr>, String),
    Index(Box<Expr>, Box<Expr>),
    List(Vec<Expr>),
    Map(Vec<(String, Expr)>),
    Lambda(Vec<Param>, Box<Expr>),
}

#[derive(Debug, Clone)]
pub enum StrSeg {
    Lit(String),
    Expr(Expr),
}
