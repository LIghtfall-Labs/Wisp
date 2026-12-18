//! Scopes and type checking: one visitor over each file, in load order.
//! Results go into side tables (`Info`) keyed by node id, for code generation.

use std::collections::{HashMap, HashSet};
use std::fmt;

use crate::ast::*;
use crate::diag::{err, Diag, Span};
use crate::elements::{element, enum_values, key_combo, prop_type, Element, NAMED_COLORS, PT};
use crate::module::Program;
use crate::resolve::FileIds;

#[derive(Clone, Debug, PartialEq)]
pub enum Ty {
    Int,
    Float,
    Str,
    Bool,
    Color,
    Void,
    Null,
    List(Box<Ty>),
    Map(Box<Ty>, Box<Ty>),
    Opt(Box<Ty>),
    Widget,
    /// params, return, number of required params
    Fn(Vec<Ty>, Box<Ty>, usize),
    Class(usize, String),
    Enum(&'static str),
    /// A widget declaration used as a value (file index).
    WidgetDef(usize),
    /// A widget from an `extern` block: file, block, index in the block.
    ExternWidget(usize, usize, usize),
    /// A class declaration used as a value.
    ClassDef(usize, String),
    /// Already reported; suppresses follow-on errors.
    Err,
}

impl fmt::Display for Ty {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Ty::Int => write!(f, "int"),
            Ty::Float => write!(f, "float"),
            Ty::Str => write!(f, "string"),
            Ty::Bool => write!(f, "bool"),
            Ty::Color => write!(f, "color"),
            Ty::Void => write!(f, "void"),
            Ty::Null => write!(f, "null"),
            Ty::List(t) => write!(f, "list<{t}>"),
            Ty::Map(k, v) => write!(f, "map<{k},{v}>"),
            Ty::Opt(t) => write!(f, "{t}?"),
            Ty::Widget | Ty::WidgetDef(_) | Ty::ExternWidget(..) => write!(f, "widget"),
            Ty::Fn(ps, r, _) => {
                let ps: Vec<String> = ps.iter().map(|p| p.to_string()).collect();
                write!(f, "fn({}) -> {r}", ps.join(", "))
            }
            Ty::Class(_, n) => write!(f, "{n}"),
            Ty::ClassDef(_, n) => write!(f, "class {n}"),
            Ty::Enum(k) => write!(f, "{k}"),
            Ty::Err => write!(f, "?"),
        }
    }
}

fn opt(t: Ty) -> Ty {
    match t {
        Ty::Opt(_) | Ty::Err => t,
        t => Ty::Opt(Box::new(t)),
    }
}

fn numeric(t: &Ty) -> bool {
    matches!(t, Ty::Int | Ty::Float | Ty::Err)
}

/// What a name refers to, for code generation.
#[derive(Clone, Debug, PartialEq)]
pub enum Res {
    Local,
    /// A widget `var`: a reactive signal.
    Signal,
    /// A widget parameter: a reactive input.
    Param,
    /// A view `for` variable.
    LoopVar,
    /// A file-level declaration (const, let, fn, class, widget) of file `.0`, real name `.1`.
    Global(usize, String),
    /// A static fn of the widget in file `.0`, used without a prefix.
    WidgetStatic(usize),
    /// A field, getter or method of `this`, used without `this.`.
    ThisMember,
    /// A static method of class `.1` in file `.0`, used without a prefix.
    ClassStatic(usize, String),
    NamedColor,
    Enum,
    Builtin,
}

#[derive(Default)]
pub struct Info {
    pub types: HashMap<Id, Ty>,
    pub res: HashMap<Id, Res>,
    /// Base theme tokens of the app, in declaration order.
    pub theme: Vec<(String, Ty)>,
}

#[derive(Clone)]
struct Sym {
    ty: Ty,
    res: Res,
    mutable: bool,
}

#[derive(Clone, Default)]
struct ClassInfo {
    parent: Option<String>,
    fields: HashMap<String, (Ty, bool)>,
    methods: HashMap<String, Ty>,
    statics: HashMap<String, Ty>,
    getters: HashMap<String, Ty>,
    setters: HashMap<String, Ty>,
    ctor: Option<Ty>,
}

#[derive(Clone)]
struct WSig {
    name: String,
    params: Vec<(String, Ty, bool)>,
    statics: HashMap<String, Ty>,
}

/// File index of built-in types such as `Problem`, which belong to no file.
pub const BUILTIN_FILE: usize = usize::MAX;

/// Built-in functions. `after` and `cancel` are timers; the rest are browser services.
const BUILTINS: &[&str] = &[
    "int", "float", "use_theme", "after", "cancel", "save", "load", "download", "download_zip", "pick_files", "wisp_build",
    "wisp_fmt",
];

pub fn check(prog: &Program, ids: &[FileIds]) -> (Info, Vec<Diag>) {
    let mut ck = Ck {
        prog,
        ids,
        info: Info::default(),
        diags: vec![],
        file: 0,
        scopes: vec![],
        classes: HashMap::new(),
        widgets: vec![],
        consts: HashSet::new(),
        ret: None,
        this_class: None,
        in_ctor: false,
        static_ctx: false,
        allow_theme: false,
    };
    ck.app_theme();
    // `Problem`: one compiler diagnostic, as `wisp_build` and `wisp_fmt` report it.
    let mut problem = ClassInfo::default();
    for (n, t) in [("file", Ty::Str), ("line", Ty::Int), ("col", Ty::Int), ("len", Ty::Int), ("msg", Ty::Str), ("note", Ty::Str)] {
        problem.fields.insert(n.to_string(), (t, false));
    }
    ck.classes.insert((BUILTIN_FILE, "Problem".into()), problem);
    for f in 0..prog.files.len() {
        ck.collect_classes(f);
    }
    for f in 0..prog.files.len() {
        ck.file = f;
        let sig = prog.files[f].widgets.first().map(|w| WSig {
            name: w.name.clone(),
            params: w.params.iter().map(|p| (p.name.clone(), ck.ty_of(&p.ty), p.default.is_some())).collect(),
            statics: w.fns.iter().filter(|d| d.is_static).map(|d| (d.name.clone(), ck.fn_ty(d))).collect(),
        });
        ck.widgets.push(sig);
    }
    for &f in &prog.order {
        ck.check_file(f);
    }
    (ck.info, ck.diags)
}

struct Ck<'a> {
    prog: &'a Program,
    ids: &'a [FileIds],
    info: Info,
    diags: Vec<Diag>,
    file: usize,
    scopes: Vec<HashMap<String, Sym>>,
    classes: HashMap<(usize, String), ClassInfo>,
    widgets: Vec<Option<WSig>>,
    consts: HashSet<(usize, String)>,
    /// Return type of the enclosing function or event clause; `None` outside any.
    ret: Option<Ty>,
    this_class: Option<(usize, String)>,
    in_ctor: bool,
    static_ctx: bool,
    /// Set for an expression in property position, where `theme.x` is allowed.
    allow_theme: bool,
}

impl<'a> Ck<'a> {
    fn error(&mut self, d: Diag) {
        self.diags.push(d);
    }

    // ---- scopes ----

    fn push(&mut self) {
        self.scopes.push(HashMap::new());
    }
    fn pop(&mut self) {
        self.scopes.pop();
    }
    fn declare(&mut self, name: &str, sym: Sym, span: Span) {
        let scope = self.scopes.last_mut().unwrap();
        if scope.contains_key(name) {
            self.diags.push(err(span, format!("`{name}` is already declared here")));
        } else {
            scope.insert(name.to_string(), sym);
        }
    }
    fn lookup(&self, name: &str) -> Option<Sym> {
        self.scopes.iter().rev().find_map(|s| s.get(name).cloned())
    }

    // ---- types from syntax ----

    fn ty_of(&mut self, t: &TypeExpr) -> Ty {
        match t {
            TypeExpr::Fn { params, ret, .. } => {
                let ps: Vec<Ty> = params.iter().map(|p| self.ty_of(p)).collect();
                let n = ps.len();
                Ty::Fn(ps, Box::new(self.ty_of(ret)), n)
            }
            TypeExpr::Named { name, args, nullable, span } => {
                let arity = |ck: &mut Ck, n: usize| {
                    if args.len() != n {
                        ck.error(err(*span, format!("`{name}` takes {n} type argument(s)")));
                    }
                };
                let base = match name.as_str() {
                    "int" | "float" | "string" | "bool" | "color" | "void" | "widget" => {
                        arity(self, 0);
                        match name.as_str() {
                            "int" => Ty::Int,
                            "float" => Ty::Float,
                            "string" => Ty::Str,
                            "bool" => Ty::Bool,
                            "color" => Ty::Color,
                            "void" => Ty::Void,
                            _ => Ty::Widget,
                        }
                    }
                    "list" => {
                        arity(self, 1);
                        match args.first() {
                            Some(a) => Ty::List(Box::new(self.ty_of(a))),
                            None => Ty::Err,
                        }
                    }
                    "map" => {
                        arity(self, 2);
                        if args.len() != 2 {
                            return Ty::Err;
                        }
                        let k = self.ty_of(&args[0]);
                        if !matches!(k, Ty::Int | Ty::Str | Ty::Err) {
                            self.error(err(*span, "map keys must be `int` or `string`"));
                        }
                        Ty::Map(Box::new(k), Box::new(self.ty_of(&args[1])))
                    }
                    n if self.classes.contains_key(&(self.file, n.to_string())) => {
                        arity(self, 0);
                        Ty::Class(self.file, n.to_string())
                    }
                    "Problem" => {
                        arity(self, 0);
                        Ty::Class(BUILTIN_FILE, "Problem".into())
                    }
                    _ => {
                        self.error(err(*span, format!("unknown type `{name}`")));
                        return Ty::Err;
                    }
                };
                if *nullable {
                    opt(base)
                } else {
                    base
                }
            }
        }
    }

