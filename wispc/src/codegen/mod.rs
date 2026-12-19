//! Code generation: one HTML page with inline CSS and, only when needed, inline JS.
//!
//! - Parts of the root widget that are known at compile time become plain HTML.
//!   Anything reactive becomes a `<template data-w=N>` hole that the script fills.
//! - Widgets whose whole view is known at compile time are inlined as HTML and
//!   emit no JavaScript.
//! - Only widgets and helpers that the generated script reaches are emitted, and
//!   the proxy and list runtime are included only when used.

pub mod css;
mod html;
mod js;

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::ast::{ClassDecl, ExprKind, Id, Item, StmtKind, VarKind, View};
use crate::reactive::{eval, Env};
use crate::theme;
use crate::types::Ty;
use crate::Checked;
use css::Css;
use html::Ctx;

const CORE: &str = include_str!("../runtime/core.js");
/// `$R` for `--target script`: plain boxes instead of signals, no DOM.
const SCRIPT_CORE: &str = include_str!("../runtime/script.js");
/// `$L`: value equality, index checks, `try`, `assert`, ranges and parsing.
const LANG: &str = include_str!("../runtime/lang.js");
// shortcut: the proxy stores objects raw and reads them back wrapped, so a raw instance still held elsewhere is
// !== the copy read from a list (`list.contains(raw)` is false); wrap objects at construction if that matters.
const PROXY: &str = include_str!("../runtime/proxy.js");
const EACH: &str = include_str!("../runtime/each.js");
/// Browser services, each included only when the program calls it.
const EXTRAS: &[(&str, &str)] = &[
    ("store", include_str!("../runtime/store.js")),
    ("files", include_str!("../runtime/files.js")),
    ("wisp", include_str!("../runtime/wisp.js")),
];

pub struct Gen<'a> {
    c: &'a Checked,
    css: Css,
    widgets_needed: BTreeSet<usize>,
    widgets_done: BTreeSet<usize>,
    files_needed: BTreeSet<usize>,
    files_done: BTreeSet<usize>,
    /// Files whose widget appears on the page (their styles and themes are emitted).
    used_files: BTreeSet<usize>,
    /// Code that fills the root's `<template data-w>` holes.
    holes: Vec<String>,
    uses_proxy: bool,
    uses_each: bool,
    /// An `extern` import was emitted, so the script must be a module.
    uses_extern: bool,
    /// Names of the `EXTRAS` the program uses.
    extras: BTreeSet<&'static str>,
    tmp: u32,
    /// Per file: (widget function, helpers).
    chunks: HashMap<usize, (String, String)>,
    /// The file whose code is being generated (for id names).
    file: usize,
    static_depth: u32,
    /// The file whose widget is the page root.
    root: usize,
    /// `--release`: no index checks, no asserts.
    release: bool,
    /// Generating a `wisp test` program: asserts always run.
    testing: bool,
    /// Invocations at the top of the root widget's view: their `key` clauses listen on the whole page.
    page_keys: HashSet<Id>,
    /// The binary expression being generated (for `is` on an enum case).
    cur_binary: Id,
    uses_lang: bool,
    /// Generating an assignment target.
    lvalue_ctx: bool,
}

/// Build options.
#[derive(Clone, Copy, Default)]
pub struct Opts {
    pub release: bool,
}

fn new_gen(c: &Checked, opts: Opts) -> Gen<'_> {
    Gen {
        c,
        css: Css::default(),
        widgets_needed: BTreeSet::new(),
        widgets_done: BTreeSet::new(),
        files_needed: BTreeSet::new(),
        files_done: BTreeSet::new(),
        used_files: BTreeSet::new(),
        holes: vec![],
        uses_proxy: false,
        uses_each: false,
        uses_extern: false,
        extras: BTreeSet::new(),
        tmp: 0,
        chunks: HashMap::new(),
        file: c.prog.entry,
        static_depth: 0,
        root: c.prog.root(),
        release: opts.release,
        testing: false,
        page_keys: HashSet::new(),
        cur_binary: 0,
        uses_lang: false,
        lvalue_ctx: false,
    }
}

/// Code of every needed file, in load order.
fn ordered_code(g: &Gen) -> String {
    let mut code = String::new();
    for k in &g.c.prog.order {
        if let Some((w, items)) = g.chunks.get(k) {
            code += items;
            code += w;
        }
    }
    code
}

