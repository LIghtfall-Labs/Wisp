//! Static HTML for parts of the view known at compile time.

use std::rc::Rc;

use super::css;
use super::Gen;
use crate::ast::*;
use crate::elements::{element, prop_type, Element};
use crate::reactive::{eval, Env, Value};
use crate::theme;
use crate::types::Res;

/// Rendering context: which file's names are in scope, the known parameter values,
/// whether unknown parts may become holes (only for the root widget), and the
/// children passed to the widget being rendered.
#[derive(Clone)]
pub(super) struct Ctx<'v> {
    pub file: usize,
    pub env: Env,
    pub hydrate: bool,
    pub kids: Option<(&'v [View], Rc<Ctx<'v>>)>,
}

/// Static widgets nested deeper than this are built at runtime instead.
const MAX_STATIC_DEPTH: u32 = 32;

pub(super) fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn tag(name: &str, classes: &[String], attrs: &[(&str, String)], inner: &str) -> String {
    let mut out = format!("<{name}");
    if !classes.is_empty() {
        out += &format!(" class=\"{}\"", classes.join(" "));
    }
    for (k, v) in attrs {
        out += &format!(" {k}=\"{}\"", esc(v));
    }
    out += ">";
    if !matches!(name, "input" | "img") {
        out += &format!("{inner}</{name}>");
    }
    out
}

impl<'a> Gen<'a> {
    /// HTML for `items`, or `None` if something is only known at runtime and this
    /// context cannot leave a hole for it.
    pub(super) fn html_view(&mut self, items: &'a [View], ctx: &Ctx<'a>) -> Option<String> {
        let mut out = String::new();
        for item in items {
            let piece = match item {
                View::Handler { .. } => continue,
                View::Invoke(inv) => self.invoke_html(inv, ctx),
                View::Show { negate, cond, then, els, .. } => match eval(self.c, &ctx.env, cond) {
                    Some(Value::Bool(b)) => self.html_view(if b != *negate { then } else { els }, ctx),
                    _ => None,
                },
                View::For { .. } => None,
            };
            match piece {
                Some(h) => out += &h,
                None if ctx.hydrate => out += &self.hole(item, ctx),
                None => return None,
            }
        }
        Some(out)
    }

    /// A placeholder that the root widget's script replaces with `item`.
    fn hole(&mut self, item: &View, ctx: &Ctx<'a>) -> String {
        let n = self.holes.len() + 1;
        let saved = self.file;
        self.file = ctx.file;
        let js = self.view_js(std::slice::from_ref(item), "$f", 2);
        self.file = saved;
        self.holes.push(format!("  $R.at({n}, ($f) => {{\n{js}  }});\n"));
        format!("<template data-w=\"{n}\"></template>")
    }

    fn invoke_html(&mut self, inv: &'a Invoke, ctx: &Ctx<'a>) -> Option<String> {
        if inv.body.iter().any(|v| matches!(v, View::Handler { .. })) {
            return None;
        }
        let Some(name) = &inv.target else {
            return match &ctx.kids {
                Some((items, kctx)) => self.html_view(items, kctx),
                None => Some(String::new()),
            };
        };
        if let Some(el) = element(name) {
            return self.element_html(inv, el, ctx);
        }
        match self.c.info.res.get(&inv.id) {
            Some(Res::Global(k, real)) if self.c.prog.files[*k].widgets.first().is_some_and(|w| w.name == *real) => {
                self.user_html(inv, *k, ctx)
            }
            _ => None,
        }
    }

    /// Classes for style properties with known values.
    fn static_style(&mut self, el: Option<&Element>, args: &[(&str, Value)], classes: &mut Vec<String>) {
        let mut decls = vec![];
        let mut abs = false;
        for (name, v) in args {
            abs |= matches!(*name, "x" | "y" | "right" | "bottom");
            decls.extend(css::decls(el.map(|e| e.name), name, v));
        }
        if abs {
            self.css.base.insert("w-abs");
            classes.push("w-abs".into());
        }
        if let Some(c) = self.css.class_for(&decls) {
            classes.push(c);
        }
    }

