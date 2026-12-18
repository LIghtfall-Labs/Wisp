//! Theme lowering (spec 12.3): the global theme becomes custom properties on
//! `:root`, and a local theme becomes custom properties on the widget's wrapper.

use crate::ast::{Expr, ExprKind, Theme};
use crate::Checked;

/// Short stable hash of a file's path, used to make ids and theme classes unique.
pub fn file_hash(c: &Checked, file: usize) -> String {
    let mut h: u32 = 0x811c9dc5;
    for b in c.prog.src.files[file].0.bytes() {
        h = (h ^ b as u32).wrapping_mul(0x01000193);
    }
    format!("{:04x}", h & 0xffff)
}

/// Class that carries a widget's local theme, if its file declares one.
pub fn local_class(c: &Checked, file: usize) -> Option<String> {
    (file != c.prog.entry && !c.prog.files[file].themes.is_empty()).then(|| format!("t_{}", file_hash(c, file)))
}

fn value(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Color(h) => format!("#{h}"),
        ExprKind::Int(n) => n.to_string(),
        ExprKind::Float(f) => crate::reactive::js_num(*f),
        ExprKind::Name(n) => n.clone(),
        ExprKind::Unary(_, inner) => format!("-{}", value(inner)),
        _ => String::new(),
    }
}

fn vars(t: &Theme) -> String {
    t.tokens.iter().map(|p| format!("--{}:{}", p.name, value(&p.value))).collect::<Vec<_>>().join(";")
}

/// `:root` variables, named-theme overrides, and the dark-mode default.
pub fn global_css(c: &Checked) -> String {
    let mut out = String::new();
    let themes = &c.prog.files[c.prog.entry].themes;
    for t in themes {
        match &t.name {
            None => out += &format!(":root{{{}}}\n", vars(t)),
            Some(n) => {
                out += &format!(":root[data-theme={n}]{{{}}}\n", vars(t));
                if n == "dark" {
                    out += &format!("@media (prefers-color-scheme:dark){{:root:not([data-theme]){{{}}}}}\n", vars(t));
                }
            }
        }
    }
    out
}

/// The local theme of a widget file, scoped to its wrapper class.
pub fn local_css(c: &Checked, file: usize) -> String {
    let Some(cls) = local_class(c, file) else { return String::new() };
    let mut out = String::new();
    for t in &c.prog.files[file].themes {
        match &t.name {
            None => out += &format!(".{cls}{{{}}}\n", vars(t)),
            Some(n) => {
                out += &format!("[data-theme={n}] .{cls}{{{}}}\n", vars(t));
                if n == "dark" {
                    out += &format!("@media (prefers-color-scheme:dark){{:root:not([data-theme]) .{cls}{{{}}}}}\n", vars(t));
                }
            }
        }
    }
    out
}
