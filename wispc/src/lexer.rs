//! Scanner plus the layout pass that turns indentation into INDENT / DEDENT tokens.
//! The rules are in docs/grammar.md, section 2.

use crate::diag::{err, Diag, Span};
use crate::token::*;

pub fn lex(src: &str, file: u32) -> Result<Vec<Token>, Diag> {
    Lx::new(src.chars().collect(), file, 1, 1, 0, false, 0).run()
}

const MAX_INTERP_NEST: u32 = 32;

/// Operators that, at the end of a line, continue the statement onto the next line.
const CONT_OPS: &[&str] = &[
    "+", "-", "*", "/", "%", "**", "<", "<=", ">", ">=", "==", "!=", "=", "+=", "-=", "*=", "/=",
    "%=", "?", ":", "=>", ".", ",", "&", "|", "^", "<<", ">>", "..",
];
const CONT_KWS: &[&str] = &["and", "or", "not", "is", "in"];

struct Lx {
    c: Vec<char>,
    i: usize,
    line: u32,
    col: u32,
    base: u32,
    file: u32,
    out: Vec<Token>,
    indents: Vec<u32>,
    brackets: Vec<(char, Span)>,
    /// Lexing the inside of an interpolation: no layout, no trailing NEWLINE.
    sub: bool,
    nest: u32,
}

fn ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}
fn ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

impl Lx {
    fn new(c: Vec<char>, file: u32, line: u32, col: u32, base: u32, sub: bool, nest: u32) -> Lx {
        Lx { c, i: 0, line, col, base, file, out: vec![], indents: vec![0], brackets: vec![], sub, nest }
    }

    fn peek(&self) -> Option<char> {
        self.c.get(self.i).copied()
    }
    fn peek_at(&self, n: usize) -> Option<char> {
        self.c.get(self.i + n).copied()
    }
    fn bump(&mut self) -> char {
        let c = self.c[self.i];
        self.i += 1;
        if c == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        c
    }
    fn here(&self) -> Span {
        Span { file: self.file, line: self.line, col: self.col, offset: self.base + self.i as u32, len: 1 }
    }
    fn span_from(&self, start: Span) -> Span {
        Span { len: (self.base + self.i as u32 - start.offset).max(1), ..start }
    }
    fn push(&mut self, t: T, span: Span) {
        self.out.push(Token { t, span });
    }

    fn run(mut self) -> Result<Vec<Token>, Diag> {
        if !self.sub {
            self.line_start()?;
        }
        while let Some(c) = self.peek() {
            match c {
                ' ' | '\r' => {
                    self.bump();
                }
                '\t' => return Err(self.tab_error()),
                '\n' => self.newline()?,
                '/' if self.peek_at(1) == Some('/') => self.line_comment(),
                '/' if self.peek_at(1) == Some('*') => self.block_comment()?,
                _ => self.token()?,
            }
        }
        if let Some((open, span)) = self.brackets.last() {
            return Err(err(*span, format!("`{open}` is never closed")));
        }
        let end = self.here();
        if !self.sub {
            if !matches!(self.out.last().map(|t| &t.t), None | Some(T::Newline)) {
                self.push(T::Newline, end);
            }
            while self.indents.len() > 1 {
                self.indents.pop();
                self.push(T::Dedent, end);
            }
        }
        self.push(T::Eof, end);
        Ok(self.out)
    }

    fn tab_error(&self) -> Diag {
        err(self.here(), "tab character").note("Wisp indents with spaces only; replace the tab with spaces")
    }

    fn line_comment(&mut self) {
        while !matches!(self.peek(), None | Some('\n')) {
            self.bump();
        }
    }

    fn block_comment(&mut self) -> Result<(), Diag> {
        let start = self.here();
        self.bump();
        self.bump();
        loop {
            match self.peek() {
                None => return Err(err(start, "block comment is never closed").note("add `*/`")),
                Some('*') if self.peek_at(1) == Some('/') => {
                    self.bump();
                    self.bump();
                    return Ok(());
                }
                _ => {
                    self.bump();
                }
            }
        }
    }

    /// A newline at bracket depth zero: end the logical line unless it continues.
    fn newline(&mut self) -> Result<(), Diag> {
        let span = self.here();
        self.bump();
        if self.sub || !self.brackets.is_empty() {
            return Ok(());
        }
        let continues = match self.out.last().map(|t| &t.t) {
            // `>` that closes a type's `<` on this line (`-> map<string,int>`) ends the line
            Some(T::Op(o @ (">" | ">>"))) => !self.closes_type_bracket(o),
            Some(T::Op(o)) => CONT_OPS.contains(o),
            Some(T::Kw(k)) => CONT_KWS.contains(k),
            _ => false,
        };
        if continues || self.next_line_starts_with_dot() {
            return Ok(());
        }
        if !matches!(self.out.last().map(|t| &t.t), None | Some(T::Newline)) {
            self.push(T::Newline, span);
        }
        self.line_start()
    }