    fn id_of(&mut self, a: &Arg, file: usize, classes: &mut Vec<String>) -> bool {
        if let ExprKind::Name(id) = &a.value.kind {
            classes.push(self.id_class(file, id));
            let saved = self.file;
            self.file = file;
            let props = self.rule_props(id);
            self.file = saved;
            if props.iter().any(|p| matches!(*p, "x" | "y" | "right" | "bottom")) && !classes.iter().any(|c| c == "w-abs") {
                self.css.base.insert("w-abs");
                classes.push("w-abs".into());
            }
            return props.iter().all(|p| css::inheritable(p));
        }
        true
    }

    fn element_html(&mut self, inv: &'a Invoke, el: &Element, ctx: &Ctx<'a>) -> Option<String> {
        let mut classes = vec![];
        let mut attrs: Vec<(&str, String)> = vec![];
        let mut content = String::new();
        let mut style: Vec<(&str, Value)> = vec![];
        for a in &inv.args {
            let name = match &a.name {
                Some((n, _)) => n.as_str(),
                None => el.positional.map_or("", |x| x.0),
            };
            if name == "bind" {
                return None;
            }
            if name == "id" {
                self.id_of(a, ctx.file, &mut classes);
                continue;
            }
            if name == "sandbox" {
                continue;
            }
            let v = eval(self.c, &ctx.env, &a.value)?;
            match (el.name, name, &v) {
                ("text" | "textarea", "value", _) | ("button" | "link", "label", _) => content = esc(&v.display()),
                ("frame", "html", _) => attrs.push(("srcdoc", v.display())),
                (_, "value" | "placeholder" | "href" | "alt" | "src" | "rows", _) => attrs.push((name, v.display())),
                ("image", "width" | "height", Value::Int(_)) => attrs.push((name, v.display())),
                _ => style.push((name, v)),
            }
        }
        if el.name == "frame" && super::js::frame_sandboxed(inv) {
            attrs.insert(0, ("sandbox", "allow-scripts".into()));
        }
        if let Some(b) = css::base_class(el.name) {
            self.css.base.insert(b);
            classes.insert(0, b.to_string());
        }
        self.static_style(Some(el), &style, &mut classes);
        let inner = self.html_view(&inv.body, ctx)?;
        Some(tag(el.tag, &classes, &attrs, if content.is_empty() { &inner } else { &content }))
    }

    fn user_html(&mut self, inv: &'a Invoke, k: usize, ctx: &Ctx<'a>) -> Option<String> {
        if self.static_depth >= MAX_STATIC_DEPTH {
            return None;
        }
        let w = &self.c.prog.files[k].widgets[0];
        if super::js::has_effects(w) {
            return None;
        }
        let mut env = Env::new();
        let mut base: Vec<&Arg> = vec![];
        let mut positional = 0;
        for a in &inv.args {
            let pname = match &a.name {
                Some((n, _)) => n.clone(),
                None => {
                    positional += 1;
                    w.params.get(positional - 1)?.name.clone()
                }
            };
            if w.params.iter().any(|p| p.name == pname) {
                env.insert(pname, eval(self.c, &ctx.env, &a.value)?);
            } else if prop_type(None, &pname).is_some() {
                base.push(a);
            }
        }
        for p in &w.params {
            if !env.contains_key(&p.name) {
                let v = eval(self.c, &env, p.default.as_ref()?)?;
                env.insert(p.name.clone(), v);
            }
        }
        let wctx = Ctx { file: k, env, hydrate: false, kids: Some((&inv.body[..], Rc::new(ctx.clone()))) };
        self.static_depth += 1;
        let inner = self.html_view(&w.view, &wctx);
        self.static_depth -= 1;
        let mut inner = inner?;
        self.used_files.insert(k);
        if let Some(cls) = theme::local_class(self.c, k) {
            self.css.base.insert("w-c");
            inner = format!("<div class=\"w-c {cls}\">{inner}</div>");
        }
        if base.is_empty() {
            return Some(inner);
        }
        let mut classes = vec![];
        let mut contents = true;
        let mut style: Vec<(&str, Value)> = vec![];
        for a in base {
            let name = a.name.as_ref().map_or("", |n| n.0.as_str());
            if name == "id" {
                contents &= self.id_of(a, ctx.file, &mut classes);
                continue;
            }
            contents &= css::inheritable(name);
            style.push((name, eval(self.c, &ctx.env, &a.value)?));
        }
        if contents {
            self.css.base.insert("w-c");
            classes.insert(0, "w-c".into());
        }
        self.static_style(None, &style, &mut classes);
        Some(tag("div", &classes, &[], &inner))
    }
}