    fn fn_ty(&mut self, d: &FnDecl) -> Ty {
        let ps: Vec<Ty> = d.params.iter().map(|p| self.ty_of(&p.ty)).collect();
        let req = d.params.iter().filter(|p| p.default.is_none()).count();
        let ret = d.ret.as_ref().map_or(Ty::Void, |t| self.ty_of(t));
        Ty::Fn(ps, Box::new(ret), req)
    }

    // ---- assignability ----

    fn is_subclass(&self, f: usize, sub: &str, base: &str) -> bool {
        let mut cur = Some(sub.to_string());
        let mut guard = 0;
        while let Some(c) = cur {
            if c == base {
                return true;
            }
            guard += 1;
            if guard > 64 {
                return false;
            }
            cur = self.classes.get(&(f, c)).and_then(|i| i.parent.clone());
        }
        false
    }

    fn fits(&self, from: &Ty, to: &Ty) -> bool {
        match (from, to) {
            (Ty::Err, _) | (_, Ty::Err) => true,
            (a, b) if a == b => true,
            (Ty::Int, Ty::Float) => true,
            (Ty::Null, Ty::Opt(_)) => true,
            (Ty::Opt(a), Ty::Opt(b)) => self.fits(a, b),
            (a, Ty::Opt(b)) => self.fits(a, b),
            (Ty::WidgetDef(_), Ty::Widget) => true,
            (Ty::List(a), Ty::List(b)) => same(a, b),
            (Ty::Map(ka, va), Ty::Map(kb, vb)) => same(ka, kb) && same(va, vb),
            (Ty::Class(fa, a), Ty::Class(fb, b)) => fa == fb && self.is_subclass(*fa, a, b),
            (Ty::Fn(pa, ra, _), Ty::Fn(pb, rb, _)) => {
                pa.len() == pb.len() && pa.iter().zip(pb).all(|(a, b)| same(a, b)) && same(ra, rb)
            }
            _ => false,
        }
    }

    fn expect_fits(&mut self, got: &Ty, want: &Ty, span: Span) {
        if self.fits(got, want) {
            return;
        }
        let mut d = err(span, format!("expected `{want}`, found `{got}`"));
        if *got == Ty::Float && *want == Ty::Int {
            d = d.note("convert with int(...), which truncates toward zero");
        } else if matches!(got, Ty::Opt(_)) {
            d = d.note("this value may be null; check it with `!= null` first");
        }
        self.error(d);
    }

    /// The type both branches of a ternary can take.
    fn unify(&mut self, a: Ty, b: Ty, span: Span) -> Ty {
        if self.fits(&a, &b) {
            if a == Ty::Null {
                return opt(b);
            }
            b
        } else if self.fits(&b, &a) {
            if b == Ty::Null {
                return opt(a);
            }
            a
        } else {
            self.error(err(span, format!("the branches have different types: `{a}` and `{b}`")));
            Ty::Err
        }
    }

    // ---- themes ----

    fn theme_value(&mut self, e: &Expr) -> Ty {
        let t = match &e.kind {
            ExprKind::Color(_) => Ty::Color,
            ExprKind::Int(_) => Ty::Int,
            ExprKind::Float(_) => Ty::Float,
            ExprKind::Name(n) if NAMED_COLORS.contains(&n.as_str()) => {
                self.info.res.insert(e.id, Res::NamedColor);
                Ty::Color
            }
            ExprKind::Unary("-", inner) if matches!(inner.kind, ExprKind::Int(_) | ExprKind::Float(_)) => {
                let t = if matches!(inner.kind, ExprKind::Int(_)) { Ty::Int } else { Ty::Float };
                self.info.types.insert(inner.id, t.clone());
                t
            }
            _ => {
                self.error(err(e.span, "a theme token must be a color or a number literal"));
                Ty::Err
            }
        };
        self.info.types.insert(e.id, t.clone());
        t
    }

    fn app_theme(&mut self) {
        let entry = self.prog.entry;
        let mut base: Vec<(String, Ty)> = vec![];
        let mut names: Vec<String> = vec![];
        let files = &self.prog.files;
        if let Some(th) = files[entry].themes.iter().find(|t| t.name.is_none()) {
            for tok in &th.tokens {
                let t = self.theme_value(&tok.value);
                if base.iter().any(|(n, _)| *n == tok.name) {
                    self.error(err(tok.span, format!("token `{}` is declared twice", tok.name)));
                }
                base.push((tok.name.clone(), t));
            }
        }
        for th in &files[entry].themes {
            if let Some(n) = &th.name {
                names.push(n.clone());
            }
        }
        for (fi, f) in files.iter().enumerate() {
            for th in &f.themes {
                if th.name.is_none() && fi == entry {
                    continue;
                }
                if let Some(n) = &th.name {
                    if !names.contains(n) {
                        self.error(err(th.span, format!("the app has no theme named `{n}`")).note("named themes are declared in the entry file"));
                    }
                }
                for tok in &th.tokens {
                    let t = self.theme_value(&tok.value);
                    match base.iter().find(|(n, _)| *n == tok.name) {
                        None => {
                            let note = if fi == entry {
                                "a named theme can only override tokens of the base theme"
                            } else {
                                "local themes can only override tokens declared in the entry file's theme"
                            };
                            self.error(err(tok.span, format!("the app theme has no token `{}`", tok.name)).note(note));
                        }
                        Some((_, bt)) if !self.fits(&t, bt) => {
                            let bt = bt.clone();
                            self.error(err(tok.value.span, format!("token `{}` is `{bt}` in the app theme, not `{t}`", tok.name)));
                        }
                        _ => {}
                    }
                }
            }
        }
        self.info.theme = base;
    }

    // ---- declarations ----

    fn collect_classes(&mut self, f: usize) {
        self.file = f;
        let file = &self.prog.files[f];
        let decls: Vec<&ClassDecl> = file
            .items
            .iter()
            .filter_map(|i| if let Item::Class(c) = i { Some(c) } else { None })
            .collect();
        for c in &decls {
            if self.classes.insert((f, c.name.clone()), ClassInfo::default()).is_some() {
                self.error(err(c.span, format!("class `{}` is declared twice", c.name)));
            }
        }
        for c in decls {
            let mut info = ClassInfo::default();
            if let Some((p, ps)) = &c.parent {
                if !self.classes.contains_key(&(f, p.clone())) {
                    self.error(err(*ps, format!("unknown class `{p}`")));
                } else {
                    info.parent = Some(p.clone());
                }
            }
            for v in &c.fields {
                let t = match (&v.ty, &v.init) {
                    (Some(t), _) => self.ty_of(t),
                    (None, Some(e)) => match literal_ty(e) {
                        Some(t) => t,
                        None => {
                            self.error(err(v.span, format!("add a type to field `{}`", v.name)).note("a field without a type needs a literal value"));
                            Ty::Err
                        }
                    },
                    (None, None) => {
                        self.error(err(v.span, format!("field `{}` needs a type", v.name)));
                        Ty::Err
                    }
                };
                info.fields.insert(v.name.clone(), (t, v.kind != VarKind::Const));
            }
            for m in &c.methods {
                let t = self.fn_ty(m);
                if m.is_static {
                    info.statics.insert(m.name.clone(), t);
                } else {
                    info.methods.insert(m.name.clone(), t);
                }
            }
            for g in &c.getters {
                let t = g.ret.as_ref().map_or(Ty::Err, |t| self.ty_of(t));
                info.getters.insert(g.name.clone(), t);
            }
            for s in &c.setters {
                let t = self.ty_of(&s.params[0].ty);
                info.setters.insert(s.name.clone(), t);
            }
            info.ctor = c.ctor.as_ref().map(|d| self.fn_ty(d));
            self.classes.insert((f, c.name.clone()), info);
        }
        // reject inheritance cycles
        let names: Vec<String> = self.classes.keys().filter(|k| k.0 == f).map(|k| k.1.clone()).collect();
        for n in names {
            let mut cur = self.classes[&(f, n.clone())].parent.clone();
            let mut steps = 0;
            while let Some(c) = cur {
                if c == n || steps > 64 {
                    let span = self.prog.files[f]
                        .items
                        .iter()
                        .find_map(|i| match i {
                            Item::Class(c) if c.name == n => Some(c.span),
                            _ => None,
                        })
                        .unwrap_or_default();
                    self.error(err(span, format!("class `{n}` inherits from itself")));
                    self.classes.get_mut(&(f, n.clone())).unwrap().parent = None;
                    break;
                }
                steps += 1;
                cur = self.classes.get(&(f, c)).and_then(|i| i.parent.clone());
            }
        }
    }

    /// Looks up a member of class `c` and its ancestors.
    fn class_member(&self, f: usize, c: &str, pick: impl Fn(&ClassInfo) -> Option<Ty>) -> Option<Ty> {
        let mut cur = Some(c.to_string());
        let mut guard = 0;
        while let Some(name) = cur {
            let info = self.classes.get(&(f, name))?;
            if let Some(t) = pick(info) {
                return Some(t);
            }
            guard += 1;
            if guard > 64 {
                return None;
            }
            cur = info.parent.clone();
        }
        None
    }