/// Trims indentation and blank lines: the `--release` minification.
pub fn minify(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        out += line;
        out.push('\n');
    }
    out
}

/// Compiles a `--target script` program to one JavaScript file for Node, Deno and Bun.
/// `host` reads an `extern` file by its display path.
pub fn generate_script(c: &Checked, opts: Opts, host: &dyn Fn(&str) -> Option<String>) -> String {
    let mut g = new_gen(c, opts);
    let e = c.prog.entry;
    g.mark_widget(e);
    for (k, f) in c.prog.files.iter().enumerate() {
        if f.items.iter().any(|i| matches!(i, Item::Print(_))) {
            g.files_needed.insert(k);
        }
    }
    g.drain();
    let w = &c.prog.files[e].widgets[0];
    let main = format!(
        "const $args = typeof Deno !== \"undefined\" ? Deno.args : process.argv.slice(2);\n\
         const $code = {}${e}().main($args);\n\
         if (typeof process !== \"undefined\") process.exitCode = $code; else Deno.exitCode = $code;\n",
        w.name
    );
    let out = script_file(&g, &main, host);
    if opts.release {
        minify(&out)
    } else {
        out
    }
}

/// A `wisp test` program for test `t` of the entry file: runs it, prints `ok` or the failure, and sets the exit code.
pub fn generate_test(c: &Checked, t: usize, host: &dyn Fn(&str) -> Option<String>) -> String {
    let mut g = new_gen(c, Opts::default());
    g.testing = true;
    let e = c.prog.entry;
    g.mark_file(e);
    for (k, f) in c.prog.files.iter().enumerate() {
        if f.items.iter().any(|i| matches!(i, Item::Print(_))) {
            g.files_needed.insert(k);
        }
    }
    let test = &c.prog.files[e].tests[t];
    g.file = e;
    g.uses_lang = true;
    let body = g.fn_body_js(&test.body, 1);
    g.drain();
    let main = format!(
        "try {{\n  (function () {{\n{body}  }})();\n  console.log(\"wisp-test: ok\");\n}} catch ($e) {{\n  console.log(\"wisp-test: fail \" + ($e instanceof $L.Fail ? $e.message : String($e && $e.stack || $e)));\n  if (typeof process !== \"undefined\") process.exitCode = 1; else Deno.exitCode = 1;\n}}\n"
    );
    script_file(&g, &main, host)
}

/// The runtime, the `extern` host files and the program's code, as one ES module.
fn script_file(g: &Gen, main: &str, host: &dyn Fn(&str) -> Option<String>) -> String {
    let code = ordered_code(g) + main;
    let mut head = String::new();
    let mut body = String::from(SCRIPT_CORE);
    if code.contains("$L.") {
        body += LANG;
    }
    // host files are bundled once: their imports go to the top, the rest into a scope
    let mut seen: Vec<String> = vec![];
    for k in &g.c.prog.order {
        if !g.files_done.contains(k) {
            continue;
        }
        for x in &g.c.prog.files[*k].externs {
            let full = crate::module::extern_path(&g.c.prog, *k, &x.path);
            let names: Vec<&str> = x.fns.iter().map(|d| d.name.as_str()).chain(x.widgets.iter().map(|w| w.name.as_str())).collect();
            let alias = format!("$X{}", seen.len());
            let src = host(&full).unwrap_or_default();
            if !seen.contains(&full) {
                let (imports, rest) = split_host(&src);
                head += &imports;
                body += &format!("const {alias} = (() => {{\n{rest}\nreturn {{ {} }};\n}})();\n", names.join(", "));
                seen.push(full.clone());
            }
            let i = seen.iter().position(|p| *p == full).unwrap();
            for n in names {
                body += &format!("const {n}${k} = $X{i}.{n};\n");
            }
        }
    }
    head + &body + &code
}

