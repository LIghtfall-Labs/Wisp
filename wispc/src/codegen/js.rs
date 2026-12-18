//! JavaScript for expressions, statements, and views built at runtime.

use super::css;
use super::Gen;
use crate::ast::*;
use crate::elements::{element, Element};
use crate::reactive::{eval, js_num, needs_proxy, Env, Value};
use crate::types::{Res, Ty};

const JS_RESERVED: &[&str] = &[
    "break", "case", "catch", "continue", "debugger", "default", "delete", "do", "finally", "function", "instanceof",
    "new", "switch", "throw", "try", "typeof", "void", "with", "yield", "await", "enum", "export", "implements",
    "interface", "package", "private", "protected", "public", "arguments", "eval", "undefined", "NaN", "Infinity",
];

/// A Wisp name as a JavaScript identifier (`$` cannot appear in Wisp names).
pub fn jid(n: &str) -> String {
    if JS_RESERVED.contains(&n) {
        format!("{n}$")
    } else {
        n.to_string()
    }
}

/// A JavaScript string literal, safe inside an inline `<script>`.
pub fn js_str(s: &str) -> String {
    let mut out = String::from("\"");
    for ch in s.chars() {
        match ch {
            '"' => out += "\\\"",
            '\\' => out += "\\\\",
            '\n' => out += "\\n",
            '\r' => out += "\\r",
            '\t' => out += "\\t",
            '<' => out += "\\u003c",
            '\u{2028}' => out += "\\u2028",
            '\u{2029}' => out += "\\u2029",
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn default_js(t: &Ty) -> String {
    match t {
        Ty::Int | Ty::Float => "0".into(),
        Ty::Str => "\"\"".into(),
        Ty::Bool => "false".into(),
        Ty::List(_) => "[]".into(),
        Ty::Map(..) => "$R.map({})".into(),
        _ => "null".into(),
    }
}

fn pad(ind: usize) -> String {
    "  ".repeat(ind)
}

fn value_js(v: &Value) -> String {
    match v {
        Value::Int(n) => n.to_string(),
        Value::Float(f) => js_num(*f),
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".into(),
        Value::List(xs) => format!("[{}]", xs.iter().map(value_js).collect::<Vec<_>>().join(", ")),
        other => js_str(&other.display()),
    }
}

impl<'a> Gen<'a> {
    fn ty(&self, id: Id) -> Ty {
        self.c.info.types.get(&id).cloned().unwrap_or(Ty::Err)
    }

    fn name_js(&mut self, name: &str, res: &Res, ty: &Ty) -> String {
        match res {
            Res::Local => jid(name),
            Res::Signal | Res::LoopVar => format!("$R.get({})", jid(name)),
            Res::Param => format!("{}()", jid(name)),
            Res::Global(k, real) => {
                if matches!(ty, Ty::WidgetDef(_)) {
                    self.mark_widget(*k);
                } else {
                    self.mark_file(*k);
                }
                format!("{real}${k}")
            }
            Res::WidgetStatic(k) => {
                self.mark_widget(*k);
                format!("{}${k}.{name}", self.c.prog.files[*k].widgets[0].name)
            }
            Res::ThisMember => format!("this.{name}"),
            Res::ClassStatic(k, c) => {
                self.mark_file(*k);
                format!("{c}${k}.{name}")
            }
            Res::NamedColor | Res::Enum => js_str(name),
            Res::Builtin => name.to_string(),
        }
    }

    pub(super) fn expr(&mut self, e: &Expr) -> String {
        match &e.kind {
            ExprKind::Int(n) => n.to_string(),
            ExprKind::Float(f) => js_num(*f),
            ExprKind::Color(h) => js_str(&format!("#{h}")),
            ExprKind::Bool(b) => b.to_string(),
            ExprKind::Null => "null".into(),
            ExprKind::This => "this".into(),
            ExprKind::Super => "super".into(),
            ExprKind::Theme(_) => "\"\"".into(),
            ExprKind::Str(segs) => {
                if let [StrSeg::Lit(s)] = segs.as_slice() {
                    return js_str(s);
                }
                if segs.is_empty() {
                    return "\"\"".into();
                }
                let mut parts = vec![];
                if !matches!(segs[0], StrSeg::Lit(_)) {
                    parts.push("\"\"".to_string());
                }
                for s in segs {
                    parts.push(match s {
                        StrSeg::Lit(l) => js_str(l),
                        StrSeg::Expr(x) => format!("({})", self.expr(x)),
                    });
                }
                format!("({})", parts.join(" + "))
            }
            ExprKind::Name(n) => {
                let res = self.c.info.res.get(&e.id).cloned().unwrap_or(Res::Local);
                self.name_js(n, &res, &self.ty(e.id))
            }
            ExprKind::Unary(op, a) => {
                let a = self.expr(a);
                if *op == "not" {
                    format!("!({a})")
                } else {
                    format!("(-({a}))")
                }
            }
            ExprKind::Binary(op, a, b) => self.binary_js(op, a, b),
            ExprKind::Ternary(c, a, b) => format!("({} ? {} : {})", self.expr(c), self.expr(a), self.expr(b)),
            ExprKind::Call(callee, args) => self.call_js(callee, args),
            ExprKind::Member(obj, name) => {
                let ot = self.ty(obj.id);
                let o = self.expr(obj);
                match ot {
                    Ty::Map(..) if name == "length" => format!("Object.keys({o}).length"),
                    _ => format!("{o}.{name}"),
                }
            }
            ExprKind::Index(obj, idx) => format!("{}[{}]", self.expr(obj), self.expr(idx)),
            ExprKind::List(xs) => {
                let xs: Vec<String> = xs.iter().map(|x| self.expr(x)).collect();
                format!("[{}]", xs.join(", "))
            }
            ExprKind::Map(entries) => {
                let es: Vec<String> = entries.iter().map(|(k, v)| format!("{}: {}", js_str(k), self.expr(v))).collect();
                format!("$R.map({{{}}})", es.join(", "))
            }
            ExprKind::Lambda(params, body) => {
                let ps = self.params_js(params);
                format!("(({ps}) => {})", self.expr(body))
            }
        }
    }

    fn binary_js(&mut self, op: &str, a: &Expr, b: &Expr) -> String {
        if op == "is" {
            let x = self.expr(a);
            return match &b.kind {
                ExprKind::Null => format!("({x} == null)"),
                ExprKind::Name(n) => match n.as_str() {
                    "int" => format!("Number.isInteger({x})"),
                    "float" => format!("(typeof {x} === \"number\")"),
                    "string" | "color" => format!("(typeof {x} === \"string\")"),
                    "bool" => format!("(typeof {x} === \"boolean\")"),
                    _ => format!("({x} instanceof {})", self.expr(b)),
                },
                _ => format!("({x} instanceof {})", self.expr(b)),
            };
        }
        let rt = self.ty(b.id);
        let x = self.expr(a);
        let y = self.expr(b);
        match op {
            "in" => match rt {
                Ty::Map(..) => format!("({x} in {y})"),
                _ => format!("{y}.includes({x})"),
            },
            "==" | "!=" if matches!(a.kind, ExprKind::Null) || matches!(b.kind, ExprKind::Null) => format!("({x} {op} {y})"),
            "==" => format!("({x} === {y})"),
            "!=" => format!("({x} !== {y})"),
            "and" => format!("({x} && {y})"),
            "or" => format!("({x} || {y})"),
            _ => format!("({x} {op} {y})"),
        }
    }

    fn call_js(&mut self, callee: &Expr, args: &[Expr]) -> String {
        let a: Vec<String> = args.iter().map(|x| self.expr(x)).collect();
        let joined = a.join(", ");
        if let ExprKind::Name(n) = &callee.kind {
            if self.c.info.res.get(&callee.id) == Some(&Res::Builtin) {
                let is_str = args.first().is_some_and(|a| self.ty(a.id) == Ty::Str);
                return match (n.as_str(), is_str) {
                    ("int", true) => format!("$R.int({joined})"),
                    ("int", false) => format!("Math.trunc({joined})"),
                    ("float", true) => format!("$R.num({joined})"),
                    ("float", false) => format!("({joined})"),
                    ("after", _) => format!("$R.after({joined})"),
                    ("cancel", _) => format!("clearTimeout({joined})"),
                    ("save" | "load", _) => {
                        self.extras.insert("store");
                        format!("$S.{n}({joined})")
                    }
                    ("download" | "download_zip" | "pick_files", _) => {
                        self.extras.insert("files");
                        let f = match n.as_str() { "download" => "download", "download_zip" => "downloadZip", _ => "pick" };
                        format!("$F.{f}({joined})")
                    }
                    ("wisp_build" | "wisp_fmt", _) => {
                        self.extras.insert("wisp");
                        format!("$W.{}({joined})", &n[5..])
                    }
                    _ => format!("$R.theme({joined})"),
                };
            }
        }
        if let ExprKind::Super = callee.kind {
            return format!("super({joined})");
        }
        if let ExprKind::Member(obj, m) = &callee.kind {
            if let ExprKind::Super = obj.kind {
                return format!("super.{m}({joined})");
            }
            let ot = self.ty(obj.id);
            let o = self.expr(obj);
            let arg = |i: usize| a.get(i).cloned().unwrap_or_default();
            return match (&ot, m.as_str()) {
                (Ty::Str, "upper") => format!("{o}.toUpperCase()"),
                // split/join, not replaceAll: a `$` in the replacement stays literal
                (Ty::Str, "replace") => format!("{o}.split({}).join({})", arg(0), arg(1)),
                (Ty::Str, "lower") => format!("{o}.toLowerCase()"),
                (Ty::Str, "contains") | (Ty::List(_), "contains") => format!("{o}.includes({joined})"),
                (Ty::List(_), "pop") => format!("({o}.pop() ?? null)"),
                (Ty::List(_), "insert") => format!("{o}.splice({}, 0, {})", arg(0), arg(1)),
                (Ty::List(_), "remove_at") => format!("({o}.splice({}, 1)[0] ?? null)", arg(0)),
                (Ty::List(_), "clear") => format!("{o}.splice(0)"),
                (Ty::List(_), "index_of") => format!("{o}.indexOf({joined})"),
                (Ty::Map(..), "has") => format!("({} in {o})", arg(0)),
                (Ty::Map(..), "remove") => format!("delete {o}[{}]", arg(0)),
                (Ty::Map(k, _), "keys") if **k == Ty::Int => format!("Object.keys({o}).map(Number)"),
                (Ty::Map(..), "keys") => format!("Object.keys({o})"),
                (Ty::Map(..), "values") => format!("Object.values({o})"),
                _ => format!("{o}.{m}({joined})"),
            };
        }
        let ct = self.ty(callee.id);
        let f = self.expr(callee);
        match ct {
            Ty::ClassDef(..) => format!("new {f}({joined})"),
            _ => format!("{f}({joined})"),
        }
    }

    pub(super) fn params_js(&mut self, ps: &[Param]) -> String {
        let ps: Vec<String> = ps
            .iter()
            .map(|p| match &p.default {
                Some(d) => format!("{} = {}", jid(&p.name), self.expr(d)),
                None => jid(&p.name),
            })
            .collect();
        ps.join(", ")
    }

    pub(super) fn fn_js(&mut self, name: &str, d: &FnDecl, ind: usize) -> String {
        let ps = self.params_js(&d.params);
        let body = self.stmts(&d.body, ind + 1);
        format!("{p}function {name}({ps}) {{\n{body}{p}}}\n", p = pad(ind))
    }

    pub(super) fn stmts(&mut self, ss: &[Stmt], ind: usize) -> String {
        ss.iter().map(|s| self.stmt(s, ind)).collect()
    }

    fn stmt(&mut self, s: &Stmt, ind: usize) -> String {
        let p = pad(ind);
        match &s.kind {
            StmtKind::Var(v) => {
                let t = self.ty(v.id);
                let init = v.init.as_ref().map_or_else(|| default_js(&t), |e| self.expr(e));
                let kw = if v.kind == VarKind::Const { "const" } else { "let" };
                format!("{p}{kw} {} = {init};\n", jid(&v.name))
            }
            StmtKind::Fn(d) => self.fn_js(&jid(&d.name), d, ind),
            StmtKind::If(c, then, els) => {
                let c = self.expr(c);
                let t = self.stmts(then, ind + 1);
                let mut out = format!("{p}if ({c}) {{\n{t}{p}}}");
                if !els.is_empty() {
                    let e = self.stmts(els, ind + 1);
                    out += &format!(" else {{\n{e}{p}}}");
                }
                out + "\n"
            }
            StmtKind::While(c, body) => {
                let c = self.expr(c);
                let b = self.stmts(body, ind + 1);
                format!("{p}while ({c}) {{\n{b}{p}}}\n")
            }
            StmtKind::For(var, iter, body) => {
                let it = match self.ty(iter.id) {
                    Ty::Map(k, _) if *k == Ty::Int => format!("Object.keys({}).map(Number)", self.expr(iter)),
                    Ty::Map(..) => format!("Object.keys({})", self.expr(iter)),
                    _ => self.expr(iter),
                };
                let b = self.stmts(body, ind + 1);
                format!("{p}for (const {} of {it}) {{\n{b}{p}}}\n", jid(var))
            }
            StmtKind::Return(v) => match v {
                Some(e) => format!("{p}return {};\n", self.expr(e)),
                None => format!("{p}return;\n"),
            },
            StmtKind::Print(e) => format!("{p}console.log({});\n", self.expr(e)),
            StmtKind::Assign(lhs, op, rhs) => {
                if let Some(sig) = self.signal_of(lhs) {
                    let r = self.expr(rhs);
                    let v = if *op == "=" { r } else { format!("($R.get({sig}) {} {r})", &op[..1]) };
                    let v = if needs_proxy(&self.ty(lhs.id)) {
                        self.uses_proxy = true;
                        format!("$R.reactive({v})")
                    } else {
                        v
                    };
                    return format!("{p}$R.set({sig}, {v});\n");
                }
                let l = self.expr(lhs);
                let r = self.expr(rhs);
                format!("{p}{l} {op} {r};\n")
            }
            StmtKind::Step(lhs, op) => {
                if let Some(sig) = self.signal_of(lhs) {
                    return format!("{p}$R.set({sig}, $R.get({sig}) {} 1);\n", &op[..1]);
                }
                format!("{p}{}{op};\n", self.expr(lhs))
            }
            StmtKind::Expr(e) => format!("{p}{};\n", self.expr(e)),
        }
    }

    /// The signal behind an assignment target, if it is a widget `var`.
    fn signal_of(&self, lhs: &Expr) -> Option<String> {
        match (&lhs.kind, self.c.info.res.get(&lhs.id)) {
            (ExprKind::Name(n), Some(Res::Signal)) => Some(jid(n)),
            _ => None,
        }
    }

    // ---- views built at runtime ----

    pub(super) fn view_js(&mut self, items: &[View], parent: &str, ind: usize) -> String {
        let p = pad(ind);
        let mut out = String::new();
        for item in items {
            match item {
                View::Handler { .. } => {}
                View::Invoke(inv) => out += &self.invoke_js(inv, parent, ind),
                View::Show { negate, cond, then, els, .. } => {
                    if let Some(Value::Bool(b)) = eval(self.c, &Env::new(), cond) {
                        out += &self.view_js(if b != *negate { then } else { els }, parent, ind);
                        continue;
                    }
                    let c = self.expr(cond);
                    let c = if *negate { format!("!({c})") } else { c };
                    let t = self.view_js(then, "$f", ind + 1);
                    let e = if els.is_empty() {
                        "null".to_string()
                    } else {
                        format!("($f) => {{\n{}{p}}}", self.view_js(els, "$f", ind + 1))
                    };
                    out += &format!("{p}$R.show({parent}, () => {c}, ($f) => {{\n{t}{p}}}, {e});\n");
                }
                View::For { var, iter, key, body, .. } => {
                    self.uses_each = true;
                    let it = self.expr(iter);
                    let key = match key {
                        Some(k) => format!("({}) => {}", jid(var), self.expr(k)),
                        None => "null".into(),
                    };
                    let b = self.view_js(body, "$f", ind + 1);
                    out += &format!("{p}$R.each({parent}, () => {it}, {key}, ($f, {}) => {{\n{b}{p}}});\n", jid(var));
                }
            }
        }
        out
    }

    fn invoke_js(&mut self, inv: &Invoke, parent: &str, ind: usize) -> String {
        let p = pad(ind);
        let Some(name) = &inv.target else {
            return format!("{p}$kids && $kids({parent});\n");
        };
        if let Some(el) = element(name) {
            return self.element_js(inv, el, parent, ind);
        }
        let res = self.c.info.res.get(&inv.id).cloned().unwrap_or(Res::Local);
        if let Res::Global(k, real) = &res {
            let c = self.c;
            if let Some(w) = c.prog.files[*k].externs.iter().flat_map(|x| &x.widgets).find(|w| w.name == *real) {
                self.mark_file(*k);
                return self.extern_widget_js(inv, w, &format!("{real}${k}"), parent, ind);
            }
        }
        let (callee, params): (String, Vec<String>) = match &res {
            Res::Global(k, real) if self.c.prog.files[*k].widgets.first().is_some_and(|w| w.name == *real) => {
                self.mark_widget(*k);
                let ps = self.c.prog.files[*k].widgets[0].params.iter().map(|p| p.name.clone()).collect();
                (format!("{real}${k}"), ps)
            }
            other => (format!("({})", self.name_js(name, other, &Ty::Widget)), vec![]),
        };
        let mut props = vec![];
        let mut base: Vec<(&str, &Expr)> = vec![];
        let mut positional = 0;
        for a in &inv.args {
            let pname = match &a.name {
                Some((n, _)) => n.clone(),
                None => {
                    positional += 1;
                    params.get(positional - 1).cloned().unwrap_or_default()
                }
            };
            if params.contains(&pname) || crate::elements::prop_type(None, &pname).is_none() {
                props.push(format!("{pname}: () => {}", self.expr(&a.value)));
            } else {
                base.push((a.name.as_ref().map(|n| n.0.as_str()).unwrap_or(""), &a.value));
            }
        }
        let has_handlers = inv.body.iter().any(|v| matches!(v, View::Handler { .. }));
        let mut out = String::new();
        let target = if base.is_empty() && !has_handlers {
            parent.to_string()
        } else {
            let v = self.fresh("$e");
            let contents = base.iter().all(|(n, e)| {
                css::inheritable(n) && (*n != "id" || matches!(&e.kind, ExprKind::Name(id) if self.rule_props(id).iter().all(|p| css::inheritable(p))))
            });
            let mut classes = vec![];
            if contents {
                self.css.base.insert("w-c");
                classes.push("w-c".to_string());
            }
            let lines = self.style_args(&v, None, &base, &mut classes, ind);
            out += &format!("{p}const {v} = $R.el({parent}, \"div\", {});\n{lines}", js_str(&classes.join(" ")));
            for h in &inv.body {
                out += &self.handler_js(&v, h, ind);
            }
            v
        };
        let rest: Vec<View> = inv.body.iter().filter(|v| !matches!(v, View::Handler { .. })).cloned().collect();
        let kids = if rest.is_empty() {
            "null".to_string()
        } else {
            format!("($f) => {{\n{}{p}}}", self.view_js(&rest, "$f", ind + 1))
        };
        out += &format!("{p}{callee}({target}, {{{}}}, {kids});\n", props.join(", "));
        out
    }

    /// `$R.ext` gives the JavaScript widget a `div` and calls it again whenever an argument changes.
    fn extern_widget_js(&mut self, inv: &Invoke, w: &crate::ast::ExternWidget, callee: &str, parent: &str, ind: usize) -> String {
        let p = pad(ind);
        let mut props = vec![];
        let mut base: Vec<(&str, &Expr)> = vec![];
        for (i, a) in inv.args.iter().enumerate() {
            let pname = a.name.as_ref().map_or_else(|| w.params.get(i).map_or(String::new(), |p| p.name.clone()), |n| n.0.clone());
            if w.params.iter().any(|p| p.name == pname) {
                props.push(format!("{pname}: () => {}", self.expr(&a.value)));
            } else {
                base.push((a.name.as_ref().map_or("", |n| n.0.as_str()), &a.value));
            }
        }
        let v = self.fresh("$e");
        let mut classes = vec![];
        let lines = self.style_args(&v, None, &base, &mut classes, ind);
        let mut out = format!("{p}const {v} = $R.el({parent}, \"div\", {});\n{lines}", js_str(&classes.join(" ")));
        for h in &inv.body {
            out += &self.handler_js(&v, h, ind);
        }
        out + &format!("{p}$R.ext({v}, {callee}, {{{}}});\n", props.join(", "))
    }

    /// Classes and runtime style updates for style properties. Returns JS lines.
    fn style_args(&mut self, v: &str, el: Option<&Element>, args: &[(&str, &Expr)], classes: &mut Vec<String>, ind: usize) -> String {
        let mut decls = vec![];
        let mut lines = String::new();
        let mut abs = false;
        for (name, e) in args {
            if *name == "id" {
                if let ExprKind::Name(id) = &e.kind {
                    classes.push(self.id_class(self.file, id));
                    abs |= self.rule_props(id).iter().any(|p| matches!(*p, "x" | "y" | "right" | "bottom"));
                }
                continue;
            }
            abs |= matches!(*name, "x" | "y" | "right" | "bottom");
            match eval(self.c, &Env::new(), e) {
                Some(val) => decls.extend(css::decls(el.map(|e| e.name), name, &val)),
                None => {
                    let js = self.expr(e);
                    if let Some((prop, conv)) = css::dynamic(name, &js) {
                        lines += &format!("{}$R.css({v}, \"{prop}\", () => {conv});\n", pad(ind));
                    }
                }
            }
        }
        if abs {
            self.css.base.insert("w-abs");
            classes.push("w-abs".into());
        }
        if let Some(c) = self.css.class_for(&decls) {
            classes.push(c);
        }
        lines
    }

    fn element_js(&mut self, inv: &Invoke, el: &Element, parent: &str, ind: usize) -> String {
        let p = pad(ind);
        let v = self.fresh("$e");
        let mut classes = vec![];
        if let Some(b) = css::base_class(el.name) {
            self.css.base.insert(b);
            classes.push(b.to_string());
        }
        let mut style: Vec<(&str, &Expr)> = vec![];
        let mut lines = String::new();
        if el.name == "frame" && frame_sandboxed(inv) {
            // set before `srcdoc`, so the frame never loads unsandboxed
            lines += &format!("{p}{v}.sandbox = \"allow-scripts\";\n");
        }
        for a in &inv.args {
            let name = match &a.name {
                Some((n, _)) => n.as_str(),
                None => el.positional.map_or("", |x| x.0),
            };
            if name == "sandbox" {
                continue;
            }
            let name = if name == "html" { "srcdoc" } else { name };
            let content = matches!((el.name, name), ("text", "value") | ("button" | "link", "label"));
            let attr = matches!(name, "value" | "placeholder" | "href" | "alt" | "src" | "srcdoc")
                || (el.name == "image" && matches!(name, "width" | "height"));
            if name == "bind" {
                if let ExprKind::Name(n) = &a.value.kind {
                    lines += &format!("{p}$R.bind({v}, {});\n", jid(n));
                }
            } else if content || attr {
                let key = if content { "textContent" } else { name };
                match eval(self.c, &Env::new(), &a.value) {
                    Some(Value::Theme(_)) => style.push((name, &a.value)),
                    Some(val) => lines += &format!("{p}{v}.{key} = {};\n", value_js(&val)),
                    None => {
                        let js = self.expr(&a.value);
                        lines += &if content {
                            format!("{p}$R.txt({v}, () => {js});\n")
                        } else {
                            format!("{p}$R.prop({v}, \"{key}\", () => {js});\n")
                        };
                    }
                }
            } else {
                style.push((name, &a.value));
            }
        }
        let style_lines = self.style_args(&v, Some(el), &style, &mut classes, ind);
        let mut out = format!("{p}const {v} = $R.el({parent}, \"{}\", {});\n{lines}{style_lines}", el.tag, js_str(&classes.join(" ")));
        for h in &inv.body {
            out += &self.handler_js(&v, h, ind);
        }
        out += &self.view_js(&inv.body, &v, ind);
        out
    }

    fn handler_js(&mut self, v: &str, h: &View, ind: usize) -> String {
        let View::Handler { event, param, combo, body, .. } = h else { return String::new() };
        let p = pad(ind);
        let pname = param.as_ref().map(|(n, _)| jid(n));
        let b = self.stmts(body, ind + 1);
        match *event {
            "click" => format!("{p}$R.on({v}, \"click\", () => {{\n{b}{p}}});\n"),
            "hover" => format!("{p}$R.hover({v}, ({}) => {{\n{b}{p}}});\n", pname.unwrap_or_else(|| "$h".into())),
            "message" => format!("{p}$R.message({v}, ({}) => {{\n{b}{p}}});\n", pname.unwrap_or_else(|| "$m".into())),
            "key" => {
                let c = combo.as_ref().and_then(|(c, _)| crate::elements::key_combo(c).ok()).unwrap_or_default();
                format!("{p}$R.key({v}, {}, () => {{\n{b}{p}}});\n", js_str(&c))
            }
            "change" => {
                let decl = pname.map_or(String::new(), |n| format!("{p}  const {n} = {v}.value;\n"));
                format!("{p}$R.on({v}, \"input\", () => {{\n{decl}{b}{p}}});\n")
            }
            _ => format!("{p}$R.enter({v}, () => {{\n{b}{p}}});\n"),
        }
    }
}

/// A frame is sandboxed (scripts run, but with no access to the page) unless it says `sandbox: false`.
pub(super) fn frame_sandboxed(inv: &Invoke) -> bool {
    !inv.args.iter().any(|a| a.name.as_ref().is_some_and(|n| n.0 == "sandbox") && matches!(a.value.kind, ExprKind::Bool(false)))
}
