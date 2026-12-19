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
    /// `@Home`: the entry file's choice of root widget (spec 4.4).
    pub root: Option<(String, Span)>,
    pub widgets: Vec<Widget>,
    /// Helpers attached to the widget, in source order.
    pub items: Vec<Item>,
    pub tests: Vec<TestDecl>,
    pub styles: Option<Styles>,
}

impl File {
    pub fn empty() -> File {
        File { imports: vec![], externs: vec![], app: None, themes: vec![], root: None, widgets: vec![], items: vec![], tests: vec![], styles: None }
    }
}

/// `test "name"` with a block of statements (spec 9.2).
#[derive(Debug, Clone)]
pub struct TestDecl {
    pub name: String,
    pub body: Vec<Stmt>,
    pub span: Span,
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
    Enum(EnumDecl),
    Var(VarDecl),
    Print(Expr),
}

/// `enum Name` with its cases; a case may carry data (spec 3.9).
#[derive(Debug, Clone)]
pub struct EnumDecl {
    pub name: String,
    pub cases: Vec<Case>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Case {
    pub name: String,
    pub fields: Vec<Param>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Widget {
    /// `hidden widget`: logic only, one instance, renders nothing (spec 4.5).
    pub hidden: bool,
    pub name: String,
    pub params: Vec<Param>,
    pub vars: Vec<VarDecl>,
    pub fns: Vec<FnDecl>,
    /// Classes and enums declared in the widget body: types other files reach through the widget's name.
    pub classes: Vec<ClassDecl>,
    pub enums: Vec<EnumDecl>,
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
    For { var: String, iter: Expr, body: Vec<View>, span: Span },
    /// `combo` is the key combination of a `key "ctrl+s"` clause, normalised by the checker.
    Handler { event: &'static str, param: Option<(String, Span)>, combo: Option<(String, Span)>, body: Vec<Stmt>, span: Span },
}

#[derive(Debug, Clone)]
pub struct Invoke {
    pub id: Id,
    /// `None` for `@children`. A prefixed target is written with its dot: `ui.Counter`.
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
    Break,
    Continue,
    Match(Expr, Vec<Arm>, Option<Vec<Stmt>>),
    /// `assert cond` or `assert cond, "message"`
    Assert(Expr, Option<Expr>),
    Print(Expr),
    Assign(Expr, &'static str, Expr),
    /// `x++` / `x--`
    Step(Expr, &'static str),
    Expr(Expr),
}

/// One arm of a `match`: patterns separated by commas, then a block.
#[derive(Debug, Clone)]
pub struct Arm {
    pub pats: Vec<Pattern>,
    pub body: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum Pattern {
    /// A case, with names for its fields (`None` for `_`), or no list at all.
    Case { name: String, binds: Option<Vec<Option<(String, Span)>>>, span: Span },
    Int(i64, Span),
    Str(String, Span),
}

impl Pattern {
    pub fn span(&self) -> Span {
        match self {
            Pattern::Case { span, .. } | Pattern::Int(_, span) | Pattern::Str(_, span) => *span,
        }
    }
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
    /// `try expr`: unwraps an `ok`, or returns the `err` from the function.
    Try(Box<Expr>),
}

#[derive(Debug, Clone)]
pub enum StrSeg {
    Lit(String),
    Expr(Expr),
}