    fn check_file(&mut self, f: usize) {
        self.file = f;
        let file = &self.prog.files[f];
        let mut builtins = HashMap::new();
        for c in NAMED_COLORS {
            builtins.insert(c.to_string(), Sym { ty: Ty::Color, res: Res::NamedColor, mutable: false });
        }
        for b in BUILTINS {
            builtins.insert(b.to_string(), Sym { ty: Ty::Err, res: Res::Builtin, mutable: false });
        }
        self.scopes = vec![builtins, HashMap::new()];
        let mut imports: Vec<(&String, &usize)> = self.prog.imports[f].iter().collect();
        imports.sort();
        for (name, &k) in imports {
            let real = self.prog.files[k].widgets.first().map_or(name.clone(), |w| w.name.clone());
            let span = file.imports.first().map_or_else(Span::default, |i| i.span);
            self.declare(name, Sym { ty: Ty::WidgetDef(k), res: Res::Global(k, real), mutable: false }, span);
        }
        if let Some(w) = file.widgets.first() {
            self.declare(&w.name, Sym { ty: Ty::WidgetDef(f), res: Res::Global(f, w.name.clone()), mutable: false }, w.span);
        }
        self.externs(f);
        if let Some(app) = &file.app {
            self.app_block(f, app);
        }
        for item in &file.items {
            match item {
                Item::Fn(d) => {
                    let t = self.fn_ty(d);
                    self.declare(&d.name, Sym { ty: t, res: Res::Global(f, d.name.clone()), mutable: false }, d.span);
                }
                Item::Class(c) => {
                    let sym = Sym { ty: Ty::ClassDef(f, c.name.clone()), res: Res::Global(f, c.name.clone()), mutable: false };
                    self.declare(&c.name, sym, c.span);
                }
                _ => {}
            }
        }
        for item in &file.items {
            match item {
                Item::Var(v) => {
                    if v.kind == VarKind::Const {
                        self.consts.insert((f, v.name.clone()));
                    }
                    self.var_decl(v, Res::Global(f, v.name.clone()));
                }
                Item::Print(e) => {
                    let t = self.expr(e, None);
                    self.not_void(&t, e.span);
                }
                _ => {}
            }
        }
        for item in &file.items {
            match item {
                Item::Fn(d) => self.fn_body(d),
                Item::Class(c) => self.class(c),
                _ => {}
            }
        }
        if let Some(w) = file.widgets.first() {
            self.widget(w);
        }
        if let Some(st) = &file.styles {
            self.styles(st);
        }
    }

    fn externs(&mut self, f: usize) {
        let prog = self.prog;
        for (xi, x) in prog.files[f].externs.iter().enumerate() {
            if !x.path.ends_with(".js") || !(x.path.starts_with("./") || x.path.starts_with("../")) {
                self.error(err(x.span, "an extern path must be a relative `.js` file, like \"./host/fs.js\""));
            } else if crate::module::extern_rel(prog, f, &x.path).is_none() {
                self.error(err(x.span, "an extern file must be inside the app's folder").note("it is copied next to the built page"));
            }
            let params = x.fns.iter().flat_map(|d| &d.params).chain(x.widgets.iter().flat_map(|w| &w.params));
            for p in params.filter(|p| p.default.is_some()) {
                self.error(err(p.span, "extern parameters cannot have default values"));
            }
            for d in &x.fns {
                let t = self.fn_ty(d);
                self.declare(&d.name, Sym { ty: t, res: Res::Global(f, d.name.clone()), mutable: false }, d.span);
            }
            for (wi, w) in x.widgets.iter().enumerate() {
                for p in &w.params {
                    self.ty_of(&p.ty);
                }
                self.declare(&w.name, Sym { ty: Ty::ExternWidget(f, xi, wi), res: Res::Global(f, w.name.clone()), mutable: false }, w.span);
            }
        }
    }

    /// `app` holds facts for the manifest, so every value must be written out.
    fn app_block(&mut self, f: usize, app: &App) {
        if f != self.prog.entry {
            self.error(err(app.span, "the `app` block belongs in the entry file"));
        }
        let mut seen: Vec<&str> = vec![];
        for p in &app.props {
            let want = match p.name.as_str() {
                "name" | "short_name" => Ty::Str,
                "color" | "background" => Ty::Color,
                "icons" | "files" => Ty::List(Box::new(Ty::Str)),
                n => {
                    self.error(err(p.span, format!("the `app` block has no property `{n}`")).note("use name, short_name, color, background, icons or files"));
                    continue;
                }
            };
            if seen.contains(&p.name.as_str()) {
                self.error(err(p.span, format!("`{}` is given twice", p.name)));
            }
            seen.push(&p.name);
            let got = self.expr(&p.value, Some(&want));
            self.expect_fits(&got, &want, p.value.span);
            let plain = |e: &Expr| matches!(&e.kind, ExprKind::Str(s) if s.iter().all(|x| matches!(x, StrSeg::Lit(_))));
            let literal = match &p.value.kind {
                ExprKind::List(xs) => xs.iter().all(plain),
                ExprKind::Color(_) => true,
                ExprKind::Name(n) => NAMED_COLORS.contains(&n.as_str()),
                _ => plain(&p.value),
            };
            if !literal {
                self.error(err(p.value.span, "`app` values must be written out, not computed"));
            }
        }
        if !seen.contains(&"name") {
            self.error(err(app.span, "the `app` block needs a `name`"));
        }
    }

    fn not_void(&mut self, t: &Ty, span: Span) {
        if *t == Ty::Void {
            self.error(err(span, "this expression has no value"));
        }
    }

    fn has_default(t: &Ty) -> bool {
        matches!(t, Ty::Int | Ty::Float | Ty::Str | Ty::Bool | Ty::List(_) | Ty::Map(..) | Ty::Opt(_) | Ty::Err)
    }

    fn var_decl(&mut self, v: &VarDecl, res: Res) -> Ty {
        let declared = v.ty.as_ref().map(|t| self.ty_of(t));
        let t = match (declared, &v.init) {
            (Some(t), Some(e)) => {
                let got = self.expr(e, Some(&t));
                self.expect_fits(&got, &t, e.span);
                t
            }
            (Some(t), None) => {
                if v.kind == VarKind::Const {
                    self.error(err(v.span, format!("const `{}` needs a value", v.name)));
                } else if !Self::has_default(&t) {
                    self.error(err(v.span, format!("`{}` needs an initial value", v.name)).note(format!("`{t}` has no default value")));
                }
                t
            }
            (None, Some(e)) => {
                let got = self.expr(e, None);
                match got {
                    Ty::Null => {
                        self.error(err(e.span, "cannot infer a type from `null`").note(format!("write the type: `{}: T? = null`", v.name)));
                        Ty::Err
                    }
                    Ty::Void => {
                        self.not_void(&got, e.span);
                        Ty::Err
                    }
                    Ty::WidgetDef(_) => Ty::Widget,
                    Ty::ClassDef(_, ref n) => {
                        self.error(err(e.span, format!("`{n}` is a class; call it to create an instance: `{n}(...)`")));
                        Ty::Err
                    }
                    t => t,
                }
            }
            (None, None) => {
                self.error(err(v.span, format!("`{}` needs a type or an initial value", v.name)));
                Ty::Err
            }
        };
        self.info.types.insert(v.id, t.clone());
        let sym = Sym { ty: t.clone(), res, mutable: v.kind != VarKind::Const };
        self.declare(&v.name, sym, v.span);
        t
    }

    fn params(&mut self, ps: &[Param]) {
        for p in ps {
            let t = self.ty_of(&p.ty);
            if let Some(d) = &p.default {
                let got = self.expr(d, Some(&t));
                self.expect_fits(&got, &t, d.span);
            }
            self.declare(&p.name, Sym { ty: t, res: Res::Local, mutable: true }, p.span);
        }
    }

    fn fn_body(&mut self, d: &FnDecl) {
        let ret = d.ret.as_ref().map_or(Ty::Void, |t| self.ty_of(t));
        self.push();
        self.params(&d.params);
        let saved = self.ret.replace(ret.clone());
        self.stmts(&d.body);
        self.ret = saved;
        self.pop();
        if !matches!(ret, Ty::Void | Ty::Err) && !returns(&d.body) {
            self.error(err(d.span, format!("`{}` must return {} on every path", d.name, a_ty(&ret))));
        }
    }

    fn class(&mut self, c: &ClassDecl) {
        let key = (self.file, c.name.clone());
        let saved_this = self.this_class.replace(key.clone());
        for v in &c.fields {
            if let Some(e) = &v.init {
                let want = self.classes[&key].fields.get(&v.name).map(|f| f.0.clone()).unwrap_or(Ty::Err);
                let got = self.expr(e, Some(&want));
                self.expect_fits(&got, &want, e.span);
            } else if v.ty.is_some() {
                let t = self.classes[&key].fields[&v.name].0.clone();
                if !Self::has_default(&t) && c.ctor.is_none() {
                    self.error(err(v.span, format!("field `{}` needs an initial value", v.name)));
                }
            }
            if let Some(t) = self.classes[&key].fields.get(&v.name) {
                self.info.types.insert(v.id, t.0.clone());
            }
        }
        if let Some(ctor) = &c.ctor {
            self.in_ctor = true;
            if c.parent.is_some() {
                let parent_needs_args = self
                    .class_member(self.file, &c.parent.as_ref().unwrap().0, |i| i.ctor.clone())
                    .is_some_and(|t| matches!(t, Ty::Fn(_, _, req) if req > 0));
                let calls_super = ctor.body.first().is_some_and(|s| {
                    matches!(&s.kind, StmtKind::Expr(e) if matches!(&e.kind, ExprKind::Call(f, _) if matches!(f.kind, ExprKind::Super)))
                });
                if parent_needs_args && !calls_super {
                    self.error(err(ctor.span, "`construct` must start with `super(...)`").note("the parent class's constructor takes arguments"));
                }
            }
            self.fn_body(ctor);
            self.in_ctor = false;
        }
        for m in &c.methods {
            self.static_ctx = m.is_static;
            self.fn_body(m);
            self.static_ctx = false;
        }
        for g in c.getters.iter().chain(&c.setters) {
            self.fn_body(g);
        }
        self.this_class = saved_this;
    }