    /// Does the `>` or `>>` that ends this line close a `<` opened earlier on the same line?
    fn closes_type_bracket(&self, last: &str) -> bool {
        let mut open: i32 = 0;
        for t in self.out.iter().rev().skip(1) {
            match &t.t {
                T::Newline | T::Indent | T::Dedent => break,
                T::Op("<") => open += 1,
                T::Op(">") => open -= 1,
                T::Op(">>") => open -= 2,
                _ => {}
            }
        }
        open >= if last == ">>" { 2 } else { 1 }
    }

    /// Looks past blank and `//` comment lines for a line whose code starts with `.`.
    fn next_line_starts_with_dot(&self) -> bool {
        let mut j = self.i;
        loop {
            while matches!(self.c.get(j), Some(' ') | Some('\r')) {
                j += 1;
            }
            match self.c.get(j) {
                Some('\n') => j += 1,
                Some('/') if self.c.get(j + 1) == Some(&'/') => {
                    while !matches!(self.c.get(j), None | Some('\n')) {
                        j += 1;
                    }
                }
                Some('.') => return !self.c.get(j + 1).is_some_and(|c| c.is_ascii_digit()),
                _ => return false,
            }
        }
    }

    /// At the start of a logical line: measure indentation and emit INDENT / DEDENT.
    fn line_start(&mut self) -> Result<(), Diag> {
        loop {
            let mut n = 0;
            while self.peek() == Some(' ') {
                self.bump();
                n += 1;
            }
            match self.peek() {
                Some('\t') => return Err(self.tab_error()),
                None => return Ok(()),
                Some('\n') | Some('\r') => {
                    self.bump();
                    continue;
                }
                Some('/') if self.peek_at(1) == Some('/') => {
                    self.line_comment();
                    continue;
                }
                Some('/') if self.peek_at(1) == Some('*') => {
                    self.block_comment()?;
                    while matches!(self.peek(), Some(' ') | Some('\r')) {
                        self.bump();
                    }
                    if matches!(self.peek(), None | Some('\n')) {
                        continue;
                    }
                }
                _ => {}
            }
            let span = Span { len: 1, ..self.here() };
            let top = *self.indents.last().unwrap();
            if n > top {
                self.indents.push(n);
                self.push(T::Indent, span);
            } else if n < top {
                while n < *self.indents.last().unwrap() {
                    self.indents.pop();
                    self.push(T::Dedent, span);
                }
                if n != *self.indents.last().unwrap() {
                    return Err(err(span, "this line's indentation does not match any enclosing block")
                        .note("dedent to the exact column of an outer line"));
                }
            }
            return Ok(());
        }
    }

    fn token(&mut self) -> Result<(), Diag> {
        let start = self.here();
        let c = self.peek().unwrap();
        if ident_start(c) {
            let t = self.ident();
            self.push(t, self.span_from(start));
            return Ok(());
        }
        if c.is_ascii_digit() {
            return self.number(start);
        }
        if c == '"' || c == '\'' {
            return self.string(start);
        }
        if c == '#' {
            return self.color(start);
        }
        if let Some(n) = self.peek_at(1) {
            let two: String = [c, n].iter().collect();
            if let Some(op) = OPS2.iter().find(|o| **o == two) {
                self.bump();
                self.bump();
                self.push(T::Op(op), self.span_from(start));
                return Ok(());
            }
        }
        let one = c.to_string();
        if let Some(op) = OPS1.iter().find(|o| **o == one) {
            self.bump();
            match c {
                '(' | '[' | '{' => self.brackets.push((c, start)),
                ')' | ']' | '}' => {
                    let want = match c {
                        ')' => '(',
                        ']' => '[',
                        _ => '{',
                    };
                    match self.brackets.pop() {
                        Some((o, _)) if o == want => {}
                        Some((o, s)) => {
                            return Err(err(start, format!("`{c}` does not match the `{o}` opened at line {}", s.line)))
                        }
                        None => return Err(err(start, format!("unmatched `{c}`"))),
                    }
                }
                _ => {}
            }
            self.push(T::Op(op), self.span_from(start));
            return Ok(());
        }
        Err(err(start, format!("unexpected character `{c}`")))
    }