/// Splits a host file into its `import` lines and the rest, with `export` keywords removed.
fn split_host(src: &str) -> (String, String) {
    let (mut imports, mut rest) = (String::new(), String::new());
    for line in src.lines() {
        let t = line.trim_start();
        if t.starts_with("import ") {
            imports += line;
            imports.push('\n');
        } else if t.starts_with("export {") || t.starts_with("export default") {
            continue;
        } else if let Some(r) = t.strip_prefix("export ") {
            rest += r;
            rest.push('\n');
        } else {
            rest += line;
            rest.push('\n');
        }
    }
    (imports, rest)
}

/// Compiles a checked program to a complete HTML document.
pub fn generate(c: &Checked) -> String {
    generate_page(c, Opts::default())
}

pub fn generate_page(c: &Checked, opts: Opts) -> String {
    let e = c.prog.entry;
    let mut g = new_gen(c, opts);
    let r = g.root;
    g.file = r;
    let root = &c.prog.files[r].widgets[0];
    for v in &root.view {
        if let View::Invoke(inv) = v {
            g.page_keys.insert(inv.id);
        }
    }
    g.used_files.insert(e);
    g.used_files.insert(r);
    let mut env = Env::new();
    for p in &root.params {
        if let Some(v) = p.default.as_ref().and_then(|d| eval(c, &env, d)) {
            env.insert(p.name.clone(), v);
        }
    }
    let body = g.html_view(&root.view, &Ctx { file: r, env, hydrate: true, kids: None }).unwrap_or_default();
    if !g.holes.is_empty() || js::has_effects(root) {
        g.mark_widget(r);
    }
    for (k, f) in c.prog.files.iter().enumerate() {
        if f.items.iter().any(|i| matches!(i, Item::Print(_))) {
            g.files_needed.insert(k);
        }
    }
    g.drain();

    let mut theme_css = theme::global_css(c);
    for k in g.used_files.clone() {
        theme_css += &theme::local_css(c, k);
        g.styles_css(k);
    }
    let css = g.css.render(&theme_css);

    let mut code = ordered_code(&g);
    if !g.holes.is_empty() || js::has_effects(root) {
        code += &format!("{}${r}(null, {{}}, null);\n", root.name);
    }
    let mut script = String::new();
    // `files` and `wisp` call back through `$R.batch`
    if code.contains("$R") || g.extras.iter().any(|x| *x != "store") {
        script += CORE;
        if g.uses_proxy {
            script += PROXY;
        }
        if g.uses_each {
            script += EACH;
        }
    }
    for (name, js) in EXTRAS {
        if g.extras.contains(name) {
            script += js;
        }
    }
    if code.contains("$L.") {
        script += LANG;
    }
    script += &code;

    let mut page = String::from("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n");
    page += "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n";
    let title = crate::pwa::app_str(&c.prog.files[e], "name").unwrap_or_else(|| root.name.clone());
    page += &format!("<title>{}</title>\n<style>\n{css}</style>\n</head>\n<body>\n{body}\n", html::esc(&title));
    if !script.is_empty() {
        let kind = if g.uses_extern { " type=\"module\"" } else { "" };
        page += &format!("<script{kind}>\n{script}</script>\n");
    }
    page += "</body>\n</html>\n";
    if opts.release {
        minify(&page)
    } else {
        page
    }
}

impl<'a> Gen<'a> {
    fn mark_widget(&mut self, k: usize) {
        self.widgets_needed.insert(k);
        self.files_needed.insert(k);
        self.used_files.insert(k);
    }

    fn mark_file(&mut self, k: usize) {
        self.files_needed.insert(k);
    }

    fn fresh(&mut self, prefix: &str) -> String {
        self.tmp += 1;
        format!("{prefix}{}", self.tmp)
    }

    fn id_class(&self, file: usize, id: &str) -> String {
        format!("{id}_{}", theme::file_hash(self.c, file))
    }