    fn widget(&mut self, w: &Widget) {
        let f = self.file;
        self.push();
        for d in w.fns.iter().filter(|d| d.is_static) {
            let t = self.fn_ty(d);
            self.declare(&d.name, Sym { ty: t, res: Res::WidgetStatic(f), mutable: false }, d.span);
        }
        let statics_depth = self.scopes.len();
        self.push();
        for p in &w.params {
            let t = self.ty_of(&p.ty);
            if let Some(d) = &p.default {
                let got = self.expr(d, Some(&t));
                self.expect_fits(&got, &t, d.span);
            } else if f == self.prog.entry {
                self.error(err(p.span, format!("parameter `{}` of the app's root widget needs a default value", p.name)));
            }
            self.declare(&p.name, Sym { ty: t, res: Res::Param, mutable: false }, p.span);
        }
        for d in w.fns.iter().filter(|d| !d.is_static) {
            let t = self.fn_ty(d);
            self.declare(&d.name, Sym { ty: t, res: Res::Local, mutable: false }, d.span);
        }
        for v in &w.vars {
            let res = if v.kind == VarKind::Var { Res::Signal } else { Res::Local };
            self.var_decl(v, res);
        }
        for d in &w.fns {
            if d.is_static {
                let saved = self.scopes.split_off(statics_depth);
                self.fn_body(d);
                self.scopes.extend(saved);
            } else {
                self.fn_body(d);
            }
        }
        self.view(&w.view, None);
        self.pop();
        self.pop();
    }

    fn styles(&mut self, st: &Styles) {
        for rule in &st.rules {
            let Some(info) = self.ids[self.file].ids.get(&rule.id) else { continue };
            let el = element(&info.target);
            let under_stack = info.under_stack;
            let target = info.target.clone();
            for p in &rule.props {
                let Some(pt) = prop_type(el, &p.name) else {
                    self.error(err(p.span, format!("`{target}` has no property `{}`", p.name)));
                    continue;
                };
                match pt {
                    PT::Id | PT::Bind => {
                        self.error(err(p.span, format!("`{}` cannot be set in a styles rule", p.name)));
                        continue;
                    }
                    PT::Pos if !under_stack => {
                        self.error(err(p.span, format!("`{}` only works on a direct child of a `stack`", p.name)));
                        continue;
                    }
                    _ => {}
                }
                self.prop_value(pt, &p.value);
                if !self.is_const(&p.value) {
                    self.error(err(p.value.span, "style rules need constant values").note("set changing values with named arguments on the element"));
                }
            }
        }
    }

