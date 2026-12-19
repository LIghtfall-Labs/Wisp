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
    /// A built-in property vocabulary such as `alignment`.
    Enum(&'static str),
    /// A user `enum` (file, name).
    UEnum(usize, String),
    /// An enum declaration used as a value: `Token` in `Token.Eof`.
    EnumDef(usize, String),
    Result(Box<Ty>, Box<Ty>),
    /// `ui` in `import "./ui" as ui`: (importing file, alias).
    Prefix(usize, String),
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
            Ty::UEnum(_, n) => write!(f, "{n}"),
            Ty::EnumDef(_, n) => write!(f, "enum {n}"),
            Ty::Result(a, b) => write!(f, "result<{a},{b}>"),
            Ty::Prefix(_, n) => write!(f, "import `{n}`"),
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

/// Where code is going: a web page, a command-line script, or a `wisp test` run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Web,
    Script,
    Test,
}

/// A `match` arm's pattern, a case construction or an `is` test on a user enum or `result`.
#[derive(Clone, Debug, PartialEq)]
pub struct CaseRef {
    /// `None` for `result`'s `ok` and `err`.
    pub owner: Option<(usize, String)>,
    pub case: String,
    /// Field names in declaration order.
    pub fields: Vec<String>,
}

#[derive(Default)]
pub struct Info {
    pub types: HashMap<Id, Ty>,
    pub res: HashMap<Id, Res>,
    /// Expressions that build an enum case (`Token.Eof`, `Token.Num(1)`, `Eof`), and `is` tests on a case.
    pub cases: HashMap<Id, CaseRef>,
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

#[derive(Clone, Default)]
struct EnumInfo {
    /// case name -> fields (name, type), in declaration order
    cases: Vec<(String, Vec<(String, Ty)>)>,
}

#[derive(Clone)]
struct WSig {
    name: String,
    hidden: bool,
    params: Vec<(String, Ty, bool)>,
    /// Functions reachable through the widget's name: its `static fn`s, or every `fn` of a hidden widget.
    statics: HashMap<String, Ty>,
    /// A hidden widget's `var`, `let` and `const` members: type if known before checking, declaration id, reassignable.
    fields: HashMap<String, (Option<Ty>, Id, bool)>,
    /// Classes and enums declared in the widget body.
    types: Vec<String>,
}

/// File index of built-in types such as `Problem`, which belong to no file.
pub const BUILTIN_FILE: usize = usize::MAX;

/// Built-in functions. `after` and `cancel` are timers; the rest are browser services.
const BUILTINS: &[&str] = &[
    "int", "float", "string", "ok", "err", "use_theme", "after", "cancel", "save", "load", "download", "download_zip",
    "pick_files", "wisp_build", "wisp_fmt",
];

/// Built-ins that only make sense in a page.
const WEB_ONLY: &[&str] = &["use_theme", "save", "load", "download", "download_zip", "pick_files", "wisp_build", "wisp_fmt"];

pub fn check(prog: &Program, ids: &[FileIds], target: Target) -> (Info, Vec<Diag>) {
    let mut ck = Ck {
        target,
        enums: HashMap::new(),
        loops: 0,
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
    ck.target_rules();
    // `Problem`: one compiler diagnostic, as `wisp_build` and `wisp_fmt` report it.
    let mut problem = ClassInfo::default();
    for (n, t) in [("file", Ty::Str), ("line", Ty::Int), ("col", Ty::Int), ("len", Ty::Int), ("msg", Ty::Str), ("note", Ty::Str)] {
        problem.fields.insert(n.to_string(), (t, false));
    }
    ck.classes.insert((BUILTIN_FILE, "Problem".into()), problem);
    for f in 0..prog.files.len() {
        ck.collect_names(f);
    }
    for f in 0..prog.files.len() {
        ck.collect_classes(f);
    }
    for f in 0..prog.files.len() {
        ck.file = f;
        let sig = prog.files[f].widgets.first().map(|w| {
            let mut fields = HashMap::new();
            if w.hidden {
                for v in &w.vars {
                    let t = match (&v.ty, &v.init) {
                        (Some(t), _) => Some(ck.ty_of(t)),
                        (None, Some(e)) => literal_ty(e),
                        _ => None,
                    };
                    fields.insert(v.name.clone(), (t, v.id, v.kind == VarKind::Var));
                }
            }
            WSig {
                name: w.name.clone(),
                hidden: w.hidden,
                params: w.params.iter().map(|p| (p.name.clone(), ck.ty_of(&p.ty), p.default.is_some())).collect(),
                statics: w.fns.iter().filter(|d| d.is_static || w.hidden).map(|d| (d.name.clone(), ck.fn_ty(d))).collect(),
                fields,
                types: w.classes.iter().map(|c| c.name.clone()).chain(w.enums.iter().map(|e| e.name.clone())).collect(),
            }
        });
        ck.widgets.push(sig);
    }
    for &f in &prog.order {
        ck.check_file(f);
    }
    (ck.info, ck.diags)
}

struct Ck<'a> {
    target: Target,
    enums: HashMap<(usize, String), EnumInfo>,
    /// Depth of `while` and `for` loops around the statement being checked.
    loops: u32,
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
                    n if n.contains('.') => {
                        arity(self, 0);
                        match self.dotted_type(n, *span) {
                            Some(t) => t,
                            None => return Ty::Err,
                        }
                    }
                    n if self.classes.contains_key(&(self.file, n.to_string())) => {
                        arity(self, 0);
                        Ty::Class(self.file, n.to_string())
                    }
                    n if self.enums.contains_key(&(self.file, n.to_string())) => {
                        arity(self, 0);
                        Ty::UEnum(self.file, n.to_string())
                    }
                    "result" => {
                        arity(self, 2);
                        if args.len() != 2 {
                            return Ty::Err;
                        }
                        let ok = self.ty_of(&args[0]);
                        Ty::Result(Box::new(ok), Box::new(self.ty_of(&args[1])))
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

    /// The widget file a name refers to in the current file: its own widget, or one it imports.
    fn widget_file(&self, name: &str) -> Option<usize> {
        if self.prog.files[self.file].widgets.first().is_some_and(|w| w.name == name) {
            return Some(self.file);
        }
        match self.prog.imports[self.file].get(name) {
            Some(crate::module::Bound::Widget(k)) => Some(*k),
            _ => None,
        }
    }

    /// `Ast.Expr` or `ui.Ast.Expr`: a class or enum declared in a widget body.
    fn dotted_type(&mut self, path: &str, span: Span) -> Option<Ty> {
        let parts: Vec<&str> = path.split('.').collect();
        let (k, rest) = match self.prog.imports[self.file].get(parts[0]) {
            Some(crate::module::Bound::Prefix(m)) if parts.len() == 3 => (m.get(parts[1]).copied(), &parts[2..]),
            _ if parts.len() == 2 => (self.widget_file(parts[0]), &parts[1..]),
            _ => (None, &parts[..0]),
        };
        let Some(k) = k else {
            self.error(err(span, format!("unknown type `{path}`")).note("a dotted type names a widget, then a class or enum declared in its body"));
            return None;
        };
        let name = rest[0].to_string();
        let declared = self.widgets.get(k).and_then(|w| w.as_ref()).is_some_and(|w| w.types.contains(&name));
        if !declared && k != self.file {
            self.error(err(span, format!("`{}` declares no class or enum `{name}`", self.prog.files[k].widgets[0].name)));
            return None;
        }
        if self.classes.contains_key(&(k, name.clone())) {
            Some(Ty::Class(k, name))
        } else if self.enums.contains_key(&(k, name.clone())) {
            Some(Ty::UEnum(k, name))
        } else {
            self.error(err(span, format!("unknown type `{path}`")));
            None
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
            (Ty::Result(a, e), Ty::Result(b, f)) => same(a, b) && same(e, f),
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

    /// Classes of file `f`: top-level ones and those declared in its widget's body.
    fn class_decls(&self, f: usize) -> Vec<&'a ClassDecl> {
        let file = &self.prog.files[f];
        let top = file.items.iter().filter_map(|i| if let Item::Class(c) = i { Some(c) } else { None });
        top.chain(file.widgets.iter().flat_map(|w| &w.classes)).collect()
    }

    fn enum_decls(&self, f: usize) -> Vec<&'a EnumDecl> {
        let file = &self.prog.files[f];
        let top = file.items.iter().filter_map(|i| if let Item::Enum(e) = i { Some(e) } else { None });
        top.chain(file.widgets.iter().flat_map(|w| &w.enums)).collect()
    }

    /// Registers every class and enum name first, so types can refer to each other in any order.
    fn collect_names(&mut self, f: usize) {
        self.file = f;
        for c in self.class_decls(f) {
            if self.classes.insert((f, c.name.clone()), ClassInfo::default()).is_some() {
                self.error(err(c.span, format!("class `{}` is declared twice", c.name)));
            }
        }
        for e in self.enum_decls(f) {
            if self.classes.contains_key(&(f, e.name.clone())) || self.enums.insert((f, e.name.clone()), EnumInfo::default()).is_some() {
                self.error(err(e.span, format!("`{}` is declared twice", e.name)));
            }
        }
    }

    fn collect_classes(&mut self, f: usize) {
        self.file = f;
        for e in self.enum_decls(f) {
            let mut info = EnumInfo::default();
            for c in &e.cases {
                if info.cases.iter().any(|x| x.0 == c.name) {
                    self.error(err(c.span, format!("case `{}` is declared twice", c.name)));
                    continue;
                }
                let fields = c.fields.iter().map(|p| (p.name.clone(), self.ty_of(&p.ty))).collect();
                info.cases.push((c.name.clone(), fields));
            }
            self.enums.insert((f, e.name.clone()), info);
        }
        let decls = self.class_decls(f);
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
        let mut imports: Vec<(&String, &crate::module::Bound)> = self.prog.imports[f].iter().collect();
        imports.sort_by(|a, b| a.0.cmp(b.0));
        let own = file.widgets.first().map(|w| w.name.clone());
        for (name, b) in imports {
            let span = file.imports.first().map_or_else(Span::default, |i| i.span);
            let sym = match b {
                crate::module::Bound::Widget(k) => {
                    let real = self.prog.files[*k].widgets.first().map_or(name.clone(), |w| w.name.clone());
                    Sym { ty: Ty::WidgetDef(*k), res: Res::Global(*k, real), mutable: false }
                }
                crate::module::Bound::Prefix(_) => Sym { ty: Ty::Prefix(f, name.clone()), res: Res::Local, mutable: false },
            };
            if own.as_ref() == Some(name) {
                if let crate::module::Bound::Widget(k) = b {
                    let other = &self.prog.src.files[*k].0;
                    let w = &file.widgets[0];
                    self.error(err(w.span, format!("`{name}` is also declared in `{other}`")).note("import that directory with `as` to tell them apart"));
                }
                continue;
            }
            self.declare(name, sym, span);
        }
        if let Some(w) = file.widgets.first() {
            self.declare(&w.name, Sym { ty: Ty::WidgetDef(f), res: Res::Global(f, w.name.clone()), mutable: false }, w.span);
        }
        for e in self.enum_decls(f) {
            self.declare(&e.name, Sym { ty: Ty::EnumDef(f, e.name.clone()), res: Res::Global(f, e.name.clone()), mutable: false }, e.span);
        }
        for c in file.widgets.iter().flat_map(|w| &w.classes) {
            let sym = Sym { ty: Ty::ClassDef(f, c.name.clone()), res: Res::Global(f, c.name.clone()), mutable: false };
            self.declare(&c.name, sym, c.span);
        }
        if let Some((name, span)) = &file.root {
            self.root_line(f, name, *span);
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
            for c in &w.classes {
                self.class(c);
            }
            self.widget(w);
        }
        for t in &file.tests {
            self.push();
            let saved = self.ret.replace(Ty::Void);
            let loops = std::mem::take(&mut self.loops);
            self.stmts(&t.body);
            self.loops = loops;
            self.ret = saved;
            self.pop();
        }
        if let Some(st) = &file.styles {
            self.styles(st);
        }
    }

    /// `@Home` in the entry file picks the root widget.
    fn root_line(&mut self, f: usize, name: &str, span: Span) {
        if f != self.prog.entry {
            self.error(err(span, "a root line belongs in the entry file"));
            return;
        }
        if self.target != Target::Web {
            self.error(err(span, "a script has no root widget").note("with `--target script` the program starts at `fn main`"));
            return;
        }
        match self.prog.imports[f].get(name) {
            Some(crate::module::Bound::Widget(k)) if self.prog.files[*k].widgets.first().is_some_and(|w| w.hidden) => {
                self.error(err(span, format!("`{name}` is a hidden widget and cannot be the root")))
            }
            Some(crate::module::Bound::Widget(_)) => {}
            _ => self.error(err(span, format!("unknown widget `{name}`")).note("the root line names a widget from this directory or an imported one")),
        }
    }

    /// What `--target script` and `wisp test` rule out.
    fn target_rules(&mut self) {
        if self.target == Target::Web {
            let root = self.prog.root();
            if let Some(w) = self.prog.files[self.prog.entry].widgets.first().filter(|w| w.hidden) {
                if root == self.prog.entry {
                    self.error(err(w.span, "the app's root widget cannot be a hidden widget").note("build a script with `--target script`"));
                }
            }
            return;
        }
        let script = self.target == Target::Script;
        for (fi, f) in self.prog.files.iter().enumerate() {
            if !script {
                break;
            }
            if let Some(w) = f.widgets.first().filter(|w| !w.hidden) {
                self.diags.push(err(w.span, "a script cannot have visible widgets").note("use `hidden widget` for logic, or build a page without `--target script`"));
            }
            if let Some(t) = f.themes.first() {
                self.diags.push(err(t.span, "a script cannot have themes"));
            }
            let _ = fi;
        }
        if !script {
            return;
        }
        let e = self.prog.entry;
        let Some(w) = self.prog.files[e].widgets.first() else { return };
        let main = w.fns.iter().find(|d| d.name == "main");
        let ok = main.is_some_and(|d| {
            d.params.len() == 1
                && matches!(&d.params[0].ty, TypeExpr::Named { name, args, nullable: false, .. } if name == "list" && matches!(args.as_slice(), [TypeExpr::Named { name: n, args: a, nullable: false, .. }] if n == "string" && a.is_empty()))
                && matches!(&d.ret, Some(TypeExpr::Named { name, args, nullable: false, .. }) if name == "int" && args.is_empty())
        });
        if w.hidden && !ok {
            let span = main.map_or(w.span, |d| d.span);
            self.diags.push(err(span, "a script starts at `fn main(args: list<string>) -> int` in the entry's hidden widget"));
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
        if v.kind == VarKind::Const {
            if let Some(e) = &v.init {
                if !self.is_const(e) {
                    self.error(err(e.span, "a `const` needs a value known at compile time").note("use `let` for a value computed when the program runs"));
                }
            }
        }
        self.info.types.insert(v.id, t.clone());
        let sym = Sym { ty: t.clone(), res, mutable: v.kind == VarKind::Var };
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
        let loops = std::mem::take(&mut self.loops);
        self.stmts(&d.body);
        self.loops = loops;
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
        if w.hidden {
            if let Some(p) = w.params.first() {
                self.error(err(p.span, "a hidden widget takes no parameters").note("it has a single instance, created the first time it is used"));
            }
            if let Some(v) = w.view.first() {
                self.error(err(view_span(v), "a hidden widget renders nothing, so it cannot contain view items").note("move the view into a visible widget"));
            }
            if let Some(t) = self.prog.files[f].themes.first() {
                self.error(err(t.span, "a hidden widget cannot declare a theme"));
            }
        }
        let is_static = |d: &FnDecl| d.is_static && !w.hidden;
        self.push();
        for d in w.fns.iter().filter(|d| is_static(d)) {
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
            } else if f == self.prog.root() && self.target == Target::Web {
                self.error(err(p.span, format!("parameter `{}` of the app's root widget needs a default value", p.name)));
            }
            self.declare(&p.name, Sym { ty: t, res: Res::Param, mutable: false }, p.span);
        }
        for d in w.fns.iter().filter(|d| !is_static(d)) {
            let t = self.fn_ty(d);
            self.declare(&d.name, Sym { ty: t, res: Res::Local, mutable: false }, d.span);
        }
        for v in &w.vars {
            let res = if v.kind == VarKind::Var { Res::Signal } else { Res::Local };
            let t = self.var_decl(v, res);
            if let Some(Some(sig)) = self.widgets.get_mut(f) {
                if let Some(field) = sig.fields.get_mut(&v.name) {
                    field.0.get_or_insert(t);
                }
            }
        }
        for d in &w.fns {
            if is_static(d) {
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
                View::For { var, iter, body, span } => {
                    let it = self.expr(iter, None);
                    let elem = self.elem_ty(&it, iter.span);
                    self.push();
                    self.declare(var, Sym { ty: elem, res: Res::LoopVar, mutable: false }, *span);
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
        let Some(sym) = self.target_sym(name, inv.target_span) else {
            return;
        };
        self.info.res.insert(inv.id, sym.res.clone());
        match sym.ty {
            Ty::WidgetDef(k) if self.prog.files[k].widgets[0].hidden => {
                self.error(err(inv.target_span, format!("`{name}` is a hidden widget and renders nothing")).note(format!("use its members instead, like `{name}.something()`")));
            }
            Ty::WidgetDef(k) => {
                if k == self.prog.root() && self.prog.files[self.prog.entry].root.is_some() {
                    self.error(err(inv.target_span, format!("`{name}` is the app's root widget and cannot also be shown inside the page")));
                }
                self.user_args(inv, k, parent)
            }
            Ty::ExternWidget(f, xi, wi) => {
                let w = &self.prog.files[f].externs[xi].widgets[wi];
                let sig = WSig {
                    name: w.name.clone(),
                    hidden: false,
                    params: w.params.iter().map(|p| (p.name.clone(), self.ty_of_in(f, &p.ty), false)).collect(),
                    statics: HashMap::new(),
                    fields: HashMap::new(),
                    types: vec![],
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

    /// The widget an `@` target names: `Counter`, or `ui.Counter` through an `as` import.
    fn target_sym(&mut self, name: &str, span: Span) -> Option<Sym> {
        let unknown = |ck: &mut Ck| {
            let mut d = err(span, format!("unknown widget `{name}`"));
            if name.starts_with(|c: char| c.is_ascii_uppercase()) {
                d = d.note("put its file in this directory, or import the directory that holds it, like `import \"./ui\"`");
            }
            ck.error(d);
            None
        };
        let Some((first, rest)) = name.split_once('.') else {
            return match self.lookup(name) {
                Some(s) => Some(s),
                None => unknown(self),
            };
        };
        match self.lookup(first).map(|s| s.ty) {
            Some(Ty::Prefix(f, alias)) => match self.prog.imports[f].get(&alias) {
                Some(crate::module::Bound::Prefix(m)) => match m.get(rest) {
                    Some(&k) => Some(Sym { ty: Ty::WidgetDef(k), res: Res::Global(k, rest.to_string()), mutable: false }),
                    None => {
                        self.error(err(span, format!("`{alias}` has no widget `{rest}`")));
                        None
                    }
                },
                _ => unknown(self),
            },
            _ => unknown(self),
        }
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
        if seen.contains(&"html") && seen.contains(&"src") {
            self.error(err(inv.span, "a `frame` shows either `html` or `src`, not both"));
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
            PT::Dir => Ty::Enum("direction"),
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
                "change" | "message" | "key" => Ty::Str,
                _ => {
                    self.error(err(*ps, format!("`{event}` has no parameter")));
                    Ty::Err
                }
            };
            self.declare(p, Sym { ty: t, res: Res::Local, mutable: false }, *ps);
        }
        let saved = self.ret.replace(Ty::Void);
        let loops = std::mem::take(&mut self.loops);
        self.stmts(body);
        self.loops = loops;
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
                self.loops += 1;
                self.block(body, vec![]);
                self.loops -= 1;
            }
            StmtKind::For(var, iter, body) => {
                let it = self.expr(iter, None);
                let elem = self.elem_ty(&it, iter.span);
                self.push();
                self.declare(var, Sym { ty: elem, res: Res::Local, mutable: false }, s.span);
                self.loops += 1;
                self.stmts(body);
                self.loops -= 1;
                self.pop();
            }
            StmtKind::Break | StmtKind::Continue => {
                if self.loops == 0 {
                    let k = if matches!(s.kind, StmtKind::Break) { "break" } else { "continue" };
                    self.error(err(s.span, format!("`{k}` is only allowed inside a `while` or `for` loop")));
                }
            }
            StmtKind::Assert(c, msg) => {
                let t = self.expr(c, Some(&Ty::Bool));
                self.expect_fits(&t, &Ty::Bool, c.span);
                if let Some(m) = msg {
                    let t = self.expr(m, Some(&Ty::Str));
                    self.expect_fits(&t, &Ty::Str, m.span);
                }
            }
            StmtKind::Match(subject, arms, els) => self.match_stmt(subject, arms, els.as_deref()),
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

    /// The cases a `match` subject of type `t` can take, or `None` for literal matching.
    fn cases_of(&self, t: &Ty) -> Option<(Option<(usize, String)>, Vec<(String, Vec<(String, Ty)>)>)> {
        match t {
            Ty::UEnum(f, n) => Some((Some((*f, n.clone())), self.enums.get(&(*f, n.clone()))?.cases.clone())),
            Ty::Result(a, b) => Some((None, vec![("ok".into(), vec![("value".into(), (**a).clone())]), ("err".into(), vec![("error".into(), (**b).clone())])])),
            _ => None,
        }
    }

    fn match_stmt(&mut self, subject: &Expr, arms: &[Arm], els: Option<&[Stmt]>) {
        let t = self.expr(subject, None);
        let literal = match &t {
            Ty::Int | Ty::Str => Some(t.clone()),
            Ty::Err => {
                return;
            }
            _ => None,
        };
        let cases = self.cases_of(&t);
        if literal.is_none() && cases.is_none() {
            self.error(err(subject.span, format!("cannot `match` on a `{t}`")).note("`match` works on enums, `result`, `int` and `string`"));
            return;
        }
        let mut covered: Vec<String> = vec![];
        for arm in arms {
            let mut binds: Vec<(String, Sym, Span)> = vec![];
            for pat in &arm.pats {
                match (pat, &literal, &cases) {
                    (Pattern::Int(..), Some(Ty::Int), _) | (Pattern::Str(..), Some(Ty::Str), _) => {}
                    (Pattern::Case { name, binds: bs, span }, None, Some((owner, cs))) => {
                        let Some((_, fields)) = cs.iter().find(|c| c.0 == *name) else {
                            let all: Vec<&str> = cs.iter().map(|c| c.0.as_str()).collect();
                            self.error(err(*span, format!("`{t}` has no case `{name}`")).note(format!("its cases are {}", all.join(", "))));
                            continue;
                        };
                        if covered.contains(name) {
                            self.error(err(*span, format!("case `{name}` is already matched above")));
                        }
                        covered.push(name.clone());
                        let _ = owner;
                        if let Some(bs) = bs {
                            if bs.len() != fields.len() {
                                self.error(err(*span, format!("`{name}` has {} field(s), but the pattern names {}", fields.len(), bs.len())).note("use `_` for a field you do not need"));
                            }
                            for (b, (_, ft)) in bs.iter().zip(fields) {
                                if let Some((bn, bspan)) = b {
                                    binds.push((bn.clone(), Sym { ty: ft.clone(), res: Res::Local, mutable: false }, *bspan));
                                }
                            }
                        }
                    }
                    (p, Some(lt), _) => self.error(err(p.span(), format!("this pattern does not match a `{lt}`")).note(format!("write a {} literal", if *lt == Ty::Int { "number" } else { "string" }))),
                    (p, None, _) => self.error(err(p.span(), format!("this pattern does not match a `{t}`")).note("write a case name")),
                }
            }
            if arm.pats.len() > 1 && !binds.is_empty() {
                self.error(err(arm.span, "patterns that share an arm cannot bind names").note("give each case with data its own arm"));
                // keep one of each name so the arm's body is still checked without follow-on errors
                let mut seen = std::collections::HashSet::new();
                binds.retain(|b| seen.insert(b.0.clone()));
            }
            self.push();
            for (n, sym, sp) in binds {
                self.declare(&n, sym, sp);
            }
            self.stmts(&arm.body);
            self.pop();
        }
        match els {
            Some(b) => self.block(b, vec![]),
            None => {
                if literal.is_some() {
                    self.error(err(subject.span, format!("a `match` on `{t}` values needs an `else` arm")));
                } else if let Some((_, cs)) = &cases {
                    let missing: Vec<&str> = cs.iter().map(|c| c.0.as_str()).filter(|c| !covered.iter().any(|x| x == c)).collect();
                    if !missing.is_empty() {
                        let list = missing.iter().map(|m| format!("`{m}`")).collect::<Vec<_>>().join(", ");
                        self.error(err(subject.span, format!("this `match` does not cover {list}")).note("add an arm for each, or an `else` arm"));
                    }
                }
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
                            _ => "`let` and `const` cannot be reassigned; declare it with `var` to change it",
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
                    Ty::WidgetDef(k) if self.widgets[*k].as_ref().is_some_and(|w| w.hidden) => {
                        let field = self.widgets[*k].as_ref().unwrap().fields.get(name).cloned();
                        match field {
                            Some((_, _, true)) => self.decl_member(e, &ot, name).unwrap_or(Ty::Err),
                            Some(_) => {
                                self.error(err(e.span, format!("cannot assign to `{name}`")).note("`let` and `const` cannot be reassigned; declare it with `var` to change it"));
                                Ty::Err
                            }
                            None => {
                                self.error(err(e.span, format!("`{}` has no `var` named `{name}`", self.prog.files[*k].widgets[0].name)));
                                Ty::Err
                            }
                        }
                    }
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
                if let Some(t) = self.decl_member(e, &ot, name) {
                    return t;
                }
                self.member(&ot, name, e.span)
            }
            ExprKind::Try(inner) => {
                let t = self.expr(inner, None);
                match (&t, self.ret.clone()) {
                    (Ty::Err, _) => Ty::Err,
                    (Ty::Result(ok, e1), Some(Ty::Result(_, e2))) => {
                        if !same(e1, &e2) {
                            self.error(err(e.span, format!("`try` passes up a `{e1}` error, but this function's errors are `{e2}`")));
                        }
                        (**ok).clone()
                    }
                    (Ty::Result(ok, _), _) => {
                        self.error(err(e.span, "`try` is only allowed in a function that returns a `result`").note("handle the error here with `match`, or make this function return a `result`"));
                        (**ok).clone()
                    }
                    _ => {
                        self.error(err(e.span, format!("`try` needs a `result`, found `{t}`")));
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
                    Ty::Str => {
                        let it = self.expr(idx, Some(&Ty::Int));
                        self.expect_fits(&it, &Ty::Int, idx.span);
                        Ty::Str
                    }
                    Ty::Map(k, v) => {
                        let it = self.expr(idx, Some(k));
                        self.expect_fits(&it, k, idx.span);
                        // a missing key reads as `null` (JS `undefined`, which `== null` matches)
                        opt((**v).clone())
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
            ExprKind::Map(entries) if matches!(want, Some(Ty::Class(..))) => {
                let Some(Ty::Class(f, c)) = want else { unreachable!() };
                let (f, c) = (*f, c.clone());
                if self.class_member(f, &c, |i| i.ctor.clone()).is_some_and(|t| matches!(t, Ty::Fn(_, _, req) if req > 0)) {
                    self.error(err(e.span, format!("`{c}` has a `construct` that takes arguments; call `{c}(...)` instead")));
                }
                for (k, x) in entries {
                    match self.class_member(f, &c, |i| i.fields.get(k).map(|x| x.0.clone())) {
                        Some(ft) => {
                            let got = self.expr(x, Some(&ft));
                            self.expect_fits(&got, &ft, x.span);
                        }
                        None => {
                            self.expr(x, None);
                            self.error(err(x.span, format!("`{c}` has no field `{k}`")));
                        }
                    }
                }
                Ty::Class(f, c)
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
        if let Some(Ty::UEnum(f, en)) = want {
            if let Some(fields) = self.case_fields(*f, en, n) {
                if !fields.is_empty() {
                    self.error(err(e.span, format!("case `{n}` carries data: write `{n}(...)`")));
                }
                self.info.cases.insert(e.id, CaseRef { owner: Some((*f, en.clone())), case: n.to_string(), fields: fields.into_iter().map(|x| x.0).collect() });
                return Ty::UEnum(*f, en.clone());
            }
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

    fn case_fields(&self, f: usize, en: &str, case: &str) -> Option<Vec<(String, Ty)>> {
        self.enums.get(&(f, en.to_string()))?.cases.iter().find(|c| c.0 == case).map(|c| c.1.clone())
    }

    /// Members of declarations rather than values: enum cases, a widget's members, and
    /// the widgets of an `as` import. `None` if `ot` is a plain value.
    fn decl_member(&mut self, e: &Expr, ot: &Ty, name: &str) -> Option<Ty> {
        Some(match ot {
            Ty::EnumDef(f, en) => match self.case_fields(*f, en, name) {
                Some(fields) => {
                    if !fields.is_empty() {
                        self.error(err(e.span, format!("case `{name}` carries data: write `{en}.{name}(...)`")));
                    }
                    self.info.cases.insert(e.id, CaseRef { owner: Some((*f, en.clone())), case: name.to_string(), fields: fields.into_iter().map(|x| x.0).collect() });
                    Ty::UEnum(*f, en.clone())
                }
                None => {
                    self.error(err(e.span, format!("`{en}` has no case `{name}`")));
                    Ty::Err
                }
            },
            Ty::Prefix(f, alias) => match self.prog.imports[*f].get(alias) {
                Some(crate::module::Bound::Prefix(m)) => match m.get(name) {
                    Some(&k) => {
                        self.info.res.insert(e.id, Res::Global(k, name.to_string()));
                        Ty::WidgetDef(k)
                    }
                    None => {
                        self.error(err(e.span, format!("`{alias}` has no widget `{name}`")));
                        Ty::Err
                    }
                },
                _ => Ty::Err,
            },
            Ty::WidgetDef(k) => {
                let k = *k;
                let sig = self.widgets[k].clone()?;
                if sig.types.iter().any(|t| t == name) || (k == self.file && (self.classes.contains_key(&(k, name.to_string())) || self.enums.contains_key(&(k, name.to_string())))) {
                    return Some(if self.classes.contains_key(&(k, name.to_string())) {
                        Ty::ClassDef(k, name.to_string())
                    } else {
                        Ty::EnumDef(k, name.to_string())
                    });
                }
                if let Some((t, id, _)) = sig.fields.get(name) {
                    return Some(match t.clone().or_else(|| self.info.types.get(id).cloned()) {
                        Some(t) => t,
                        None => {
                            self.error(err(e.span, format!("give `{}.{name}` a type, so other files can use it", sig.name)).note("for example `var items: list<string> = []`"));
                            Ty::Err
                        }
                    });
                }
                if let Some(t) = sig.statics.get(name) {
                    return Some(t.clone());
                }
                let what = if sig.hidden { "member" } else { "static member" };
                self.error(err(e.span, format!("`{}` has no {what} `{name}`", sig.name)));
                Ty::Err
            }
            _ => return None,
        })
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
            "&" | "|" | "^" | "<<" | ">>" => {
                if *lt == Ty::Int && *rt == Ty::Int {
                    Ty::Int
                } else {
                    self.error(err(span, format!("`{op}` works only on `int`s, not `{lt}` and `{rt}`")));
                    Ty::Err
                }
            }
            ".." => {
                if *lt == Ty::Int && *rt == Ty::Int {
                    Ty::List(Box::new(Ty::Int))
                } else {
                    self.error(err(span, format!("a range needs two `int`s, not `{lt}` and `{rt}`")));
                    Ty::Err
                }
            }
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
            let lt = self.expr(a, None);
            if let Ty::UEnum(f, en) = &lt {
                let case = match &b.kind {
                    ExprKind::Name(n) => Some(n.clone()),
                    ExprKind::Member(o, n) => {
                        let ot = self.expr(o, None);
                        (ot == Ty::EnumDef(*f, en.clone())).then(|| n.clone())
                    }
                    _ => None,
                };
                match case.as_ref().and_then(|c| self.case_fields(*f, en, c).map(|fs| (c.clone(), fs))) {
                    Some((c, fs)) => {
                        self.info.cases.insert(e.id, CaseRef { owner: Some((*f, en.clone())), case: c, fields: fs.into_iter().map(|x| x.0).collect() });
                    }
                    None => self.error(err(b.span, format!("`is` on a `{en}` needs one of its cases, like `{en}.{}`", self.enums[&(*f, en.clone())].cases.first().map_or("", |c| c.0.as_str())))),
                }
                return Ty::Bool;
            }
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
            // a bare case with data, where the enum is known: `let t: Token = Num(1)`
            if let Some(Ty::UEnum(f, en)) = want {
                if self.lookup(n).is_none() && self.this_member(n, false).is_none() {
                    if let Some(fields) = self.case_fields(*f, en, n) {
                        return self.case_call(e, *f, en, n, fields, args);
                    }
                }
            }
        }
        // `int.parse(s)`, `float.parse(s)`, `string.from_code(n)`
        if let ExprKind::Member(obj, m) = &callee.kind {
            if let ExprKind::Name(n) = &obj.kind {
                if matches!(n.as_str(), "int" | "float" | "string") && self.lookup(n).is_some_and(|s| s.res == Res::Builtin) {
                    self.info.res.insert(obj.id, Res::Builtin);
                    let (want_arg, ret) = match (n.as_str(), m.as_str()) {
                        ("int", "parse") => (Ty::Str, Ty::Result(Box::new(Ty::Int), Box::new(Ty::Str))),
                        ("float", "parse") => (Ty::Str, Ty::Result(Box::new(Ty::Float), Box::new(Ty::Str))),
                        ("string", "from_code") => (Ty::Int, Ty::Str),
                        _ => {
                            self.error(err(callee.span, format!("`{n}` has no function `{m}`")));
                            return Ty::Err;
                        }
                    };
                    self.args(&format!("{n}.{m}"), &[want_arg], 1, args, e.span);
                    return ret;
                }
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
            match &ot {
                Ty::EnumDef(f, en) => {
                    let (f, en) = (*f, en.clone());
                    return match self.case_fields(f, &en, m) {
                        Some(fields) => self.case_call(e, f, &en, m, fields, args),
                        None => {
                            self.error(err(callee.span, format!("`{en}` has no case `{m}`")));
                            Ty::Err
                        }
                    };
                }
                Ty::WidgetDef(k) if self.classes.contains_key(&(*k, m.clone())) => {
                    let k = *k;
                    self.decl_member(callee, &ot, m);
                    let ctor = self.class_member(k, m, |i| i.ctor.clone()).unwrap_or(Ty::Fn(vec![], Box::new(Ty::Void), 0));
                    self.call_fn(m, &ctor, args, e.span);
                    self.info.types.insert(callee.id, Ty::ClassDef(k, m.clone()));
                    return Ty::Class(k, m.clone());
                }
                Ty::Prefix(..) => {
                    let t = self.decl_member(callee, &ot, m).unwrap_or(Ty::Err);
                    if !matches!(t, Ty::Err) {
                        self.error(err(callee.span, "widgets are shown with `@`, not called"));
                    }
                    return Ty::Err;
                }
                _ => {}
            }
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

    /// Builds an enum case with data: `Token.Num(1)`.
    fn case_call(&mut self, e: &Expr, f: usize, en: &str, case: &str, fields: Vec<(String, Ty)>, args: &[Expr]) -> Ty {
        if fields.is_empty() {
            self.error(err(e.span, format!("case `{case}` carries no data: write `{case}` without parentheses")));
        }
        let ps: Vec<Ty> = fields.iter().map(|x| x.1.clone()).collect();
        self.args(case, &ps, ps.len(), args, e.span);
        self.info.cases.insert(e.id, CaseRef { owner: Some((f, en.to_string())), case: case.to_string(), fields: fields.into_iter().map(|x| x.0).collect() });
        Ty::UEnum(f, en.to_string())
    }

    fn builtin_call(&mut self, n: &str, args: &[Expr], span: Span, want: Option<&Ty>) -> Ty {
        if self.target == Target::Script && WEB_ONLY.contains(&n) {
            self.error(err(span, format!("`{n}` only works in a page, not with `--target script`")));
        }
        match n {
            "ok" | "err" => {
                let Some(Ty::Result(okt, errt)) = want else {
                    for a in args {
                        self.expr(a, None);
                    }
                    if !matches!(want, Some(Ty::Err)) {
                        self.error(err(span, format!("cannot tell which `result` type `{n}(...)` builds")).note("give it a type, like `let r: result<int, string> = ok(1)`"));
                    }
                    return Ty::Err;
                };
                let field = if n == "ok" { (**okt).clone() } else { (**errt).clone() };
                if field == Ty::Void && args.is_empty() {
                    return want.unwrap().clone();
                }
                self.args(n, &[field], 1, args, span);
                return want.unwrap().clone();
            }
            "string" => {
                self.error(err(span, "`string` is not a function").note("write `x.to_string()` or \"$x\""));
                for a in args {
                    self.expr(a, None);
                }
                return Ty::Err;
            }
            _ => {}
        }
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
                        if !name.is_empty() && name != "base" && !entry.themes.iter().any(|t| t.name.as_deref() == Some(name)) {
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
        let has_own = matches!(ot, Ty::Class(f, c) if self.class_member(*f, c, |i| i.methods.get(m).cloned()).is_some());
        if m == "to_string" && !has_own && !matches!(ot, Ty::Err | Ty::Void | Ty::ClassDef(..) | Ty::EnumDef(..) | Ty::WidgetDef(_) | Ty::Prefix(..)) {
            return self.call_fn(m, &fnt(vec![], Ty::Str), args, span);
        }
        let sig = match ot {
            Ty::Str => match m {
                "upper" | "lower" | "trim" => Some(fnt(vec![], Ty::Str)),
                "contains" | "starts_with" | "ends_with" => Some(fnt(vec![Ty::Str], Ty::Bool)),
                "replace" => Some(fnt(vec![Ty::Str, Ty::Str], Ty::Str)),
                "code" => Some(fnt(vec![Ty::Int], Ty::Int)),
                "slice" => Some(Ty::Fn(vec![Ty::Int, Ty::Int], Box::new(Ty::Str), 1)),
                "index_of" => Some(fnt(vec![Ty::Str], Ty::Int)),
                "split" => Some(fnt(vec![Ty::Str], Ty::List(Box::new(Ty::Str)))),
                _ => None,
            },
            Ty::Result(..) => match m {
                "is_ok" | "is_err" => Some(fnt(vec![], Ty::Bool)),
                _ => None,
            },
            Ty::List(t) => {
                let t = (**t).clone();
                if m == "join" && t != Ty::Str && t != Ty::Err {
                    self.error(err(span, format!("`join` works on a `list<string>`, not `list<{t}>`")));
                    return Ty::Err;
                }
                match m {
                    "slice" => Some(Ty::Fn(vec![Ty::Int, Ty::Int], Box::new(Ty::List(Box::new(t))), 1)),
                    "join" => Some(fnt(vec![Ty::Str], Ty::Str)),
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
            Ty::Result(..) => None,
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

fn view_span(v: &View) -> Span {
    match v {
        View::Invoke(i) => i.span,
        View::Show { span, .. } | View::For { span, .. } | View::Handler { span, .. } => *span,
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
        // a `match` without `else` that compiles covers every case
        Some(StmtKind::Match(_, arms, els)) => arms.iter().all(|a| returns(&a.body)) && els.as_ref().is_none_or(|b| returns(b)),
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