    /// Names of the properties the `styles` rule for `id` sets in the current file.
    fn rule_props(&self, id: &str) -> Vec<&'a str> {
        let file = &self.c.prog.files[self.file];
        file.styles
            .iter()
            .flat_map(|s| &s.rules)
            .filter(|r| r.id == id)
            .flat_map(|r| r.props.iter().map(|p| p.name.as_str()))
            .collect()
    }

    /// Emits widget functions and helpers until nothing new is reachable.
    fn drain(&mut self) {
        loop {
            if let Some(&k) = self.widgets_needed.difference(&self.widgets_done).next() {
                self.widgets_done.insert(k);
                let s = self.widget_fn(k);
                self.chunks.entry(k).or_default().0 = s;
                continue;
            }
            if let Some(&k) = self.files_needed.difference(&self.files_done).next() {
                self.files_done.insert(k);
                let s = self.module_items(k);
                self.chunks.entry(k).or_default().1 = s;
                continue;
            }
            break;
        }
    }

    fn styles_css(&mut self, k: usize) {
        let Some(st) = &self.c.prog.files[k].styles else { return };
        for rule in &st.rules {
            let el = self.c.ids[k].ids.get(&rule.id).map(|i| i.target.clone());
            let el = el.as_deref().filter(|t| crate::elements::element(t).is_some());
            let mut decls = vec![];
            for p in &rule.props {
                if let Some(v) = eval(self.c, &Env::new(), &p.value) {
                    decls.extend(css::decls(el, &p.name, &v));
                }
            }
            if !decls.is_empty() {
                let cls = self.id_class(k, &rule.id);
                self.css.rules += &format!(".{cls}{{{}}}\n", css::decls_text(&decls));
            }
        }
    }

    /// A hidden widget: one instance, made on first use, whose members are its `var`s and `fn`s.
    fn hidden_fn(&mut self, k: usize) -> String {
        let w = &self.c.prog.files[k].widgets[0];
        let name = format!("{}${k}", w.name);
        let mut out = format!("function {name}() {{\n  if ({name}.$i) return {name}.$i;\n  const $o = {name}.$i = {{}};\n");
        for d in &w.fns {
            out += &self.fn_js(&js::jid(&d.name), d, 1);
            out += &format!("  $o.{} = {};\n", d.name, js::jid(&d.name));
        }
        for v in &w.vars {
            let t = self.c.info.types.get(&v.id).cloned().unwrap_or(Ty::Err);
            let init = match &v.init {
                Some(e) => self.expr(e),
                None => js::default_js(&t),
            };
            let id = js::jid(&v.name);
            out += &match v.kind {
                VarKind::Var if crate::reactive::needs_proxy(&t) && self.c.target == crate::types::Target::Web => {
                    self.uses_proxy = true;
                    format!("  const {id} = $R.sig($R.reactive({init}));\n")
                }
                VarKind::Var => format!("  const {id} = $R.sig({init});\n"),
                _ => format!("  const {id} = {init};\n"),
            };
            out += &format!("  $o.{} = {id};\n", v.name);
        }
        out + "  return $o;\n}\n"
    }

    fn widget_fn(&mut self, k: usize) -> String {
        let saved = self.file;
        self.file = k;
        if self.c.prog.files[k].widgets[0].hidden {
            let s = self.hidden_fn(k);
            self.file = saved;
            return s;
        }
        self.used_files.insert(k);
        let w = &self.c.prog.files[k].widgets[0];
        let name = format!("{}${k}", w.name);
        let mut out = format!("function {name}($parent, $p, $kids) {{\n");
        match theme::local_class(self.c, k) {
            Some(cls) => {
                self.css.base.insert("w-c");
                out += &format!("  const $root = $R.el($parent, \"div\", \"w-c {cls}\");\n");
            }
            None => out += "  const $root = $parent;\n",
        }
        for p in &w.params {
            let id = js::jid(&p.name);
            match &p.default {
                Some(d) => {
                    let d = self.expr(d);
                    out += &format!("  const {id} = $p.{} || (() => {d});\n", p.name);
                }
                None => out += &format!("  const {id} = $p.{};\n", p.name),
            }
        }
        for d in w.fns.iter().filter(|d| !d.is_static) {
            out += &self.fn_js(&js::jid(&d.name), d, 1);
        }
        for v in &w.vars {
            let t = self.c.info.types.get(&v.id).cloned().unwrap_or(Ty::Err);
            let init = match &v.init {
                Some(e) => self.expr(e),
                None => js::default_js(&t),
            };
            let id = js::jid(&v.name);
            out += &match v.kind {
                VarKind::Var if crate::reactive::needs_proxy(&t) => {
                    self.uses_proxy = true;
                    format!("  const {id} = $R.sig($R.reactive({init}));\n")
                }
                VarKind::Var => format!("  const {id} = $R.sig({init});\n"),
                VarKind::Let => format!("  let {id} = {init};\n"),
                VarKind::Const => format!("  const {id} = {init};\n"),
            };
        }
        if k == self.root && !self.holes.is_empty() {
            out += &self.holes.concat();
        } else {
            out += &self.view_js(&w.view, "$root", 1);
        }
        out += "}\n";
        for d in w.fns.iter().filter(|d| d.is_static) {
            let f = self.fn_js("", d, 0);
            out += &format!("{name}.{} = {f}", d.name);
        }
        self.file = saved;
        out
    }

    fn module_items(&mut self, k: usize) -> String {
        let saved = self.file;
        self.file = k;
        let mut out = String::new();
        for item in &self.c.prog.files[k].items {
            match item {
                Item::Var(v) => {
                    let t = self.c.info.types.get(&v.id).cloned().unwrap_or(Ty::Err);
                    let init = v.init.as_ref().map_or_else(|| js::default_js(&t), |e| self.expr(e));
                    let kw = if v.kind == VarKind::Const { "const" } else { "let" };
                    out += &format!("{kw} {}${k} = {init};\n", v.name);
                }
                Item::Fn(d) => out += &self.fn_js(&format!("{}${k}", d.name), d, 0),
                Item::Class(cd) => out += &self.class_js(k, cd),
                Item::Enum(_) => {}
                Item::Print(e) => {
                    let e = self.expr(e);
                    out += &format!("console.log({e});\n");
                }
            }
        }
        for cd in self.c.prog.files[k].widgets.iter().flat_map(|w| &w.classes) {
            out += &self.class_js(k, cd);
        }
        let script = self.c.target != crate::types::Target::Web;
        for x in self.c.prog.files[k].externs.iter().filter(|_| !script) {
            let names: Vec<String> = x.fns.iter().map(|d| &d.name).chain(x.widgets.iter().map(|w| &w.name)).map(|n| format!("{n} as {n}${k}")).collect();
            let path = crate::module::extern_rel(&self.c.prog, k, &x.path).unwrap_or_default();
            out += &format!("import {{ {} }} from {};\n", names.join(", "), js::js_str(&format!("./{path}")));
            self.uses_extern = true;
        }
        self.file = saved;
        out
    }

    fn class_js(&mut self, k: usize, cd: &ClassDecl) -> String {
        let ext = cd.parent.as_ref().map_or(String::new(), |(p, _)| format!(" extends {p}${k}"));
        let mut out = format!("class {}${k}{ext} {{\n", cd.name);
        let mut fields = String::new();
        for v in &cd.fields {
            let t = self.c.info.types.get(&v.id).cloned().unwrap_or(Ty::Err);
            let init = v.init.as_ref().map_or_else(|| js::default_js(&t), |e| self.expr(e));
            fields += &format!("    this.{} = {init};\n", v.name);
        }
        let (params, body) = match &cd.ctor {
            Some(d) => (self.params_js(&d.params), &d.body[..]),
            None => (String::new(), &[][..]),
        };
        let first_is_super = body.first().is_some_and(|s| {
            matches!(&s.kind, StmtKind::Expr(e) if matches!(&e.kind, ExprKind::Call(f, _) if matches!(f.kind, ExprKind::Super)))
        });
        out += &format!("  constructor({params}) {{\n");
        let rest = if first_is_super {
            out += &self.stmts(&body[..1], 2);
            &body[1..]
        } else {
            if cd.parent.is_some() {
                out += "    super();\n";
            }
            body
        };
        out += &fields;
        out += &self.stmts(rest, 2);
        out += "  }\n";
        for m in &cd.methods {
            let f = self.fn_js(&m.name, m, 1);
            let f = f.trim_start().strip_prefix("function ").unwrap_or(&f).to_string();
            out += &format!("  {}{f}", if m.is_static { "static " } else { "" });
        }
        for g in &cd.getters {
            let b = self.fn_body_js(&g.body, 1);
            out += &format!("  get {}() {{\n{b}  }}\n", g.name);
        }
        for s in &cd.setters {
            let p = self.params_js(&s.params);
            let b = self.stmts(&s.body, 2);
            out += &format!("  set {}({p}) {{\n{b}  }}\n", s.name);
        }
        out += "}\n";
        out
    }
}