    fn ident(&mut self) -> T {
        let s0 = self.i;
        while self.peek().is_some_and(ident_char) {
            self.bump();
        }
        let s: String = self.c[s0..self.i].iter().collect();
        if RESERVED.contains(&s.as_str()) {
            return T::Reserved(RESERVED.iter().find(|k| **k == s).unwrap());
        }
        match KEYWORDS.iter().find(|k| **k == s) {
            Some(k) => T::Kw(k),
            None => T::Ident(s),
        }
    }

    fn number(&mut self, start: Span) -> Result<(), Diag> {
        if self.peek() == Some('0') && matches!(self.peek_at(1), Some('x' | 'X' | 'b' | 'B')) {
            return self.radix_number(start);
        }
        let s0 = self.i;
        // digits with `_` separators: a `_` must sit between two digits
        let digits = |lx: &mut Lx| {
            while lx.peek().is_some_and(|c| c.is_ascii_digit())
                || (lx.peek() == Some('_') && lx.peek_at(1).is_some_and(|c| c.is_ascii_digit()) && lx.i > 0 && lx.c[lx.i - 1].is_ascii_digit())
            {
                lx.bump();
            }
        };
        digits(self);
        let mut float = false;
        if self.peek() == Some('.') && self.peek_at(1).is_some_and(|c| c.is_ascii_digit()) {
            self.bump();
            digits(self);
            float = true;
        }
        if matches!(self.peek(), Some('e') | Some('E')) {
            let d1 = self.peek_at(1);
            let signed = matches!(d1, Some('+') | Some('-')) && self.peek_at(2).is_some_and(|c| c.is_ascii_digit());
            if d1.is_some_and(|c| c.is_ascii_digit()) || signed {
                self.bump();
                if signed {
                    self.bump();
                }
                digits(self);
                float = true;
            }
        }
        if self.peek().is_some_and(ident_char) {
            return Err(err(self.here(), "unexpected letter after a number")
                .note("numbers have no units: a bare number used as a size means pixels"));
        }
        let text: String = self.c[s0..self.i].iter().filter(|c| **c != '_').collect();
        let span = self.span_from(start);
        let t = if float {
            match text.parse::<f64>() {
                Ok(f) if f.is_finite() => T::Float(f),
                _ => return Err(err(span, "number is too large")),
            }
        } else {
            match text.parse::<i64>() {
                Ok(n) => T::Int(n),
                Err(_) => return Err(err(span, "integer is too large")),
            }
        };
        self.push(t, span);
        Ok(())
    }

    /// `0xff` or `0b1010`, with optional `_` separators.
    fn radix_number(&mut self, start: Span) -> Result<(), Diag> {
        self.bump();
        let hex = matches!(self.bump(), 'x' | 'X');
        let radix = if hex { 16 } else { 2 };
        let mut text = String::new();
        while let Some(c) = self.peek() {
            if c.is_digit(radix) {
                text.push(c);
            } else if c == '_' && !text.is_empty() && self.peek_at(1).is_some_and(|d| d.is_digit(radix)) {
            } else {
                break;
            }
            self.bump();
        }
        if text.is_empty() || self.peek().is_some_and(ident_char) {
            while self.peek().is_some_and(ident_char) {
                self.bump();
            }
            let what = if hex { "hex digits (0-9, a-f)" } else { "binary digits (0 or 1)" };
            return Err(err(self.span_from(start), "invalid number literal").note(format!("expected {what}")));
        }
        let span = self.span_from(start);
        match i64::from_str_radix(&text, radix) {
            Ok(n) => {
                self.push(T::Int(n), span);
                Ok(())
            }
            Err(_) => Err(err(span, "integer is too large")),
        }
    }

