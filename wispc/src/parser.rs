//! Recursive descent parser with a precedence-climbing loop for binary operators.
//! Grammar: docs/grammar.md. Builds one file's AST and resolves nothing.

use crate::ast::*;
use crate::diag::{err, Diag, Span};
use crate::token::{describe, StrPart, Token, EVENTS, T};

type R<X> = Result<X, Diag>;

/// Deepest nesting of blocks and expressions before the parser gives up.
const MAX_DEPTH: u32 = 200;

pub fn parse(tokens: Vec<Token>, ids: &mut Id) -> R<File> {
    P { t: tokens, i: 0, depth: 0, ids, prev: Span::default() }.file()
}

struct P<'a> {
    t: Vec<Token>,
    i: usize,
    depth: u32,
    ids: &'a mut Id,
    prev: Span,
}

impl<'a> P<'a> {
    // ---- token helpers ----

    fn peek(&self) -> &T {
        self.peek_n(0)
    }
    fn peek_n(&self, n: usize) -> &T {
        &self.t[(self.i + n).min(self.t.len() - 1)].t
    }
    fn span(&self) -> Span {
        self.t[self.i.min(self.t.len() - 1)].span
    }
    fn bump(&mut self) -> Token {
        let tok = self.t[self.i.min(self.t.len() - 1)].clone();
        if self.i < self.t.len() - 1 {
            self.i += 1;
        }
        self.prev = tok.span;
        tok
    }
    fn at_op(&self, o: &str) -> bool {
        matches!(self.peek(), T::Op(x) if *x == o)
    }
    fn at_kw(&self, k: &str) -> bool {
        matches!(self.peek(), T::Kw(x) if *x == k)
    }
    fn eat_op(&mut self, o: &str) -> bool {
        let yes = self.at_op(o);
        if yes {
            self.bump();
        }
        yes
    }
    fn unexpected(&self, expected: &str) -> Diag {
        err(self.span(), format!("expected {expected}, found {}", describe(self.peek())))
    }
    fn expect_op(&mut self, o: &str) -> R<Span> {
        if self.at_op(o) {
            Ok(self.bump().span)
        } else {
            Err(self.unexpected(&format!("`{o}`")))
        }
    }
    fn expect_kw(&mut self, k: &str) -> R<Span> {
        if self.at_kw(k) {
            Ok(self.bump().span)
        } else {
            Err(self.unexpected(&format!("`{k}`")))
        }
    }
    fn ident(&mut self, what: &str) -> R<(String, Span)> {
        match self.peek().clone() {
            T::Ident(s) => Ok((s, self.bump().span)),
            T::Kw(k) => Err(self.unexpected(what).note(format!("`{k}` is a keyword and cannot be used as a name"))),
            T::Reserved(k) => Err(err(self.span(), format!("`{k}` is reserved for compile-time code, which comes in a later version of Wisp"))),
            _ => Err(self.unexpected(what)),
        }
    }
    fn end_line(&mut self) -> R<()> {
        match self.peek() {
            T::Newline => {
                self.bump();
                Ok(())
            }
            T::Eof | T::Dedent => Ok(()),
            _ => Err(self.unexpected("end of line")),
        }
    }
    fn enter(&mut self) -> R<()> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(err(self.span(), "code is nested too deeply").note(format!("the limit is {MAX_DEPTH} levels")));
        }
        Ok(())
    }
    fn leave(&mut self) {
        self.depth -= 1;
    }
    fn next_id(&mut self) -> Id {
        *self.ids += 1;
        *self.ids
    }

    /// `NEWLINE INDENT item+ DEDENT`. `owner` is the line that opens the block.
    fn block(&mut self, owner: Span, mut item: impl FnMut(&mut Self) -> R<()>) -> R<()> {
        if !matches!(self.peek(), T::Newline) {
            return Err(self.unexpected("end of line"));
        }
        self.bump();
        if !matches!(self.peek(), T::Indent) {
            return Err(err(owner, "expected an indented block after this line"));
        }
        self.bump();
        self.enter()?;
        while !matches!(self.peek(), T::Dedent | T::Eof) {
            item(self)?;
        }
        self.leave();
        self.bump();
        Ok(())
    }

    fn stmt_block(&mut self, owner: Span) -> R<Vec<Stmt>> {
        let mut out = vec![];
        self.block(owner, |p| {
            out.push(p.stmt()?);
            Ok(())
        })?;
        Ok(out)
    }

    fn view_block(&mut self, owner: Span) -> R<Vec<View>> {
        let mut out = vec![];
        self.block(owner, |p| {
            out.push(p.view_item()?);
            Ok(())
        })?;
        Ok(out)
    }

    fn props_block(&mut self, owner: Span) -> R<Vec<Prop>> {
        let mut out = vec![];
        self.block(owner, |p| {
            let (name, span) = p.ident("a property name")?;
            p.expect_op(":")?;
            let value = p.expr()?;
            p.end_line()?;
            out.push(Prop { name, value, span });
            Ok(())
        })?;
        Ok(out)
    }

    // ---- top level ----

    fn file(&mut self) -> R<File> {
        let mut f = File::empty();
        // 0: imports and externs, 1: app, root line and themes, 2: widget and helpers, 3: tests, 4: after styles
        let mut stage = 0;
        loop {
            // `extern` and `app` are not keywords, so they stay usable as names elsewhere.
            let kw = match (self.peek(), self.peek_n(1)) {
                (T::Newline, _) => {
                    self.bump();
                    continue;
                }
                (T::Eof, _) => break,
                (T::Kw(k), _) => Some(*k),
                (T::Ident(s), T::Str(_)) if s == "extern" => Some("extern"),
                (T::Ident(s), T::Newline) if s == "app" => Some("app"),
                (T::Op("@"), _) => Some("@"),
                _ => None,
            };
            if stage == 4 {
                return Err(err(self.span(), "the `styles` block must be the last thing in the file"));
            }
            if stage == 3 && !matches!(kw, Some("test" | "styles")) {
                return Err(err(self.span(), "`test` blocks come after the widget and its helpers")
                    .note("only more tests and the `styles` block may follow a test"));
            }
            match kw {
                Some("import") => {
                    if stage > 0 {
                        return Err(err(self.span(), "imports must come first in the file"));
                    }
                    f.imports.push(self.import()?);
                }
                Some("extern") => {
                    if stage > 0 {
                        return Err(err(self.span(), "`extern` blocks must come right after the imports"));
                    }
                    f.externs.push(self.extern_block()?);
                }
                Some("app") => {
                    if stage > 1 {
                        return Err(err(self.span(), "the `app` block must come before the widget and its helpers"));
                    }
                    if f.app.is_some() {
                        return Err(err(self.span(), "a file can have only one `app` block"));
                    }
                    stage = 1;
                    let start = self.bump().span;
                    let props = self.props_block(start)?;
                    f.app = Some(App { props, span: start });
                }
                Some("@") => {
                    if stage > 1 {
                        return Err(err(self.span(), "the root line `@Name` must come right after the imports")
                            .note("@ invocations inside the app belong in a widget's view"));
                    }
                    let at = self.bump().span;
                    let (name, nspan) = self.ident("a widget name after `@`")?;
                    if !matches!(self.peek(), T::Newline | T::Eof) {
                        return Err(err(self.span(), "the root line takes no arguments")
                            .note("give the root widget's parameters default values instead"));
                    }
                    self.end_line()?;
                    if f.root.is_some() {
                        return Err(err(at, "a file can have only one root line"));
                    }
                    stage = 1;
                    f.root = Some((name, at.to(nspan)));
                }
                Some("test") => {
                    stage = 3;
                    let start = self.bump().span;
                    let (name, _) = self.plain_string("a test name", "a test name string, like \"adds numbers\"")?;
                    let body = self.stmt_block(start)?;
                    f.tests.push(TestDecl { name, body, span: start });
                }
                Some("theme") => {
                    if stage > 1 {
                        return Err(err(self.span(), "`theme` blocks must come before the widget and its helpers"));
                    }
                    stage = 1;
                    let start = self.bump().span;
                    let name = match self.peek().clone() {
                        T::Ident(s) => {
                            self.bump();
                            Some(s)
                        }
                        _ => None,
                    };
                    let tokens = self.props_block(start)?;
                    f.themes.push(Theme { name, tokens, span: start });
                }
                Some("styles") => {
                    stage = 4;
                    let start = self.bump().span;
                    let mut rules = vec![];
                    self.block(start, |p| {
                        let (id, span) = p.ident("an id")?;
                        let props = p.props_block(span)?;
                        rules.push(StyleRule { id, props, span });
                        Ok(())
                    })?;
                    f.styles = Some(Styles { rules, span: start });
                }
                _ => {
                    stage = 2;
                    self.top_item(&mut f)?;
                }
            }
        }
        Ok(f)
    }

    /// A string literal without interpolation, such as a file path.
    fn plain_string(&mut self, what: &str, example: &str) -> R<(String, Span)> {
        let s = match self.peek().clone() {
            T::Str(parts) => match parts.as_slice() {
                [StrPart::Lit(s)] => s.clone(),
                [] => String::new(),
                _ => return Err(err(self.span(), format!("{what} must be a plain string"))),
            },
            _ => return Err(self.unexpected(example)),
        };
        Ok((s, self.bump().span))
    }

    fn import(&mut self) -> R<Import> {
        let start = self.bump().span;
        let (path, pspan) = self.plain_string("an import path", "a directory path string, like \"./ui\"")?;
        let alias = if self.at_kw("as") {
            self.bump();
            Some(self.ident("a name after `as`")?.0)
        } else {
            None
        };
        self.end_line()?;
        Ok(Import { path, alias, span: start.to(pspan) })
    }

    fn extern_block(&mut self) -> R<Extern> {
        let start = self.bump().span;
        let (path, pspan) = self.plain_string("an extern path", "a JavaScript file path, like \"./host/fs.js\"")?;
        let (mut fns, mut widgets) = (vec![], vec![]);
        self.block(start, |p| {
            match p.peek() {
                T::Kw("fn") => {
                    let s = p.bump().span;
                    let (name, nspan) = p.ident("a function name")?;
                    p.expect_op("(")?;
                    let params = p.params_until_close()?;
                    let ret = if p.eat_op("->") { Some(p.ty()?) } else { None };
                    if matches!(p.peek(), T::Newline) && matches!(p.peek_n(1), T::Indent) {
                        return Err(err(s, "an extern `fn` has no body").note("its body is the JavaScript function of the same name"));
                    }
                    p.end_line()?;
                    fns.push(FnDecl { name, params, ret, body: vec![], is_static: false, span: s.to(nspan) });
                }
                T::Kw("widget") => {
                    let s = p.bump().span;
                    let (name, nspan) = p.ident("a widget name")?;
                    let params = if p.eat_op("(") { p.params_until_close()? } else { vec![] };
                    p.end_line()?;
                    widgets.push(ExternWidget { name, params, span: s.to(nspan) });
                }
                _ => return Err(p.unexpected("`fn` or `widget`")),
            }
            Ok(())
        })?;
        Ok(Extern { path, fns, widgets, span: start.to(pspan) })
    }

    fn top_item(&mut self, f: &mut File) -> R<()> {
        match self.peek() {
            T::Kw("widget") | T::Kw("hidden") => {
                let w = self.widget()?;
                f.widgets.push(w);
            }
            T::Kw("enum") => {
                let e = self.enum_decl()?;
                f.items.push(Item::Enum(e));
            }
            T::Kw("fn") => {
                let d = self.fn_decl(false)?;
                f.items.push(Item::Fn(d));
            }
            T::Kw("class") => {
                let c = self.class()?;
                f.items.push(Item::Class(c));
            }
            T::Kw("const") | T::Kw("let") => {
                let v = self.var_decl()?;
                self.end_line()?;
                f.items.push(Item::Var(v));
            }
            T::Kw("print") => {
                self.bump();
                let e = self.expr()?;
                self.end_line()?;
                f.items.push(Item::Print(e));
            }
            T::Kw("var") => {
                return Err(err(self.span(), "`var` declares reactive state and belongs inside the widget")
                    .note("use `let` or `const` for a file-level value"))
            }
            T::Kw("static") => return Err(err(self.span(), "`static fn` belongs inside the widget")),
            _ => return Err(self.unexpected("a declaration (`widget`, `fn`, `class`, `enum`, `const`, `let` or `print`)")),
        }
        Ok(())
    }

    // ---- widgets and views ----

    fn widget(&mut self) -> R<Widget> {
        let start = self.span();
        let hidden = self.at_kw("hidden");
        if hidden {
            self.bump();
            if !self.at_kw("widget") {
                return Err(self.unexpected("`widget` after `hidden`"));
            }
        }
        self.bump();
        let (name, nspan) = self.ident("a widget name")?;
        let params = if self.eat_op("(") { self.params_until_close()? } else { vec![] };
        let mut w = Widget {
            hidden,
            name,
            params,
            vars: vec![],
            fns: vec![],
            classes: vec![],
            enums: vec![],
            view: vec![],
            span: start.to(nspan),
        };
        let mut vars = vec![];
        let mut fns = vec![];
        let mut view = vec![];
        let mut classes = vec![];
        let mut enums = vec![];
        self.block(start, |p| {
            match p.peek() {
                T::Kw("class") => classes.push(p.class()?),
                T::Kw("enum") => enums.push(p.enum_decl()?),
                T::Kw("var") | T::Kw("let") | T::Kw("const") => {
                    vars.push(p.var_decl()?);
                    p.end_line()?;
                }
                T::Kw("fn") => fns.push(p.fn_decl(false)?),
                T::Kw("static") => {
                    p.bump();
                    if !p.at_kw("fn") {
                        return Err(p.unexpected("`fn` after `static`"));
                    }
                    fns.push(p.fn_decl(true)?);
                }
                T::Kw("print") => {
                    return Err(err(p.span(), "`print` cannot be used directly in a widget body")
                        .note("put it in a `fn`, an event clause, or at the top level of the file"))
                }
                _ => view.push(p.view_item()?),
            }
            Ok(())
        })?;
        w.vars = vars;
        w.fns = fns;
        w.view = view;
        w.classes = classes;
        w.enums = enums;
        Ok(w)
    }

    fn enum_decl(&mut self) -> R<EnumDecl> {
        let start = self.bump().span;
        let (name, nspan) = self.ident("an enum name")?;
        let mut cases: Vec<Case> = vec![];
        self.block(start, |p| {
            let (cname, cspan) = p.ident("a case name")?;
            let fields = if p.eat_op("(") { p.params_until_close()? } else { vec![] };
            if let Some(f) = fields.iter().find(|f| f.default.is_some()) {
                return Err(err(f.span, "enum case fields cannot have default values"));
            }
            p.end_line()?;
            cases.push(Case { name: cname, fields, span: cspan });
            Ok(())
        })?;
        Ok(EnumDecl { name, cases, span: start.to(nspan) })
    }

    fn view_item(&mut self) -> R<View> {
        self.enter()?;
        let v = match self.peek() {
            T::Op("@") => View::Invoke(self.invoke()?),
            T::Kw("show") | T::Kw("hide") => {
                let tok = self.bump();
                let negate = tok.t == T::Kw("hide");
                let cond = self.expr()?;
                let then = self.view_block(tok.span)?;
                let els = if self.at_kw("else") {
                    let s = self.bump().span;
                    self.view_block(s)?
                } else {
                    vec![]
                };
                View::Show { negate, cond, then, els, span: tok.span }
            }
            T::Kw("for") => {
                let start = self.bump().span;
                let (var, _) = self.ident("a loop variable name")?;
                self.expect_kw("in")?;
                let iter = self.expr()?;
                if self.at_op(",") {
                    return Err(err(self.span(), "a view `for` takes no `key:` argument")
                        .note("objects match by identity; to keep rows stable for repeated plain values, wrap them in a class"));
                }
                let body = self.view_block(start)?;
                View::For { var, iter, body, span: start }
            }
            T::Ident(k) if EVENTS.contains(&k.as_str()) && matches!(self.peek_n(1), T::Ident(_) | T::Newline | T::Str(_)) => {
                let event = *EVENTS.iter().find(|e| **e == k).unwrap();
                let start = self.bump().span;
                let combo = if event == "key" && matches!(self.peek(), T::Str(_)) {
                    Some(self.plain_string("a key combination", "a key combination, like \"ctrl+s\"")?)
                } else {
                    None
                };
                let param = match self.peek().clone() {
                    T::Ident(s) if combo.is_none() => Some((s, self.bump().span)),
                    _ => None,
                };
                let body = self.stmt_block(start)?;
                View::Handler { event, param, combo, body, span: start }
            }
            T::Kw("if") => {
                return Err(err(self.span(), "`if` cannot contain @ invocations")
                    .note("use `show cond` to display widgets conditionally, and put logic in a `fn`"))
            }
            _ => return Err(self.unexpected("`@`, `show`, `hide`, `for` or an event clause")),
        };
        self.leave();
        Ok(v)
    }

    fn invoke(&mut self) -> R<Invoke> {
        let start = self.bump().span;
        let (mut name, mut target_span) = self.ident("a widget name after `@`")?;
        while self.eat_op(".") {
            let (part, ps) = self.ident("a widget name after `.`")?;
            name = format!("{name}.{part}");
            target_span = target_span.to(ps);
        }
        let mut args: Vec<Arg> = vec![];
        if !matches!(self.peek(), T::Newline | T::Eof | T::Dedent) {
            loop {
                let arg = if matches!(self.peek(), T::Ident(_)) && *self.peek_n(1) == T::Op(":") {
                    let (n, s) = self.ident("an argument name")?;
                    self.bump();
                    Arg { name: Some((n, s)), value: self.expr()? }
                } else {
                    let value = self.expr()?;
                    if args.iter().any(|a| a.name.is_some()) {
                        return Err(err(value.span, "positional arguments must come before named ones"));
                    }
                    Arg { name: None, value }
                };
                args.push(arg);
                if !self.eat_op(",") {
                    break;
                }
            }
        }
        let end = self.prev;
        let body = if matches!(self.peek(), T::Newline) && matches!(self.peek_n(1), T::Indent) {
            self.view_block(start)?
        } else {
            self.end_line()?;
            vec![]
        };
        let target = if name == "children" { None } else { Some(name) };
        Ok(Invoke { id: self.next_id(), target, target_span, args, body, span: start.to(end) })
    }

    // ---- declarations ----

    fn var_decl(&mut self) -> R<VarDecl> {
        let tok = self.bump();
        let kind = match tok.t {
            T::Kw("var") => VarKind::Var,
            T::Kw("let") => VarKind::Let,
            _ => VarKind::Const,
        };
        let (name, nspan) = self.ident("a variable name")?;
        let ty = if self.eat_op(":") { Some(self.ty()?) } else { None };
        let init = if self.eat_op("=") { Some(self.expr()?) } else { None };
        Ok(VarDecl { id: self.next_id(), kind, name, ty, init, span: tok.span.to(nspan) })
    }

    fn fn_decl(&mut self, is_static: bool) -> R<FnDecl> {
        let start = self.expect_kw("fn")?;
        let (name, nspan) = self.ident("a function name")?;
        self.expect_op("(")?;
        let params = self.params_until_close()?;
        let ret = if self.eat_op("->") { Some(self.ty()?) } else { None };
        let body = self.stmt_block(start)?;
        Ok(FnDecl { name, params, ret, body, is_static, span: start.to(nspan) })
    }

    /// Parameters after `(`, through the closing `)`.
    fn params_until_close(&mut self) -> R<Vec<Param>> {
        let mut out = vec![];
        while !self.eat_op(")") {
            let (name, span) = self.ident("a parameter name")?;
            if !self.at_op(":") {
                return Err(self.unexpected("`:`").note("parameters need a type, like `count: int`"));
            }
            self.bump();
            let ty = self.ty()?;
            let default = if self.eat_op("=") { Some(self.expr()?) } else { None };
            out.push(Param { name, ty, default, span });
            if !self.at_op(")") {
                self.expect_op(",")?;
            }
        }
        Ok(out)
    }

    fn ty(&mut self) -> R<TypeExpr> {
        self.enter()?;
        let t = if self.at_kw("fn") {
            let start = self.bump().span;
            self.expect_op("(")?;
            let mut params = vec![];
            while !self.eat_op(")") {
                params.push(self.ty()?);
                if !self.at_op(")") {
                    self.expect_op(",")?;
                }
            }
            self.expect_op("->")?;
            let ret = Box::new(self.ty()?);
            TypeExpr::Fn { params, ret, span: start.to(self.prev) }
        } else {
            // `widget` is a keyword and also the type of widget values
            let (mut name, mut span) = if self.at_kw("widget") {
                ("widget".to_string(), self.bump().span)
            } else {
                self.ident("a type")?
            };
            // a type declared in a widget: `Ast.Expr`
            while self.at_op(".") && matches!(self.peek_n(1), T::Ident(_)) {
                self.bump();
                let (part, ps) = self.ident("a type name")?;
                name = format!("{name}.{part}");
                span = span.to(ps);
            }
            let mut args = vec![];
            if self.eat_op("<") {
                loop {
                    args.push(self.ty()?);
                    if !self.eat_op(",") {
                        break;
                    }
                }
                if self.at_op(">=") {
                    return Err(err(self.span(), "put a space between `>` and `=`"));
                }
                if self.at_op(">>") {
                    // `list<list<int>>`: take one `>` and leave the other
                    let i = self.i;
                    self.t[i].t = T::Op(">");
                    self.t[i].span.col += 1;
                    self.t[i].span.offset += 1;
                    self.t[i].span.len = 1;
                    self.prev = self.t[i].span;
                } else {
                    self.expect_op(">")?;
                }
            }
            let nullable = self.eat_op("?");
            TypeExpr::Named { name, args, nullable, span: span.to(self.prev) }
        };
        self.leave();
        Ok(t)
    }

    fn class(&mut self) -> R<ClassDecl> {
        let start = self.bump().span;
        let (name, nspan) = self.ident("a class name")?;
        let parent = if self.at_kw("extends") {
            self.bump();
            Some(self.ident("a class name after `extends`")?)
        } else {
            None
        };
        let mut c = ClassDecl {
            name,
            parent,
            fields: vec![],
            ctor: None,
            methods: vec![],
            getters: vec![],
            setters: vec![],
            span: start.to(nspan),
        };
        let (mut fields, mut ctor, mut methods, mut getters, mut setters) = (vec![], None, vec![], vec![], vec![]);
        self.block(start, |p| {
            match p.peek() {
                T::Kw("construct") => {
                    let s = p.bump().span;
                    if ctor.is_some() {
                        return Err(err(s, "a class can have only one `construct`"));
                    }
                    p.expect_op("(")?;
                    let params = p.params_until_close()?;
                    let body = p.stmt_block(s)?;
                    ctor = Some(FnDecl { name: "construct".into(), params, ret: None, body, is_static: false, span: s });
                }
                T::Kw("fn") => methods.push(p.fn_decl(false)?),
                T::Kw("static") => {
                    p.bump();
                    if !p.at_kw("fn") {
                        return Err(p.unexpected("`fn` after `static`"));
                    }
                    methods.push(p.fn_decl(true)?);
                }
                T::Kw("get") => {
                    let s = p.bump().span;
                    let (name, ns) = p.ident("a getter name")?;
                    p.expect_op("->")?;
                    let ret = Some(p.ty()?);
                    let body = p.stmt_block(s)?;
                    getters.push(FnDecl { name, params: vec![], ret, body, is_static: false, span: s.to(ns) });
                }
                T::Kw("set") => {
                    let s = p.bump().span;
                    let (name, ns) = p.ident("a setter name")?;
                    p.expect_op("(")?;
                    let params = p.params_until_close()?;
                    if params.len() != 1 {
                        return Err(err(s.to(ns), "a setter takes exactly one parameter"));
                    }
                    let body = p.stmt_block(s)?;
                    setters.push(FnDecl { name, params, ret: None, body, is_static: false, span: s.to(ns) });
                }
                T::Kw("var") | T::Kw("let") | T::Kw("const") => {
                    fields.push(p.var_decl()?);
                    p.end_line()?;
                }
                _ => return Err(p.unexpected("a class member (`var`, `fn`, `construct`, `get`, `set` or `static fn`)")),
            }
            Ok(())
        })?;
        c.fields = fields;
        c.ctor = ctor;
        c.methods = methods;
        c.getters = getters;
        c.setters = setters;
        Ok(c)
    }

    // ---- statements ----

    fn stmt(&mut self) -> R<Stmt> {
        self.enter()?;
        let start = self.span();
        let kind = match self.peek() {
            T::Kw("var") | T::Kw("let") | T::Kw("const") => {
                let v = self.var_decl()?;
                self.end_line()?;
                StmtKind::Var(v)
            }
            T::Kw("fn") => StmtKind::Fn(self.fn_decl(false)?),
            T::Kw("if") => self.if_stmt()?,
            T::Kw("while") => {
                self.bump();
                let cond = self.expr()?;
                StmtKind::While(cond, self.stmt_block(start)?)
            }
            T::Kw("for") => {
                self.bump();
                let (var, _) = self.ident("a loop variable name")?;
                self.expect_kw("in")?;
                let iter = self.expr()?;
                StmtKind::For(var, iter, self.stmt_block(start)?)
            }
            T::Kw("return") => {
                self.bump();
                let value = if matches!(self.peek(), T::Newline | T::Dedent | T::Eof) { None } else { Some(self.expr()?) };
                self.end_line()?;
                StmtKind::Return(value)
            }
            T::Kw("print") => {
                self.bump();
                let e = self.expr()?;
                self.end_line()?;
                StmtKind::Print(e)
            }
            T::Kw(k @ ("break" | "continue")) => {
                let k = *k;
                self.bump();
                self.end_line()?;
                if k == "break" {
                    StmtKind::Break
                } else {
                    StmtKind::Continue
                }
            }
            T::Kw("assert") => {
                self.bump();
                let cond = self.expr()?;
                let msg = if self.eat_op(",") { Some(self.expr()?) } else { None };
                self.end_line()?;
                StmtKind::Assert(cond, msg)
            }
            T::Kw("match") => self.match_stmt()?,
            T::Kw("class") | T::Kw("enum") => {
                return Err(err(start, "classes and enums are declared at the top level of a file or in a widget body"))
            }
            T::Op("@") => {
                return Err(err(start, "@ invocations can only appear in a widget's view")
                    .note("to show widgets conditionally use `show`, not `if`"))
            }
            T::Kw("show") | T::Kw("hide") => return Err(err(start, "`show` and `hide` belong in a widget's view, not in code")),
            _ => {
                let e = self.expr()?;
                let k = match self.peek().clone() {
                    T::Op(op @ ("=" | "+=" | "-=" | "*=" | "/=" | "%=")) => {
                        lvalue(&e)?;
                        self.bump();
                        let rhs = self.expr()?;
                        StmtKind::Assign(e, op, rhs)
                    }
                    T::Op(op @ ("++" | "--")) => {
                        lvalue(&e)?;
                        self.bump();
                        StmtKind::Step(e, op)
                    }
                    _ => StmtKind::Expr(e),
                };
                self.end_line()?;
                k
            }
        };
        self.leave();
        Ok(Stmt { kind, span: start.to(self.prev) })
    }

    fn if_stmt(&mut self) -> R<StmtKind> {
        let start = self.bump().span;
        let cond = self.expr()?;
        let then = self.stmt_block(start)?;
        let els = if self.at_kw("else") {
            let s = self.bump().span;
            if self.at_kw("if") {
                let k = self.if_stmt()?;
                vec![Stmt { kind: k, span: s.to(self.prev) }]
            } else {
                self.stmt_block(s)?
            }
        } else {
            vec![]
        };
        Ok(StmtKind::If(cond, then, els))
    }

    fn match_stmt(&mut self) -> R<StmtKind> {
        let start = self.bump().span;
        let subject = self.expr()?;
        let mut arms: Vec<Arm> = vec![];
        let mut els: Option<Vec<Stmt>> = None;
        self.block(start, |p| {
            if els.is_some() {
                return Err(err(p.span(), "the `else` arm must be the last arm of a `match`"));
            }
            if p.at_kw("else") {
                let s = p.bump().span;
                els = Some(p.stmt_block(s)?);
                return Ok(());
            }
            let s = p.span();
            let mut pats = vec![p.pattern()?];
            while p.eat_op(",") {
                pats.push(p.pattern()?);
            }
            let body = p.stmt_block(s)?;
            arms.push(Arm { pats, body, span: s });
            Ok(())
        })?;
        Ok(StmtKind::Match(subject, arms, els))
    }

    fn pattern(&mut self) -> R<Pattern> {
        let s = self.span();
        match self.peek().clone() {
            T::Int(n) => {
                self.bump();
                Ok(Pattern::Int(n, s))
            }
            T::Op("-") if matches!(self.peek_n(1), T::Int(_)) => {
                self.bump();
                let T::Int(n) = self.bump().t else { unreachable!() };
                Ok(Pattern::Int(-n, s.to(self.prev)))
            }
            T::Str(_) => {
                let (text, sp) = self.plain_string("a string pattern", "a string")?;
                Ok(Pattern::Str(text, sp))
            }
            T::Ident(_) => {
                let (mut name, mut span) = self.ident("a case name")?;
                // `Token.Ident(n)`: the enum name may be written
                while self.at_op(".") {
                    self.bump();
                    let (part, ps) = self.ident("a case name")?;
                    name = part;
                    span = span.to(ps);
                }
                let binds = if self.eat_op("(") {
                    let mut bs = vec![];
                    while !self.eat_op(")") {
                        let (b, bs_span) = self.ident("a name to bind, or `_`")?;
                        bs.push(if b == "_" { None } else { Some((b, bs_span)) });
                        if !self.at_op(")") {
                            self.expect_op(",")?;
                        }
                    }
                    Some(bs)
                } else {
                    None
                };
                Ok(Pattern::Case { name, binds, span: span.to(self.prev) })
            }
            _ => Err(self.unexpected("a pattern: a case name, a number or a string")),
        }
    }

    // ---- expressions ----

    fn mk(&mut self, kind: ExprKind, span: Span) -> Expr {
        Expr { id: self.next_id(), kind, span }
    }

    pub fn expr(&mut self) -> R<Expr> {
        self.enter()?;
        if self.at_kw("try") {
            let s = self.bump().span;
            let inner = self.expr()?;
            let span = s.to(inner.span);
            self.leave();
            return Ok(self.mk(ExprKind::Try(Box::new(inner)), span));
        }
        let c = self.binary(0)?;
        let e = if self.eat_op("?") {
            let a = self.expr()?;
            self.expect_op(":")?;
            let b = self.expr()?;
            let span = c.span.to(b.span);
            self.mk(ExprKind::Ternary(Box::new(c), Box::new(a), Box::new(b)), span)
        } else {
            c
        };
        self.leave();
        Ok(e)
    }

    fn binop(&self) -> Option<(&'static str, u8)> {
        Some(match self.peek() {
            T::Kw("or") => ("or", 1),
            T::Kw("and") => ("and", 2),
            T::Kw("is") => ("is", 3),
            T::Kw("in") => ("in", 3),
            T::Op(o @ ("<" | "<=" | ">" | ">=" | "==" | "!=")) => (o, 3),
            T::Op("|") => ("|", 4),
            T::Op("^") => ("^", 5),
            T::Op("&") => ("&", 6),
            T::Op(o @ ("<<" | ">>")) => (o, 7),
            T::Op("..") => ("..", 8),
            T::Op(o @ ("+" | "-")) => (o, 9),
            T::Op(o @ ("*" | "/" | "%")) => (o, 10),
            T::Op("**") => ("**", 11),
            _ => return None,
        })
    }

    fn binary(&mut self, min: u8) -> R<Expr> {
        let mut lhs = self.unary()?;
        while let Some((op, prec)) = self.binop() {
            if prec < min {
                break;
            }
            self.bump();
            // `**` is right-associative; the rest are left-associative.
            let rhs = self.binary(if op == "**" { prec } else { prec + 1 })?;
            let span = lhs.span.to(rhs.span);
            lhs = self.mk(ExprKind::Binary(op, Box::new(lhs), Box::new(rhs)), span);
        }
        Ok(lhs)
    }

    fn unary(&mut self) -> R<Expr> {
        self.enter()?;
        let e = match self.peek() {
            T::Kw("not") | T::Op("-") => {
                let tok = self.bump();
                let op = if tok.t == T::Kw("not") { "not" } else { "-" };
                let operand = self.unary()?;
                let span = tok.span.to(operand.span);
                self.mk(ExprKind::Unary(op, Box::new(operand)), span)
            }
            _ => {
                let p = self.primary()?;
                self.postfix(p)?
            }
        };
        self.leave();
        Ok(e)
    }

    fn postfix(&mut self, mut e: Expr) -> R<Expr> {
        loop {
            if self.eat_op("(") {
                let mut args = vec![];
                while !self.eat_op(")") {
                    if matches!(self.peek(), T::Ident(_)) && *self.peek_n(1) == T::Op(":") {
                        return Err(err(self.span(), "named arguments are only supported in @ invocations"));
                    }
                    args.push(self.expr()?);
                    if !self.at_op(")") {
                        self.expect_op(",")?;
                    }
                }
                let span = e.span.to(self.prev);
                e = self.mk(ExprKind::Call(Box::new(e), args), span);
            } else if self.eat_op(".") {
                let name = match self.peek().clone() {
                    T::Ident(s) => s,
                    T::Kw(k) => k.to_string(),
                    _ => return Err(self.unexpected("a member name after `.`")),
                };
                self.bump();
                let span = e.span.to(self.prev);
                e = self.mk(ExprKind::Member(Box::new(e), name), span);
            } else if self.eat_op("[") {
                let idx = self.expr()?;
                self.expect_op("]")?;
                let span = e.span.to(self.prev);
                e = self.mk(ExprKind::Index(Box::new(e), Box::new(idx)), span);
            } else {
                return Ok(e);
            }
        }
    }

    fn primary(&mut self) -> R<Expr> {
        let tok = self.bump();
        let s = tok.span;
        let kind = match tok.t {
            T::Int(n) => ExprKind::Int(n),
            T::Float(f) => ExprKind::Float(f),
            T::Color(c) => ExprKind::Color(c),
            T::Ident(n) => ExprKind::Name(n),
            T::Kw("true") => ExprKind::Bool(true),
            T::Kw("false") => ExprKind::Bool(false),
            T::Kw("null") => ExprKind::Null,
            T::Kw("this") => ExprKind::This,
            T::Kw("super") => ExprKind::Super,
            T::Kw("theme") => {
                self.expect_op(".")?;
                let (name, _) = self.ident("a theme token name")?;
                ExprKind::Theme(name)
            }
            T::Str(parts) => {
                let mut segs = vec![];
                for part in parts {
                    segs.push(match part {
                        StrPart::Lit(l) => StrSeg::Lit(l),
                        StrPart::Code(toks) => {
                            let mut sub = P { t: toks, i: 0, depth: self.depth, ids: &mut *self.ids, prev: s };
                            let e = sub.expr()?;
                            if !matches!(sub.peek(), T::Eof) {
                                return Err(sub.unexpected("`}` to end the interpolation"));
                            }
                            StrSeg::Expr(e)
                        }
                    });
                }
                ExprKind::Str(segs)
            }
            T::Op("[") => {
                let mut items = vec![];
                while !self.eat_op("]") {
                    items.push(self.expr()?);
                    if !self.at_op("]") {
                        self.expect_op(",")?;
                    }
                }
                ExprKind::List(items)
            }
            T::Op("{") => {
                let mut entries = vec![];
                while !self.eat_op("}") {
                    let (k, ks) = self.ident("a key name")?;
                    let v = if self.eat_op(":") { self.expr()? } else { self.mk(ExprKind::Name(k.clone()), ks) };
                    entries.push((k, v));
                    if !self.at_op("}") {
                        self.expect_op(",")?;
                    }
                }
                ExprKind::Map(entries)
            }
            T::Op("(") => {
                // Lambda if `(` is followed by `)` or `IDENT :` (docs/grammar.md, 6.1).
                let lambda = self.at_op(")") || (matches!(self.peek(), T::Ident(_)) && *self.peek_n(1) == T::Op(":"));
                if lambda {
                    let params = self.params_until_close()?;
                    self.expect_op("=>")?;
                    let body = self.expr()?;
                    let span = s.to(body.span);
                    return Ok(self.mk(ExprKind::Lambda(params, Box::new(body)), span));
                }
                let inner = self.expr()?;
                self.expect_op(")")?;
                return Ok(inner);
            }
            T::Reserved(k) => {
                return Err(err(s, format!("`{k}` is reserved for compile-time code, which comes in a later version of Wisp")));
            }
            other => {
                return Err(err(s, format!("expected an expression, found {}", describe(&other))));
            }
        };
        Ok(self.mk(kind, s.to(self.prev)))
    }
}