    fn is_const(&self, e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Color(_) | ExprKind::Bool(_) | ExprKind::Theme(_) => true,
            ExprKind::Str(segs) => segs.iter().all(|s| matches!(s, StrSeg::Lit(_))),
            ExprKind::Unary(_, a) => self.is_const(a),
            ExprKind::Binary(_, a, b) => self.is_const(a) && self.is_const(b),
            ExprKind::List(xs) => xs.iter().all(|x| self.is_const(x)),
            ExprKind::Name(n) => match self.info.res.get(&e.id) {
                Some(Res::NamedColor | Res::Enum) => true,
                Some(Res::Global(f, _)) => self.consts.contains(&(*f, n.clone())),
                _ => false,
            },
            _ => false,
        }
    }

    // ---- views ----

    fn view(&mut self, items: &[View], parent: Option<&str>) {
        for v in items {
            match v {
                View::Invoke(inv) => self.invoke(inv, parent),
                View::Show { cond, then, els, .. } => {
                    let t = self.expr(cond, Some(&Ty::Bool));
                    self.expect_fits(&t, &Ty::Bool, cond.span);
                    let (nt, ne) = self.narrowing(cond);
                    let (nt, ne) = if matches!(v, View::Show { negate: true, .. }) { (ne, nt) } else { (nt, ne) };
                    self.push_narrowed(nt);
                    self.view(then, parent);
                    self.pop();
                    self.push_narrowed(ne);
                    self.view(els, parent);
                    self.pop();
                }
                View::For { var, iter, key, body, span } => {
                    let it = self.expr(iter, None);
                    let elem = self.elem_ty(&it, iter.span);
                    self.push();
                    self.declare(var, Sym { ty: elem, res: Res::LoopVar, mutable: false }, *span);
                    if let Some(k) = key {
                        let kt = self.expr(k, None);
                        self.not_void(&kt, k.span);
                    }
                    self.view(body, parent);
                    self.pop();
                }
                View::Handler { span, .. } => {
                    self.error(err(*span, "event clauses must be directly inside an @ invocation"));
                }
            }
        }
    }

    fn elem_ty(&mut self, it: &Ty, span: Span) -> Ty {
        match it {
            Ty::List(t) => (**t).clone(),
            Ty::Map(k, _) => (**k).clone(),
            Ty::Str => Ty::Str,
            Ty::Err => Ty::Err,
            other => {
                self.error(err(span, format!("cannot loop over a `{other}`")).note("loop over a list, a map or a string"));
                Ty::Err
            }
        }
    }

    fn invoke(&mut self, inv: &Invoke, parent: Option<&str>) {
        let Some(name) = &inv.target else {
            if !inv.args.is_empty() || !inv.body.is_empty() {
                self.error(err(inv.span, "`@children` takes no arguments or children"));
            }
            return;
        };
        let handlers: Vec<&View> = inv.body.iter().filter(|v| matches!(v, View::Handler { .. })).collect();
        let rest: Vec<View> = inv.body.iter().filter(|v| !matches!(v, View::Handler { .. })).cloned().collect();
        if let Some(el) = element(name) {
            self.info.res.insert(inv.id, Res::Builtin);
            self.element_args(inv, el, parent);
            for h in handlers {
                self.handler(h, Some(el.name));
            }
            if !el.children && !rest.is_empty() {
                self.error(err(inv.target_span, format!("`{}` cannot have children", el.name)));
            }
            self.view(&rest, Some(el.name));
            return;
        }
        let Some(sym) = self.lookup(name) else {
            let mut d = err(inv.target_span, format!("unknown widget `{name}`"));
            if name.starts_with(|c: char| c.is_ascii_uppercase()) {
                d = d.note(format!("import it, for example `import \"./{}.wsp\"`", name.to_lowercase()));
            }
            self.error(d);
            return;
        };
        self.info.res.insert(inv.id, sym.res.clone());
        match sym.ty {
            Ty::WidgetDef(k) => self.user_args(inv, k, parent),
            Ty::ExternWidget(f, xi, wi) => {
                let w = &self.prog.files[f].externs[xi].widgets[wi];
                let sig = WSig {
                    name: w.name.clone(),
                    params: w.params.iter().map(|p| (p.name.clone(), self.ty_of_in(f, &p.ty), false)).collect(),
                    statics: HashMap::new(),
                };
                self.sig_args(inv, &sig, parent);
                if !rest.is_empty() {
                    self.error(err(inv.target_span, format!("`{name}` is an extern widget and cannot have children")));
                }
            }
            Ty::Widget => {
                for a in &inv.args {
                    match &a.name {
                        None => self.error(err(a.value.span, "a widget value takes only named arguments")),
                        Some((n, s)) => match prop_type(None, n) {
                            Some(pt) => self.prop(n, *s, pt, &a.value, parent),
                            None => {
                                let t = self.expr(&a.value, None);
                                self.not_void(&t, a.value.span);
                            }
                        },
                    }
                }
            }
            Ty::Err => {}
            _ => self.error(err(inv.target_span, format!("`{name}` is not a widget"))),
        }
        for h in handlers {
            self.handler(h, None);
        }
        self.view(&rest, None);
    }

    fn element_args(&mut self, inv: &Invoke, el: &Element, parent: Option<&str>) {
        let mut seen: Vec<&str> = vec![];
        let mut positional = 0;
        for a in &inv.args {
            match &a.name {
                None => {
                    positional += 1;
                    match el.positional {
                        Some((_, pt)) if positional == 1 => self.prop_value(pt, &a.value),
                        Some(_) => self.error(err(a.value.span, format!("`{}` takes one positional argument", el.name))),
                        None => self.error(err(a.value.span, format!("`{}` takes no positional argument", el.name)).note("use named arguments, like `placeholder: \"...\"`")),
                    }
                }
                Some((n, s)) => {
                    if seen.contains(&n.as_str()) {
                        self.error(err(*s, format!("`{n}` is given twice")));
                    }
                    seen.push(n);
                    if (el.name, n.as_str()) == ("frame", "sandbox") && !matches!(a.value.kind, ExprKind::Bool(_)) {
                        self.error(err(a.value.span, "`sandbox` must be `true` or `false`, not an expression"));
                    }
                    match prop_type(Some(el), n) {
                        Some(pt) => self.prop(n, *s, pt, &a.value, parent),
                        None => self.error(err(*s, format!("`{}` has no property `{n}`", el.name))),
                    }
                }
            }
        }
        if seen.contains(&"bind") && seen.contains(&"value") {
            self.error(err(inv.span, "`bind` and `value` cannot be used together").note("`bind` already shows the variable's value"));
        }
    }

    fn user_args(&mut self, inv: &Invoke, k: usize, parent: Option<&str>) {
        let Some(sig) = self.widgets[k].clone() else { return };
        self.sig_args(inv, &sig, parent);
    }

    /// Types `ty` as if written in file `f` (class names resolve there).
    fn ty_of_in(&mut self, f: usize, ty: &TypeExpr) -> Ty {
        let saved = std::mem::replace(&mut self.file, f);
        let t = self.ty_of(ty);
        self.file = saved;
        t
    }

    fn sig_args(&mut self, inv: &Invoke, sig: &WSig, parent: Option<&str>) {
        let mut given: Vec<String> = vec![];
        let mut positional = 0;
        for a in &inv.args {
            match &a.name {
                None => {
                    match sig.params.get(positional) {
                        Some((pn, pt, _)) => {
                            let got = self.expr(&a.value, Some(pt));
                            self.expect_fits(&got, pt, a.value.span);
                            given.push(pn.clone());
                        }
                        None => self.error(err(a.value.span, format!("`{}` takes {} positional argument(s)", sig.name, sig.params.len()))),
                    }
                    positional += 1;
                }
                Some((n, s)) => {
                    if given.contains(n) {
                        self.error(err(*s, format!("`{n}` is given twice")));
                    }
                    given.push(n.clone());
                    if let Some((_, pt, _)) = sig.params.iter().find(|p| p.0 == *n) {
                        let got = self.expr(&a.value, Some(pt));
                        self.expect_fits(&got, pt, a.value.span);
                    } else if let Some(pt) = prop_type(None, n) {
                        self.prop(n, *s, pt, &a.value, parent);
                    } else {
                        self.error(err(*s, format!("`{}` has no parameter or property `{n}`", sig.name)));
                    }
                }
            }
        }
        for (pn, _, has_default) in &sig.params {
            if !has_default && !given.contains(pn) {
                self.error(err(inv.target_span, format!("`{}` needs a value for `{pn}`", sig.name)));
            }
        }
    }

    fn prop(&mut self, name: &str, span: Span, pt: PT, e: &Expr, parent: Option<&str>) {
        match pt {
            PT::Id => {}
            PT::Bind => {
                let ok = match &e.kind {
                    ExprKind::Name(n) => match self.lookup(n) {
                        Some(sym) => {
                            self.info.res.insert(e.id, sym.res.clone());
                            self.info.types.insert(e.id, sym.ty.clone());
                            if sym.res != Res::Signal {
                                self.error(err(e.span, "`bind` needs a reactive `var` of the widget"));
                            } else if !matches!(sym.ty, Ty::Str | Ty::Err) {
                                self.error(err(e.span, format!("`bind` works only with `string` vars, not `{}`", sym.ty)).note("use `value:` and a `change` clause to convert"));
                            }
                            true
                        }
                        None => false,
                    },
                    _ => false,
                };
                if !ok {
                    self.error(err(e.span, "`bind` needs the name of a reactive `var`"));
                }
            }
            PT::Pos if parent != Some("stack") => {
                self.error(err(span, format!("`{name}` only works on a direct child of a `stack`")).note("use padding or margin elsewhere"));
            }
            _ => self.prop_value(pt, e),
        }
    }

    fn prop_value(&mut self, pt: PT, e: &Expr) {
        let want = match pt {
            PT::Int | PT::Pos => Ty::Int,
            PT::Float => Ty::Float,
            PT::Str => Ty::Str,
            PT::Bool => Ty::Bool,
            PT::Color => Ty::Color,
            PT::Align => Ty::Enum("alignment"),
            PT::Main => Ty::Enum("main_align"),
            PT::Cross => Ty::Enum("cross_align"),
            PT::Size => {
                self.allow_theme = true;
                let got = self.expr(e, Some(&Ty::Int));
                if let ExprKind::List(xs) = &e.kind {
                    if ![1, 2, 4].contains(&xs.len()) {
                        self.error(err(e.span, "padding and margin take 1, 2 or 4 numbers"));
                    }
                }
                if !matches!(&got, Ty::Int | Ty::Err) && !matches!(&got, Ty::List(t) if **t == Ty::Int) {
                    self.error(err(e.span, format!("expected `int` or `list<int>`, found `{got}`")));
                }
                return;
            }
            PT::Id | PT::Bind => return,
        };
        self.allow_theme = true;
        let got = self.expr(e, Some(&want));
        self.expect_fits(&got, &want, e.span);
    }

    fn handler(&mut self, h: &View, el: Option<&str>) {
        let View::Handler { event, param, combo, body, span } = h else { return };
        if *event == "submit" && el != Some("input") {
            self.error(err(*span, "`submit` only works on `input`"));
        }
        if *event == "message" && el != Some("frame") {
            self.error(err(*span, "`message` only works on `frame`"));
        }
        if *event == "change" && !matches!(el, Some("input" | "textarea")) {
            self.error(err(*span, "`change` only works on `input` and `textarea`"));
        }
        if let Some((c, cs)) = combo {
            if let Err(m) = key_combo(c) {
                self.error(err(*cs, m));
            }
        }
        self.push();
        if let Some((p, ps)) = param {
            let t = match *event {
                "hover" => Ty::Bool,
                "change" | "message" => Ty::Str,
                _ => {
                    self.error(err(*ps, format!("`{event}` has no parameter")));
                    Ty::Err
                }
            };
            self.declare(p, Sym { ty: t, res: Res::Local, mutable: false }, *ps);
        }
        let saved = self.ret.replace(Ty::Void);
        self.stmts(body);
        self.ret = saved;
        self.pop();
    }

    // ---- statements ----

    fn stmts(&mut self, ss: &[Stmt]) {
        for s in ss {
            self.stmt(s);
        }
    }

    fn block(&mut self, ss: &[Stmt], narrowed: Vec<(String, Sym)>) {
        self.push_narrowed(narrowed);
        self.stmts(ss);
        self.pop();
    }

    fn stmt(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Var(v) => {
                self.var_decl(v, Res::Local);
            }
            StmtKind::Fn(d) => {
                let t = self.fn_ty(d);
                self.declare(&d.name, Sym { ty: t, res: Res::Local, mutable: false }, d.span);
                self.fn_body(d);
            }
            StmtKind::If(c, then, els) => {
                let t = self.expr(c, Some(&Ty::Bool));
                self.expect_fits(&t, &Ty::Bool, c.span);
                let (nt, ne) = self.narrowing(c);
                self.block(then, nt);
                self.block(els, ne);
            }
            StmtKind::While(c, body) => {
                let t = self.expr(c, Some(&Ty::Bool));
                self.expect_fits(&t, &Ty::Bool, c.span);
                self.block(body, vec![]);
            }
            StmtKind::For(var, iter, body) => {
                let it = self.expr(iter, None);
                let elem = self.elem_ty(&it, iter.span);
                self.push();
                self.declare(var, Sym { ty: elem, res: Res::Local, mutable: false }, s.span);
                self.stmts(body);
                self.pop();
            }
            StmtKind::Return(v) => match (self.ret.clone(), v) {
                (None, _) => self.error(err(s.span, "`return` outside a function")),
                (Some(Ty::Void), Some(e)) => {
                    self.expr(e, None);
                    self.error(err(e.span, "this function does not return a value").note("declare a return type with `-> type`"));
                }
                (Some(Ty::Void), None) => {}
                (Some(t), None) => self.error(err(s.span, format!("missing return value of type `{t}`"))),
                (Some(t), Some(e)) => {
                    let got = self.expr(e, Some(&t));
                    self.expect_fits(&got, &t, e.span);
                }
            },
            StmtKind::Print(e) => {
                let t = self.expr(e, None);
                self.not_void(&t, e.span);
            }
            StmtKind::Assign(lhs, op, rhs) => {
                let lt = self.lvalue(lhs);
                if *op == "=" {
                    let got = self.expr(rhs, Some(&lt));
                    self.expect_fits(&got, &lt, rhs.span);
                } else {
                    let rt = self.expr(rhs, None);
                    let bin = &op[..1];
                    let res = self.binop_ty(bin, &lt, &rt, s.span);
                    if !self.fits(&res, &lt) {
                        let mut d = err(s.span, format!("`{op}` gives {}, which cannot be stored in {}", a_ty(&res), a_ty(&lt)));
                        if res == Ty::Float && lt == Ty::Int {
                            d = d.note("`/` always gives a float; write `x = int(x / y)`");
                        }
                        self.error(d);
                    }
                }
            }
            StmtKind::Step(e, op) => {
                let t = self.lvalue(e);
                if !numeric(&t) {
                    self.error(err(s.span, format!("`{op}` needs a number, not `{t}`")));
                }
            }
            StmtKind::Expr(e) => {
                self.expr(e, None);
            }
        }
    }

    fn lvalue(&mut self, e: &Expr) -> Ty {
        let t = match &e.kind {
            ExprKind::Name(n) => match self.lookup(n) {
                Some(sym) => {
                    self.info.res.insert(e.id, sym.res.clone());
                    if !sym.mutable {
                        let note = match sym.res {
                            Res::Param => "widget parameters are read-only inputs; copy one into a `var` to change it",
                            Res::LoopVar => "loop variables cannot be assigned",
                            Res::Global(..) | Res::Local if matches!(sym.ty, Ty::Fn(..) | Ty::ClassDef(..) | Ty::WidgetDef(_)) => {
                                "functions, classes and widgets cannot be assigned"
                            }
                            _ => "declare it with `var` or `let` to change it",
                        };
                        self.error(err(e.span, format!("cannot assign to `{n}`")).note(note));
                    }
                    sym.ty
                }
                None => match self.this_member(n, true) {
                    Some(t) => {
                        self.info.res.insert(e.id, Res::ThisMember);
                        t
                    }
                    None => {
                        self.error(err(e.span, format!("unknown name `{n}`")));
                        Ty::Err
                    }
                },
            },
            ExprKind::Member(obj, name) => {
                let ot = self.expr(obj, None);
                match &ot {
                    Ty::Class(f, c) => self.writable_member(*f, c, name, e.span),
                    Ty::Err => Ty::Err,
                    _ => {
                        self.error(err(e.span, format!("cannot assign to `{name}` of a `{ot}`")));
                        Ty::Err
                    }
                }
            }
            ExprKind::Index(obj, idx) => {
                let ot = self.expr(obj, None);
                match &ot {
                    Ty::List(t) => {
                        let it = self.expr(idx, Some(&Ty::Int));
                        self.expect_fits(&it, &Ty::Int, idx.span);
                        (**t).clone()
                    }
                    Ty::Map(k, v) => {
                        let it = self.expr(idx, Some(k));
                        self.expect_fits(&it, k, idx.span);
                        (**v).clone()
                    }
                    Ty::Err => Ty::Err,
                    _ => {
                        self.error(err(e.span, format!("cannot assign into a `{ot}`")));
                        Ty::Err
                    }
                }
            }
            _ => Ty::Err,
        };
        self.info.types.insert(e.id, t.clone());
        t
    }

    fn writable_member(&mut self, f: usize, c: &str, name: &str, span: Span) -> Ty {
        let in_ctor = self.in_ctor;
        if let Some(t) = self.class_member(f, c, |i| i.fields.get(name).map(|(t, m)| if *m || in_ctor { t.clone() } else { Ty::Null })) {
            if t == Ty::Null {
                self.error(err(span, format!("`{name}` is a const field")).note("const fields can only be set in `construct`"));
                return Ty::Err;
            }
            return t;
        }
        if let Some(t) = self.class_member(f, c, |i| i.setters.get(name).cloned()) {
            return t;
        }
        if self.class_member(f, c, |i| i.getters.get(name).cloned()).is_some() {
            self.error(err(span, format!("`{name}` has a getter but no setter")));
        } else {
            self.error(err(span, format!("`{c}` has no field `{name}`")));
        }
        Ty::Err
    }

    /// A field, getter or method of `this`, used without `this.` inside a class.
    fn this_member(&mut self, name: &str, write: bool) -> Option<Ty> {
        let (f, c) = self.this_class.clone()?;
        if self.static_ctx {
            return self.class_member(f, &c, |i| i.statics.get(name).cloned());
        }
        if write {
            let has = self.class_member(f, &c, |i| {
                (i.fields.contains_key(name) || i.setters.contains_key(name) || i.getters.contains_key(name)).then_some(Ty::Void)
            });
            return has.map(|_| self.writable_member(f, &c, name, Span::default()));
        }
        self.class_member(f, &c, |i| {
            i.fields.get(name).map(|x| x.0.clone()).or_else(|| i.getters.get(name).cloned()).or_else(|| i.methods.get(name).cloned())
        })
    }

    // ---- narrowing: `x != null` makes `x` non-null in the branch ----

    fn narrowing(&mut self, cond: &Expr) -> (Vec<(String, Sym)>, Vec<(String, Sym)>) {
        if let ExprKind::Binary(op @ ("!=" | "=="), a, b) = &cond.kind {
            if let (ExprKind::Name(n), ExprKind::Null) = (&a.kind, &b.kind) {
                if let Some(sym) = self.lookup(n) {
                    if let Ty::Opt(inner) = &sym.ty {
                        let narrowed = vec![(n.clone(), Sym { ty: (**inner).clone(), ..sym })];
                        return if *op == "!=" { (narrowed, vec![]) } else { (vec![], narrowed) };
                    }
                }
            }
        }
        (vec![], vec![])
    }

    fn push_narrowed(&mut self, syms: Vec<(String, Sym)>) {
        self.push();
        for (n, s) in syms {
            self.scopes.last_mut().unwrap().insert(n, s);
        }
    }

    // ---- expressions ----

    fn expr(&mut self, e: &Expr, want: Option<&Ty>) -> Ty {
        let allow_theme = std::mem::replace(&mut self.allow_theme, false);
        let t = self.expr_kind(e, want, allow_theme);
        self.info.types.insert(e.id, t.clone());
        t
    }

    fn expr_kind(&mut self, e: &Expr, want: Option<&Ty>, allow_theme: bool) -> Ty {
        match &e.kind {
            ExprKind::Int(_) => Ty::Int,
            ExprKind::Float(_) => Ty::Float,
            ExprKind::Color(_) => Ty::Color,
            ExprKind::Bool(_) => Ty::Bool,
            ExprKind::Null => Ty::Null,
            ExprKind::Str(segs) => {
                for s in segs {
                    if let StrSeg::Expr(x) = s {
                        let t = self.expr(x, None);
                        self.not_void(&t, x.span);
                    }
                }
                Ty::Str
            }
            ExprKind::This => match (&self.this_class, self.static_ctx) {
                (Some((f, c)), false) => Ty::Class(*f, c.clone()),
                _ => {
                    self.error(err(e.span, "`this` is only available in class methods"));
                    Ty::Err
                }
            },
            ExprKind::Super => {
                self.error(err(e.span, "`super` must be called or followed by `.method`"));
                Ty::Err
            }
            ExprKind::Theme(name) => {
                if !allow_theme {
                    self.error(err(e.span, "theme tokens can only be used directly as a property value").note("for example `bg: theme.primary`"));
                }
                match self.info.theme.iter().find(|(n, _)| n == name) {
                    Some((_, t)) => t.clone(),
                    None => {
                        self.error(err(e.span, format!("the app theme has no token `{name}`")));
                        Ty::Err
                    }
                }
            }
            ExprKind::Name(n) => self.name(e, n, want),
            ExprKind::Unary(op, a) => {
                let t = self.expr(a, None);
                if *op == "not" {
                    self.expect_fits(&t, &Ty::Bool, a.span);
                    Ty::Bool
                } else if numeric(&t) {
                    t
                } else {
                    self.error(err(e.span, format!("cannot negate a `{t}`")));
                    Ty::Err
                }
            }
            ExprKind::Binary(op, a, b) => self.binary(e, op, a, b),
            ExprKind::Ternary(c, a, b) => {
                let ct = self.expr(c, Some(&Ty::Bool));
                self.expect_fits(&ct, &Ty::Bool, c.span);
                let (nt, ne) = self.narrowing(c);
                self.push_narrowed(nt);
                let at = self.expr(a, want);
                self.pop();
                self.push_narrowed(ne);
                let bt = self.expr(b, want);
                self.pop();
                self.unify(at, bt, e.span)
            }
            ExprKind::Call(callee, args) => self.call(e, callee, args, want),
            ExprKind::Member(obj, name) => {
                if matches!(obj.kind, ExprKind::Super) {
                    self.error(err(e.span, "call the parent method: `super.name(...)`"));
                    return Ty::Err;
                }
                let ot = self.expr(obj, None);
                self.member(&ot, name, e.span)
            }
            ExprKind::Index(obj, idx) => {
                let ot = self.expr(obj, None);
                match &ot {
                    Ty::List(t) => {
                        let it = self.expr(idx, Some(&Ty::Int));
                        self.expect_fits(&it, &Ty::Int, idx.span);
                        (**t).clone()
                    }
                    Ty::Str => {
                        let it = self.expr(idx, Some(&Ty::Int));
                        self.expect_fits(&it, &Ty::Int, idx.span);
                        Ty::Str
                    }
                    Ty::Map(k, v) => {
                        let it = self.expr(idx, Some(k));
                        self.expect_fits(&it, k, idx.span);
                        // shortcut: a missing key reads as JS `undefined` but is typed `V`, not `V?`; make it `V?` once narrowing covers index expressions.
                        (**v).clone()
                    }
                    Ty::Err => {
                        self.expr(idx, None);
                        Ty::Err
                    }
                    _ => {
                        self.error(err(e.span, format!("cannot index a `{ot}`")));
                        Ty::Err
                    }
                }
            }
            ExprKind::List(items) => {
                let want_elem = match want {
                    Some(Ty::List(t)) => Some((**t).clone()),
                    _ => None,
                };
                if items.is_empty() {
                    return match want_elem {
                        Some(t) => Ty::List(Box::new(t)),
                        None => {
                            self.error(err(e.span, "cannot infer the type of an empty list").note("add a type, like `var xs: list<int> = []`"));
                            Ty::Err
                        }
                    };
                }
                let mut elem = want_elem.clone();
                for x in items {
                    let t = self.expr(x, elem.as_ref());
                    elem = Some(match elem {
                        None => t,
                        Some(cur) if self.fits(&t, &cur) => cur,
                        Some(cur) if want_elem.is_none() && self.fits(&cur, &t) => t,
                        Some(cur) => {
                            self.error(err(x.span, format!("expected `{cur}`, found `{t}`")));
                            cur
                        }
                    });
                }
                Ty::List(Box::new(elem.unwrap_or(Ty::Err)))
            }
            ExprKind::Map(entries) => {
                let (k, want_v) = match want {
                    Some(Ty::Map(k, v)) => ((**k).clone(), Some((**v).clone())),
                    _ => (Ty::Str, None),
                };
                if !entries.is_empty() && k != Ty::Str {
                    self.error(err(e.span, "map literal keys are names, so the key type must be `string`"));
                }
                if entries.is_empty() && want_v.is_none() {
                    self.error(err(e.span, "cannot infer the type of an empty map").note("add a type, like `var m: map<string,int> = {}`"));
                    return Ty::Err;
                }
                let mut val = want_v.clone();
                for (_, x) in entries {
                    let t = self.expr(x, val.as_ref());
                    val = Some(match val {
                        None => t,
                        Some(cur) if self.fits(&t, &cur) => cur,
                        Some(cur) => {
                            self.error(err(x.span, format!("expected `{cur}`, found `{t}`")));
                            cur
                        }
                    });
                }
                Ty::Map(Box::new(k), Box::new(val.unwrap_or(Ty::Err)))
            }
            ExprKind::Lambda(params, body) => {
                self.push();
                self.params(params);
                let ps: Vec<Ty> = params.iter().map(|p| self.ty_of(&p.ty)).collect();
                let req = params.iter().filter(|p| p.default.is_none()).count();
                let saved = self.ret.take();
                let r = self.expr(body, None);
                self.ret = saved;
                self.pop();
                Ty::Fn(ps, Box::new(r), req)
            }
        }
    }

    fn name(&mut self, e: &Expr, n: &str, want: Option<&Ty>) -> Ty {
        if let Some(sym) = self.lookup(n) {
            if sym.res == Res::Builtin {
                self.error(err(e.span, format!("`{n}` must be called, like `{n}(x)`")));
                return Ty::Err;
            }
            self.info.res.insert(e.id, sym.res);
            return sym.ty;
        }
        if let Some(Ty::Enum(kind)) = want {
            if enum_values(kind).contains(&n) {
                self.info.res.insert(e.id, Res::Enum);
                return Ty::Enum(kind);
            }
            self.error(err(e.span, format!("`{n}` is not a valid `{kind}`")).note(format!("use one of: {}", enum_values(kind).join(", "))));
            return Ty::Err;
        }
        if let Some(t) = self.this_member(n, false) {
            let res = match (&self.this_class, self.static_ctx) {
                (Some((f, c)), true) => Res::ClassStatic(*f, c.clone()),
                _ => Res::ThisMember,
            };
            self.info.res.insert(e.id, res);
            return t;
        }
        self.error(err(e.span, format!("unknown name `{n}`")));
        Ty::Err
    }

    fn binop_ty(&mut self, op: &str, lt: &Ty, rt: &Ty, span: Span) -> Ty {
        if *lt == Ty::Err || *rt == Ty::Err {
            return match op {
                "<" | "<=" | ">" | ">=" | "==" | "!=" | "and" | "or" | "in" | "is" => Ty::Bool,
                _ => Ty::Err,
            };
        }
        let bad = |ck: &mut Ck| {
            ck.error(err(span, format!("`{op}` cannot be used with `{lt}` and `{rt}`")));
            Ty::Err
        };
        match op {
            "+" if *lt == Ty::Str && *rt == Ty::Str => Ty::Str,
            "+" | "-" | "*" | "%" if numeric(lt) && numeric(rt) => {
                if *lt == Ty::Int && *rt == Ty::Int {
                    Ty::Int
                } else {
                    Ty::Float
                }
            }
            "/" | "**" if numeric(lt) && numeric(rt) => Ty::Float,
            "+" if *lt == Ty::Str || *rt == Ty::Str => {
                self.error(err(span, format!("`+` cannot join `{lt}` and `{rt}`")).note("use interpolation: \"${a}${b}\""));
                Ty::Err
            }
            "<" | "<=" | ">" | ">=" if (numeric(lt) && numeric(rt)) || (*lt == Ty::Str && *rt == Ty::Str) => Ty::Bool,
            "==" | "!=" => {
                if self.fits(lt, rt) || self.fits(rt, lt) || (numeric(lt) && numeric(rt)) {
                    Ty::Bool
                } else {
                    self.error(err(span, format!("cannot compare `{lt}` with `{rt}`")));
                    Ty::Bool
                }
            }
            "and" | "or" if *lt == Ty::Bool && *rt == Ty::Bool => Ty::Bool,
            "in" => {
                let ok = match rt {
                    Ty::List(t) => self.fits(lt, t),
                    Ty::Map(k, _) => self.fits(lt, k),
                    Ty::Str => *lt == Ty::Str,
                    _ => false,
                };
                if !ok {
                    return bad(self);
                }
                Ty::Bool
            }
            _ => bad(self),
        }
    }

    fn binary(&mut self, e: &Expr, op: &str, a: &Expr, b: &Expr) -> Ty {
        if op == "is" {
            self.expr(a, None);
            match &b.kind {
                ExprKind::Null => {}
                ExprKind::Name(n) if ["int", "float", "string", "bool", "color"].contains(&n.as_str()) => {}
                _ => {
                    let t = self.expr(b, None);
                    if !matches!(t, Ty::ClassDef(..) | Ty::Err) {
                        self.error(err(b.span, "`is` needs a class, a type name or `null` on the right"));
                    }
                }
            }
            return Ty::Bool;
        }
        let want = if matches!(op, "and" | "or") { Some(&Ty::Bool) } else { None };
        let lt = self.expr(a, want);
        let rt = self.expr(b, if matches!(op, "==" | "!=") { Some(&lt) } else { want });
        self.binop_ty(op, &lt, &rt, e.span)
    }

    fn args(&mut self, name: &str, params: &[Ty], req: usize, args: &[Expr], span: Span) {
        if args.len() < req || args.len() > params.len() {
            let count = if req == params.len() { req.to_string() } else { format!("{req} to {}", params.len()) };
            self.error(err(span, format!("`{name}` takes {count} argument(s), but {} were given", args.len())));
        }
        for (i, a) in args.iter().enumerate() {
            let want = params.get(i);
            let got = self.expr(a, want);
            if let Some(w) = want {
                self.expect_fits(&got, w, a.span);
            }
        }
    }

    fn call_fn(&mut self, name: &str, t: &Ty, args: &[Expr], span: Span) -> Ty {
        match t {
            Ty::Fn(ps, r, req) => {
                self.args(name, ps, *req, args, span);
                (**r).clone()
            }
            _ => {
                for a in args {
                    self.expr(a, None);
                }
                Ty::Err
            }
        }
    }

    fn call(&mut self, e: &Expr, callee: &Expr, args: &[Expr], want: Option<&Ty>) -> Ty {
        // builtins: int(x), float(x), use_theme(name)
        if let ExprKind::Name(n) = &callee.kind {
            if self.lookup(n).is_some_and(|s| s.res == Res::Builtin) {
                self.info.res.insert(callee.id, Res::Builtin);
                return self.builtin_call(n, args, e.span, want);
            }
        }
        if let ExprKind::Super = callee.kind {
            let parent = self.this_class.as_ref().and_then(|(f, c)| self.classes[&(*f, c.clone())].parent.clone().map(|p| (*f, p)));
            if !self.in_ctor || parent.is_none() {
                self.error(err(callee.span, "`super(...)` can only be called in the `construct` of a class with a parent"));
                return Ty::Err;
            }
            let (f, p) = parent.unwrap();
            let ctor = self.class_member(f, &p, |i| i.ctor.clone()).unwrap_or(Ty::Fn(vec![], Box::new(Ty::Void), 0));
            self.call_fn(&p, &ctor, args, e.span);
            return Ty::Void;
        }
        if let ExprKind::Member(obj, m) = &callee.kind {
            if matches!(obj.kind, ExprKind::Super) {
                let found = self.this_class.as_ref().and_then(|(f, c)| {
                    let p = self.classes[&(*f, c.clone())].parent.clone()?;
                    self.class_member(*f, &p, |i| i.methods.get(m).cloned())
                });
                return match found {
                    Some(t) if !self.static_ctx => self.call_fn(m, &t, args, e.span),
                    _ => {
                        self.error(err(callee.span, format!("the parent class has no method `{m}`")));
                        Ty::Err
                    }
                };
            }
            let ot = self.expr(obj, None);
            return self.method_call(&ot, m, args, callee.span);
        }
        let ct = self.expr(callee, None);
        match &ct {
            Ty::ClassDef(f, c) => {
                let ctor = self.class_member(*f, c, |i| i.ctor.clone()).unwrap_or(Ty::Fn(vec![], Box::new(Ty::Void), 0));
                self.call_fn(c, &ctor, args, e.span);
                Ty::Class(*f, c.clone())
            }
            Ty::Fn(..) => {
                let name = if let ExprKind::Name(n) = &callee.kind { n.clone() } else { "function".into() };
                self.call_fn(&name, &ct, args, e.span)
            }
            Ty::WidgetDef(_) | Ty::Widget => {
                self.error(err(callee.span, "widgets are shown with `@`, not called"));
                Ty::Err
            }
            Ty::Err => {
                for a in args {
                    self.expr(a, None);
                }
                Ty::Err
            }
            _ => {
                self.error(err(callee.span, format!("a `{ct}` cannot be called")));
                Ty::Err
            }
        }
    }

    fn builtin_call(&mut self, n: &str, args: &[Expr], span: Span, want: Option<&Ty>) -> Ty {
        match n {
            "after" => return self.after_call(args, span),
            "save" | "load" | "download" | "download_zip" | "pick_files" | "wisp_build" | "wisp_fmt" => {
                return self.service_call(n, args, span, want)
            }
            _ => {}
        }
        if args.len() != 1 {
            self.error(err(span, format!("`{n}` takes 1 argument")));
            for a in args {
                self.expr(a, None);
            }
            return Ty::Err;
        }
        let t = self.expr(&args[0], None);
        match n {
            "cancel" => {
                self.expect_fits(&t, &Ty::Int, args[0].span);
                Ty::Void
            }
            "use_theme" => {
                self.expect_fits(&t, &Ty::Str, args[0].span);
                if let ExprKind::Str(segs) = &args[0].kind {
                    if let [StrSeg::Lit(name)] = segs.as_slice() {
                        let entry = &self.prog.files[self.prog.entry];
                        if name != "base" && !entry.themes.iter().any(|t| t.name.as_deref() == Some(name)) {
                            self.error(err(args[0].span, format!("the app has no theme named `{name}`")).note("`base` selects the unnamed theme"));
                        }
                    }
                }
                Ty::Void
            }
            _ => {
                if !matches!(t, Ty::Int | Ty::Float | Ty::Str | Ty::Err) {
                    self.error(err(args[0].span, format!("`{n}` converts numbers and strings, not `{t}`")));
                }
                if n == "int" {
                    Ty::Int
                } else {
                    Ty::Float
                }
            }
        }
    }

    /// Browser services: storage, files and the compiler. Each checks its own arguments.
    /// `want` is the type the caller expects; `load` passes it on to its fallback, so `load("k", {})` works.
    fn service_call(&mut self, n: &str, args: &[Expr], span: Span, want_back: Option<&Ty>) -> Ty {
        let files = Ty::Map(Box::new(Ty::Str), Box::new(Ty::Str));
        let problems = Ty::List(Box::new(Ty::Class(BUILTIN_FILE, "Problem".into())));
        // Expected arguments; `None` is checked below (any storable value, or a callback).
        let (want, usage): (Vec<Option<Ty>>, &str) = match n {
            "save" => (vec![Some(Ty::Str), None], "save(key, value)"),
            "load" => (vec![Some(Ty::Str), want_back.cloned()], "load(key, fallback)"),
            "download" => (vec![Some(Ty::Str), Some(Ty::Str)], "download(name, text)"),
            "download_zip" => (vec![Some(Ty::Str), Some(files.clone())], "download_zip(name, files)"),
            "pick_files" => (vec![Some(Ty::Str), None], "pick_files(accept, done)"),
            "wisp_build" => (vec![Some(Ty::Str), Some(files.clone()), None], "wisp_build(entry, files, done)"),
            _ => (vec![Some(Ty::Str), None], "wisp_fmt(source, done)"),
        };
        if args.len() != want.len() {
            self.error(err(span, format!("`{n}` takes {} arguments: `{usage}`", want.len())));
            for a in args {
                self.expr(a, None);
            }
            return if n == "load" { Ty::Err } else { Ty::Void };
        }
        let mut last = Ty::Err;
        for (a, w) in args.iter().zip(&want) {
            last = self.expr(a, w.as_ref());
            if let Some(w) = w {
                self.expect_fits(&last, w, a.span);
            }
        }
        let callback = match n {
            "pick_files" => Some(vec![files]),
            "wisp_build" | "wisp_fmt" => Some(vec![Ty::Str, problems]),
            _ => None,
        };
        if let Some(ps) = callback {
            let ok = match &last {
                Ty::Fn(got, _, _) => got.len() == ps.len() && got.iter().zip(&ps).all(|(g, p)| self.fits(p, g)),
                Ty::Err => true,
                _ => false,
            };
            if !ok {
                let want = ps.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(", ");
                self.error(err(args[args.len() - 1].span, format!("expected a function `fn({want})`, found `{last}`")));
            }
            return Ty::Void;
        }
        if matches!(n, "save" | "load") && !storable(&last) {
            self.error(err(args[1].span, format!("`{n}` stores numbers, strings, bools, and lists and maps of them, not `{last}`")));
        }
        if n == "load" {
            last
        } else {
            Ty::Void
        }
    }

    /// `after(ms, f)` runs `f` once, `ms` milliseconds from now, and returns an id for `cancel`.
    fn after_call(&mut self, args: &[Expr], span: Span) -> Ty {
        if args.len() != 2 {
            self.error(err(span, "`after` takes 2 arguments: a delay in milliseconds and a function"));
            for a in args {
                self.expr(a, None);
            }
            return Ty::Int;
        }
        let ms = self.expr(&args[0], Some(&Ty::Int));
        self.expect_fits(&ms, &Ty::Int, args[0].span);
        let f = self.expr(&args[1], None);
        if !matches!(&f, Ty::Fn(_, _, 0) | Ty::Err) {
            self.error(err(args[1].span, format!("expected a function that takes no arguments, found `{f}`")).note("for example `after(300, () => save())`"));
        }
        Ty::Int
    }

    fn method_call(&mut self, ot: &Ty, m: &str, args: &[Expr], span: Span) -> Ty {
        let fnt = |ps: Vec<Ty>, r: Ty| {
            let n = ps.len();
            Ty::Fn(ps, Box::new(r), n)
        };
        let sig = match ot {
            Ty::Str => match m {
                "upper" | "lower" | "trim" => Some(fnt(vec![], Ty::Str)),
                "contains" => Some(fnt(vec![Ty::Str], Ty::Bool)),
                "replace" => Some(fnt(vec![Ty::Str, Ty::Str], Ty::Str)),
                _ => None,
            },
            Ty::List(t) => {
                let t = (**t).clone();
                match m {
                    "push" => Some(fnt(vec![t], Ty::Void)),
                    "pop" => Some(fnt(vec![], opt(t))),
                    "insert" => Some(fnt(vec![Ty::Int, t], Ty::Void)),
                    "remove_at" => Some(fnt(vec![Ty::Int], opt(t))),
                    "clear" => Some(fnt(vec![], Ty::Void)),
                    "contains" => Some(fnt(vec![t], Ty::Bool)),
                    "index_of" => Some(fnt(vec![t], Ty::Int)),
                    _ => None,
                }
            }
            Ty::Map(k, v) => {
                let (k, v) = ((**k).clone(), (**v).clone());
                match m {
                    "has" => Some(fnt(vec![k], Ty::Bool)),
                    "remove" => Some(fnt(vec![k], Ty::Void)),
                    "keys" => Some(fnt(vec![], Ty::List(Box::new(k)))),
                    "values" => Some(fnt(vec![], Ty::List(Box::new(v)))),
                    _ => None,
                }
            }
            Ty::Class(f, c) => self.class_member(*f, c, |i| i.methods.get(m).cloned()),
            Ty::ClassDef(f, c) => self.class_member(*f, c, |i| i.statics.get(m).cloned()),
            Ty::WidgetDef(k) => self.widgets[*k].as_ref().and_then(|w| w.statics.get(m).cloned()),
            Ty::Opt(_) => {
                self.error(err(span, format!("cannot call `{m}` on a value that may be null")).note("check it with `!= null` first"));
                return Ty::Err;
            }
            Ty::Err => Some(Ty::Err),
            _ => None,
        };
        match sig {
            Some(t) => self.call_fn(m, &t, args, span),
            None => {
                self.error(err(span, format!("`{ot}` has no method `{m}`")));
                for a in args {
                    self.expr(a, None);
                }
                Ty::Err
            }
        }
    }

    fn member(&mut self, ot: &Ty, name: &str, span: Span) -> Ty {
        let found = match ot {
            Ty::Err => return Ty::Err,
            Ty::Str | Ty::List(_) | Ty::Map(..) if name == "length" => Some(Ty::Int),
            Ty::Class(f, c) => self.class_member(*f, c, |i| i.fields.get(name).map(|x| x.0.clone()).or_else(|| i.getters.get(name).cloned())),
            Ty::Opt(_) => {
                self.error(err(span, format!("cannot read `{name}` from a value that may be null")).note("check it with `!= null` first"));
                return Ty::Err;
            }
            _ => None,
        };
        match found {
            Some(t) => t,
            None => {
                let is_method = match ot {
                    Ty::Class(f, c) => self.class_member(*f, c, |i| i.methods.get(name).cloned()).is_some(),
                    Ty::ClassDef(..) | Ty::WidgetDef(_) | Ty::Str | Ty::List(_) | Ty::Map(..) => true,
                    _ => false,
                };
                if is_method {
                    self.error(err(span, format!("`{name}` must be called: `{name}(...)`")));
                } else {
                    self.error(err(span, format!("`{ot}` has no member `{name}`")));
                }
                Ty::Err
            }
        }
    }
}