    fn color(&mut self, start: Span) -> Result<(), Diag> {
        self.bump();
        let s0 = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_hexdigit()) {
            self.bump();
        }
        let hex: String = self.c[s0..self.i].iter().collect();
        if self.peek().is_some_and(ident_char) || ![3, 6, 8].contains(&hex.len()) {
            while self.peek().is_some_and(ident_char) {
                self.bump();
            }
            return Err(err(self.span_from(start), "invalid color literal")
                .note("a color is `#` followed by 3, 6 or 8 hex digits, like #fff or #4f46e5"));
        }
        self.push(T::Color(hex), self.span_from(start));
        Ok(())
    }

    fn string(&mut self, start: Span) -> Result<(), Diag> {
        let q = self.bump();
        let mut parts = vec![];
        let mut lit = String::new();
        loop {
            match self.peek() {
                None | Some('\n') => {
                    return Err(err(start, "string is never closed").note(format!("add a closing {q} on the same line")))
                }
                Some(c) if c == q => {
                    self.bump();
                    break;
                }
                Some('\\') => {
                    let at = self.here();
                    self.bump();
                    let e = match self.peek() {
                        Some('n') => '\n',
                        Some('t') => '\t',
                        Some('r') => '\r',
                        Some(c @ ('\\' | '"' | '\'' | '$')) => c,
                        Some('u') => {
                            self.bump();
                            let c = self.unicode_escape(at)?;
                            lit.push(c);
                            continue;
                        }
                        _ => return Err(err(at, "unknown escape sequence").note("valid escapes: \\n \\t \\r \\\\ \\\" \\' \\$ \\u{1F600}")),
                    };
                    self.bump();
                    lit.push(e);
                }
                Some('$') if self.peek_at(1) == Some('{') => {
                    let at = self.here();
                    self.bump();
                    self.bump();
                    let code = self.interp_code(at)?;
                    if !lit.is_empty() {
                        parts.push(StrPart::Lit(std::mem::take(&mut lit)));
                    }
                    parts.push(StrPart::Code(code));
                }
                Some('$') if self.peek_at(1).is_some_and(ident_start) => {
                    self.bump();
                    let s = self.here();
                    let t = self.ident();
                    let span = self.span_from(s);
                    if !lit.is_empty() {
                        parts.push(StrPart::Lit(std::mem::take(&mut lit)));
                    }
                    parts.push(StrPart::Code(vec![Token { t, span }, Token { t: T::Eof, span }]));
                }
                Some(c) => {
                    self.bump();
                    lit.push(c);
                }
            }
        }
        if !lit.is_empty() {
            parts.push(StrPart::Lit(lit));
        }
        self.push(T::Str(parts), self.span_from(start));
        Ok(())
    }

    /// After `\\u`: `{hex}` with 1 to 6 digits naming a Unicode scalar value.
    fn unicode_escape(&mut self, at: Span) -> Result<char, Diag> {
        let bad = |s: Span| err(s, "invalid unicode escape").note("write it like \\u{1F600}, with 1 to 6 hex digits");
        if self.peek() != Some('{') {
            return Err(bad(at));
        }
        self.bump();
        let mut hex = String::new();
        while let Some(c) = self.peek().filter(|c| c.is_ascii_hexdigit()) {
            hex.push(c);
            self.bump();
        }
        if self.peek() != Some('}') || hex.is_empty() || hex.len() > 6 {
            return Err(bad(at));
        }
        self.bump();
        u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32).ok_or_else(|| bad(at))
    }

    /// After `${`: finds the matching `}` and lexes the code between.
    fn interp_code(&mut self, at: Span) -> Result<Vec<Token>, Diag> {
        if self.nest >= MAX_INTERP_NEST {
            return Err(err(at, "interpolations are nested too deeply"));
        }
        let (mut depth, mut j, mut quote) = (1, self.i, None::<char>);
        loop {
            let Some(&ch) = self.c.get(j) else {
                return Err(err(at, "`${` is never closed").note("add `}` before the end of the string"));
            };
            if ch == '\n' {
                return Err(err(at, "`${` is never closed").note("add `}` before the end of the line"));
            }
            match quote {
                Some(_) if ch == '\\' => j += 1,
                Some(qq) if ch == qq => quote = None,
                Some(_) => {}
                None if ch == '"' || ch == '\'' => quote = Some(ch),
                None if ch == '{' => depth += 1,
                None if ch == '}' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                None => {}
            }
            j += 1;
        }
        let code: Vec<char> = self.c[self.i..j].to_vec();
        if code.iter().all(|c| c.is_whitespace()) {
            return Err(err(at, "empty interpolation `${}`"));
        }
        let sub = Lx::new(code, self.file, self.line, self.col, self.base + self.i as u32, true, self.nest + 1);
        let toks = sub.run()?;
        while self.i <= j {
            self.bump();
        }
        Ok(toks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> String {
        lex(src, 0)
            .unwrap()
            .iter()
            .map(|t| match &t.t {
                T::Ident(s) => s.clone(),
                T::Kw(k) | T::Op(k) | T::Reserved(k) => k.to_string(),
                T::Int(n) => n.to_string(),
                T::Float(f) => format!("{f:?}"),
                T::Str(_) => "STR".into(),
                T::Color(c) => format!("#{c}"),
                T::Newline => "NL".into(),
                T::Indent => "IN".into(),
                T::Dedent => "DE".into(),
                T::Eof => "EOF".into(),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn lex_err(src: &str) -> String {
        lex(src, 0).unwrap_err().msg
    }

    #[test]
    fn simple_block() {
        assert_eq!(kinds("widget A\n  @text \"hi\"\n"), "widget A NL IN @ text STR NL DE EOF");
    }

    #[test]
    fn mixed_dedents() {
        assert_eq!(kinds("a\n  b\n    c\nd"), "a NL IN b NL IN c NL DE DE d NL EOF");
        assert_eq!(kinds("a\n  b\n    c\n  d\ne\n"), "a NL IN b NL IN c NL DE d NL DE e NL EOF");
    }

    #[test]
    fn blank_and_comment_lines_are_ignored() {
        let src = "a\n\n  // note\n      \n  b /* x */\n/* a\n b */\n  c\n";
        assert_eq!(kinds(src), "a NL IN b NL c NL DE EOF");
    }

    #[test]
    fn brackets_span_lines() {
        assert_eq!(kinds("x = [1,\n 2,\n      3]\ny\n"), "x = [ 1 , 2 , 3 ] NL y NL EOF");
        assert_eq!(kinds("f(a,\nb)\n"), "f ( a , b ) NL EOF");
    }

    #[test]
    fn trailing_operator_continues() {
        assert_eq!(kinds("x = 1 +\n        2\ny\n"), "x = 1 + 2 NL y NL EOF");
        assert_eq!(kinds("a and\n  b\n"), "a and b NL EOF");
        assert_eq!(kinds("@text \"a\",\n  size: 2\n"), "@ text STR , size : 2 NL EOF");
    }

    #[test]
    fn increment_does_not_continue() {
        assert_eq!(kinds("n++\nm\n"), "n ++ NL m NL EOF");
    }

    #[test]
    fn leading_dot_continues() {
        assert_eq!(kinds("x = a\n  .b\n\n  // c\n  .c()\ny\n"), "x = a . b . c ( ) NL y NL EOF");
    }

    #[test]
    fn tabs_are_errors() {
        assert_eq!(lex_err("a\n\tb\n"), "tab character");
        assert_eq!(lex_err("a\tb\n"), "tab character");
    }

    #[test]
    fn bad_dedent() {
        assert_eq!(lex_err("a\n    b\n  c\n"), "this line's indentation does not match any enclosing block");
    }

    #[test]
    fn literals() {
        assert_eq!(kinds("42 3.14 1e9 2.5e-3 #fff #4f46e5 #11223344"), "42 3.14 1000000000.0 0.0025 #fff #4f46e5 #11223344 NL EOF");
        assert_eq!(lex_err("#12"), "invalid color literal");
        assert_eq!(lex_err("#bad1g"), "invalid color literal");
        assert_eq!(lex_err("12px"), "unexpected letter after a number");
    }

    #[test]
    fn keywords_and_ops() {
        assert_eq!(kinds("a ** b <= c => d -> e != f"), "a ** b <= c => d -> e != f NL EOF");
        assert_eq!(kinds("if not x is y"), "if not x is y NL EOF");
    }

    #[test]
    fn interpolation() {
        let toks = lex("\"count: $n and ${a + b}!\"", 0).unwrap();
        let T::Str(parts) = &toks[0].t else { panic!() };
        assert_eq!(parts.len(), 5);
        assert!(matches!(&parts[0], StrPart::Lit(s) if s == "count: "));
        assert!(matches!(&parts[1], StrPart::Code(t) if t[0].t == T::Ident("n".into())));
        let StrPart::Code(code) = &parts[3] else { panic!() };
        assert_eq!(code.len(), 4); // a + b EOF
        assert_eq!(code[0].span.col, 18);
        assert!(matches!(&parts[4], StrPart::Lit(s) if s == "!"));
    }

    #[test]
    fn dollar_without_name_is_literal() {
        let toks = lex("'cost: $5'", 0).unwrap();
        assert!(matches!(&toks[0].t, T::Str(p) if p == &vec![StrPart::Lit("cost: $5".into())]));
    }

    #[test]
    fn string_errors() {
        assert_eq!(lex_err("\"abc\n\""), "string is never closed");
        assert_eq!(lex_err("\"${a\""), "`${` is never closed");
        assert_eq!(lex_err("\"\\q\""), "unknown escape sequence");
    }

    #[test]
    fn bracket_errors() {
        assert_eq!(lex_err("(a"), "`(` is never closed");
        assert_eq!(lex_err("a)"), "unmatched `)`");
        assert_eq!(lex_err("(a]"), "`]` does not match the `(` opened at line 1");
    }

    #[test]
    fn spans() {
        let toks = lex("widget A\n  @text", 0).unwrap();
        let text = toks.iter().find(|t| t.t == T::Ident("text".into())).unwrap();
        assert_eq!((text.span.line, text.span.col, text.span.len), (2, 4, 4));
    }
}