fn lvalue(e: &Expr) -> R<()> {
    match e.kind {
        ExprKind::Name(_) | ExprKind::Member(..) | ExprKind::Index(..) => Ok(()),
        _ => Err(err(e.span, "cannot assign to this expression").note("only names, fields and list or map elements can be assigned")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::lex;

    fn parse_src(src: &str) -> R<File> {
        let mut ids = 0;
        parse(lex(src, 0)?, &mut ids)
    }

    fn sexp(e: &Expr) -> String {
        match &e.kind {
            ExprKind::Int(n) => n.to_string(),
            ExprKind::Name(n) => n.clone(),
            ExprKind::Binary(op, a, b) => format!("({} {op} {})", sexp(a), sexp(b)),
            ExprKind::Unary(op, a) => format!("({op} {})", sexp(a)),
            ExprKind::Ternary(c, a, b) => format!("({} ? {} : {})", sexp(c), sexp(a), sexp(b)),
            ExprKind::Lambda(ps, b) => format!("(lambda {} {})", ps.len(), sexp(b)),
            ExprKind::Call(f, args) => format!("{}({})", sexp(f), args.iter().map(sexp).collect::<Vec<_>>().join(", ")),
            ExprKind::Member(o, n) => format!("{}.{n}", sexp(o)),
            ExprKind::Theme(n) => format!("theme.{n}"),
            ExprKind::Index(o, i) => format!("{}[{}]", sexp(o), sexp(i)),
            other => format!("{other:?}"),
        }
    }

    fn expr_of(src: &str) -> String {
        let f = parse_src(&format!("const x = {src}\n")).unwrap();
        let Item::Var(v) = &f.items[0] else { panic!() };
        sexp(v.init.as_ref().unwrap())
    }

    fn parse_err(src: &str) -> String {
        parse_src(src).unwrap_err().msg
    }

    #[test]
    fn precedence() {
        assert_eq!(expr_of("1 + 2 * 3 ** 2"), "(1 + (2 * (3 ** 2)))");
        assert_eq!(expr_of("2 ** 3 ** 2"), "(2 ** (3 ** 2))");
        assert_eq!(expr_of("-2 ** 2"), "((- 2) ** 2)");
        assert_eq!(expr_of("a or b and c == d"), "(a or (b and (c == d)))");
        assert_eq!(expr_of("not a == b"), "((not a) == b)");
        assert_eq!(expr_of("a - b - c"), "((a - b) - c)");
        assert_eq!(expr_of("a ? b : c ? d : e"), "(a ? b : (c ? d : e))");
        assert_eq!(expr_of("x in xs and y is null"), "((x in xs) and (y is Null))");
    }

    #[test]
    fn postfix_and_lambda() {
        assert_eq!(expr_of("a.b(c)[0].d"), "a.b(c)[0].d");
        assert_eq!(expr_of("(x: int) => x + 1"), "(lambda 1 (x + 1))");
        assert_eq!(expr_of("() => 1"), "(lambda 0 1)");
        assert_eq!(expr_of("(a + b) * c"), "((a + b) * c)");
        assert_eq!(expr_of("theme.primary"), "theme.primary");
    }

    #[test]
    fn widget_view() {
        let src = "widget C(start: int = 0)\n  var n = start\n  @column spacing: 4\n    @text \"n\", size: 2\n    @button \"+\"\n      click\n        n += 1\n    show n > 9\n      @text \"big\"\n    else\n      @text \"small\"\n    for x in xs\n      @text x\n";
        let f = parse_src(src).unwrap();
        let w = &f.widgets[0];
        assert_eq!(w.params.len(), 1);
        assert_eq!(w.vars.len(), 1);
        let View::Invoke(col) = &w.view[0] else { panic!() };
        assert_eq!(col.target.as_deref(), Some("column"));
        assert_eq!(col.body.len(), 4);
        assert!(matches!(&col.body[1], View::Invoke(b) if matches!(b.body[0], View::Handler { event: "click", .. })));
        assert!(matches!(&col.body[2], View::Show { els, .. } if els.len() == 1));
        assert!(matches!(&col.body[3], View::For { .. }));
    }

    #[test]
    fn file_order_and_styles() {
        let f = parse_src("import \"./a\" as B\ntheme\n  gap: 8\nwidget A\n  @B\nstyles\n  x\n    size: 2\n").unwrap();
        assert_eq!(f.imports[0].alias.as_deref(), Some("B"));
        assert_eq!(f.styles.unwrap().rules[0].props[0].name, "size");
        assert_eq!(parse_err("widget A\n  @text \"a\"\nstyles\n  x\n    size: 2\nfn f()\n  return\n"), "the `styles` block must be the last thing in the file");
        assert_eq!(parse_err("widget A\n  @text \"a\"\nimport \"./b.wsp\"\n"), "imports must come first in the file");
    }

    #[test]
    fn errors() {
        assert_eq!(parse_err("widget A\n  if x\n    @text \"a\"\n"), "`if` cannot contain @ invocations");
        assert_eq!(parse_err("fn f()\n  @text \"a\"\n"), "@ invocations can only appear in a widget's view");
        assert_eq!(parse_err("widget A\n  @text size: 2, \"a\"\n"), "positional arguments must come before named ones");
        assert_eq!(parse_err("fn f()\nx\n"), "expected an indented block after this line");
        assert_eq!(parse_err("fn f(a)\n  return\n"), "expected `:`, found `)`");
        assert_eq!(parse_err("fn f()\n  1 = 2\n"), "cannot assign to this expression");
        assert_eq!(parse_err("var x = 1\n"), "`var` declares reactive state and belongs inside the widget");
    }

    #[test]
    fn ide_additions() {
        let f = parse_src("extern \"./x.js\"
  fn f(a: int) -> string
  widget W(v: string)

app
  name: \"A\"

widget A
  @button \"b\"
    key \"ctrl+s\"
      print 1
").unwrap();
        assert_eq!((f.externs[0].fns[0].name.as_str(), f.externs[0].widgets[0].name.as_str()), ("f", "W"));
        assert_eq!(f.app.as_ref().unwrap().props[0].name, "name");
        let View::Invoke(b) = &f.widgets[0].view[0] else { panic!() };
        assert!(matches!(&b.body[0], View::Handler { event: "key", combo: Some((c, _)), .. } if c == "ctrl+s"));
        // `key`, `app` and `extern` stay usable as names
        assert!(parse_src("fn f(key: int, app: int, extern: int) -> int
  return key + app + extern
").is_ok());
        assert_eq!(parse_err("widget A
  for x in xs, key: x
    @text x
"), "a view `for` takes no `key:` argument");
        assert_eq!(parse_err("widget A
  @text \"a\"
extern \"./x.js\"
  fn f()
"), "`extern` blocks must come right after the imports");
        assert_eq!(parse_err("app
  name: \"a\"
app
  name: \"b\"
"), "a file can have only one `app` block");
        assert_eq!(parse_err("widget A
  @text \"a\"
app
  name: \"b\"
"), "the `app` block must come before the widget and its helpers");
        assert_eq!(parse_err("widget A
  @button \"b\"
    key \"x$y\"
      print 1
"), "a key combination must be a plain string");
    }

    #[test]
    fn deep_nesting_is_rejected() {
        let src = format!("const x = {}1{}\n", "(".repeat(500), ")".repeat(500));
        assert_eq!(parse_err(&src), "code is nested too deeply");
    }

    #[test]
    fn class_members() {
        let src = "class P extends Q\n  var x: int = 0\n  construct(x: int)\n    super(x)\n  get double -> int\n    return x * 2\n  set double(v: int)\n    x = v\n  fn f() -> int\n    return 1\n  static fn g()\n    return\n";
        let f = parse_src(src).unwrap();
        let Item::Class(c) = &f.items[0] else { panic!() };
        assert_eq!((c.fields.len(), c.methods.len(), c.getters.len(), c.setters.len()), (1, 2, 1, 1));
        assert!(c.ctor.is_some());
    }
}