/// "an `int`", "a `string`"
fn a_ty(t: &Ty) -> String {
    let s = t.to_string();
    let article = if s.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" };
    format!("{article} `{s}`")
}

fn same(a: &Ty, b: &Ty) -> bool {
    a == b || *a == Ty::Err || *b == Ty::Err
}

fn literal_ty(e: &Expr) -> Option<Ty> {
    Some(match &e.kind {
        ExprKind::Int(_) => Ty::Int,
        ExprKind::Float(_) => Ty::Float,
        ExprKind::Str(_) => Ty::Str,
        ExprKind::Bool(_) => Ty::Bool,
        ExprKind::Color(_) => Ty::Color,
        _ => return None,
    })
}

/// Does a block return on every path?
fn returns(body: &[Stmt]) -> bool {
    match body.last().map(|s| &s.kind) {
        Some(StmtKind::Return(_)) => true,
        Some(StmtKind::If(_, a, b)) => returns(a) && returns(b),
        _ => false,
    }
}

/// Types that survive a JSON round trip, for `save` and `load`.
fn storable(t: &Ty) -> bool {
    match t {
        Ty::Int | Ty::Float | Ty::Str | Ty::Bool | Ty::Err => true,
        Ty::List(x) | Ty::Opt(x) => storable(x),
        Ty::Map(k, v) => **k == Ty::Str && storable(v),
        _ => false,
    }
}
