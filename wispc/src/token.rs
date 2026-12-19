use crate::diag::Span;

#[derive(Clone, Debug, PartialEq)]
pub enum T {
    Ident(String),
    Int(i64),
    Float(f64),
    Str(Vec<StrPart>),
    Color(String),
    Kw(&'static str),
    /// `comptime`, `macro` or `quote`: reserved, not usable yet.
    Reserved(&'static str),
    Op(&'static str),
    Newline,
    Indent,
    Dedent,
    Eof,
}

/// A string literal is split into literal text and interpolated code.
#[derive(Clone, Debug, PartialEq)]
pub enum StrPart {
    Lit(String),
    /// Tokens of `$name` or `${expr}`, ending in `Eof`.
    Code(Vec<Token>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub t: T,
    pub span: Span,
}

/// Keywords (spec 2.1). Event names, `key`, `message`, `extern` and `app` are contextual
/// words, recognised only where they start a clause or a top-level block.
pub const KEYWORDS: &[&str] = &[
    "widget", "hidden", "show", "hide", "else", "for", "in", "if", "while", "break", "continue", "return",
    "match", "enum", "class", "extends", "super", "this", "static", "get", "set", "construct", "var", "let",
    "const", "fn", "true", "false", "null", "is", "and", "or", "not", "import", "as", "print", "theme",
    "styles", "test", "assert", "try",
];

/// Reserved for compile-time code and macros, which ship after self-hosting (spec 9.3).
pub const RESERVED: &[&str] = &["comptime", "macro", "quote"];

/// Event clause names, contextual inside an invocation block.
pub const EVENTS: &[&str] = &["click", "hover", "change", "submit", "key", "message"];

pub const OPS2: &[&str] = &[
    "**", "<=", ">=", "==", "!=", "+=", "-=", "*=", "/=", "%=", "++", "--", "=>", "->", "<<", ">>", "..",
];
pub const OPS1: &[&str] = &[
    "+", "-", "*", "/", "%", "<", ">", "=", "?", ":", ".", ",", "(", ")", "[", "]", "{", "}", "@", "&", "|", "^",
];

pub fn describe(t: &T) -> String {
    match t {
        T::Ident(s) => format!("`{s}`"),
        T::Int(n) => format!("`{n}`"),
        T::Float(n) => format!("`{n}`"),
        T::Str(_) => "a string".into(),
        T::Color(c) => format!("`#{c}`"),
        T::Kw(k) | T::Op(k) | T::Reserved(k) => format!("`{k}`"),
        T::Newline => "end of line".into(),
        T::Indent => "an indented block".into(),
        T::Dedent => "end of block".into(),
        T::Eof => "end of file".into(),
    }
}
