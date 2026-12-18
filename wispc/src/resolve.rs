//! Module-level resolution: one widget per file, theme block names, the id table,
//! and the check that every `styles` rule matches an id.
//! Name scopes and types are resolved by `types.rs`.

use std::collections::HashMap;

use crate::ast::*;
use crate::diag::{err, Diag, Span};
use crate::module::Program;

pub struct IdInfo {
    /// The `@` target that carries the id (`text`, `Counter`, ...).
    pub target: String,
    pub under_stack: bool,
    pub span: Span,
}

#[derive(Default)]
pub struct FileIds {
    pub ids: HashMap<String, IdInfo>,
}

pub fn resolve(prog: &Program) -> (Vec<FileIds>, Vec<Diag>) {
    let mut diags = vec![];
    let mut out = vec![];
    for (fi, f) in prog.files.iter().enumerate() {
        let start = Span { file: fi as u32, line: 1, col: 1, offset: 0, len: 1 };
        match f.widgets.len() {
            0 => diags.push(err(start, "this file declares no widget").note("every .wsp file declares exactly one widget")),
            1 => {}
            _ => diags.push(
                err(f.widgets[1].span, "a file can declare only one widget")
                    .note(format!("move `{}` to its own file and import it", f.widgets[1].name)),
            ),
        }
        let mut seen: Vec<&Option<String>> = vec![];
        for t in &f.themes {
            if seen.contains(&&t.name) {
                let what = t.name.as_ref().map_or("the base theme".to_string(), |n| format!("theme `{n}`"));
                diags.push(err(t.span, format!("{what} is declared twice")));
            }
            seen.push(&t.name);
        }
        let mut ids = FileIds::default();
        for w in &f.widgets {
            collect_ids(&w.view, None, &mut ids, &mut diags);
        }
        if let Some(st) = &f.styles {
            let mut ruled: HashMap<&str, Span> = HashMap::new();
            for r in &st.rules {
                if !ids.ids.contains_key(&r.id) {
                    diags.push(err(r.span, format!("no element has the id `{}`", r.id)).note("give an element this id with `id: name`"));
                }
                if let Some(prev) = ruled.insert(&r.id, r.span) {
                    diags.push(err(r.span, format!("`{}` already has a rule at line {}", r.id, prev.line)));
                }
            }
        }
        out.push(ids);
    }
    (out, diags)
}

fn collect_ids(items: &[View], parent: Option<&str>, ids: &mut FileIds, diags: &mut Vec<Diag>) {
    for v in items {
        match v {
            View::Invoke(inv) => {
                let target = inv.target.as_deref().unwrap_or("children");
                for a in &inv.args {
                    let Some((name, _)) = &a.name else { continue };
                    if name != "id" {
                        continue;
                    }
                    let ExprKind::Name(id) = &a.value.kind else {
                        diags.push(err(a.value.span, "an id must be a bare name, like `id: title`"));
                        continue;
                    };
                    let info = IdInfo { target: target.to_string(), under_stack: parent == Some("stack"), span: a.value.span };
                    if let Some(prev) = ids.ids.get(id) {
                        diags.push(err(a.value.span, format!("duplicate id `{id}`")).note(format!("first used at line {}", prev.span.line)));
                    } else {
                        ids.ids.insert(id.clone(), info);
                    }
                }
                collect_ids(&inv.body, Some(target), ids, diags);
            }
            View::Show { then, els, .. } => {
                collect_ids(then, parent, ids, diags);
                collect_ids(els, parent, ids, diags);
            }
            View::For { body, .. } => collect_ids(body, parent, ids, diags),
            View::Handler { .. } => {}
        }
    }
}
