//! Style lowering (spec 7.6): property values become CSS declarations, collected
//! into deduplicated classes.

use std::collections::BTreeSet;

use crate::reactive::{js_num, Value};

#[derive(Default)]
pub struct Css {
    /// Element base classes in use (`w-col`, ...).
    pub base: BTreeSet<&'static str>,
    /// Rules from `styles` blocks and local themes.
    pub rules: String,
    /// Generated classes: (declarations, class name).
    classes: Vec<(String, String)>,
}

pub type Decls = Vec<(&'static str, String)>;

impl Css {
    pub fn class_for(&mut self, decls: &Decls) -> Option<String> {
        if decls.is_empty() {
            return None;
        }
        let body = decls_text(decls);
        if let Some((_, name)) = self.classes.iter().find(|(b, _)| *b == body) {
            return Some(name.clone());
        }
        let name = format!("c{}", self.classes.len());
        self.classes.push((body, name.clone()));
        Some(name)
    }

    pub fn render(&self, theme: &str) -> String {
        let mut out = String::from("body{font-family:system-ui,sans-serif;margin:0}body>:first-child{min-height:100vh;box-sizing:border-box}\n");
        out += theme;
        for b in &self.base {
            out += match *b {
                "w-c" => ".w-c{display:contents}\n",
                "w-col" => ".w-col{display:flex;flex-direction:column}\n",
                "w-row" => ".w-row{display:flex;flex-direction:row}\n",
                "w-stack" => ".w-stack{display:grid;grid-template:1fr/1fr;position:relative}.w-stack>:not(.w-abs){grid-area:1/1}\n",
                "w-abs" => ".w-abs{position:absolute}\n",
                "w-scroll" => ".w-scroll{display:flex;flex-direction:column;overflow:auto;min-height:0}\n",
                "w-frame" => ".w-frame{border:0}\n",
                _ => "",
            };
        }
        out += &self.rules;
        for (body, name) in &self.classes {
            out += &format!(".{name}{{{body}}}\n");
        }
        out
    }
}

pub fn decls_text(decls: &Decls) -> String {
    decls.iter().map(|(k, v)| format!("{k}:{v}")).collect::<Vec<_>>().join(";")
}

/// The base class of an element kind.
pub fn base_class(el: &str) -> Option<&'static str> {
    match el {
        "column" => Some("w-col"),
        "row" => Some("w-row"),
        "stack" => Some("w-stack"),
        "scroll" => Some("w-scroll"),
        "frame" => Some("w-frame"),
        _ => None,
    }
}

fn px(v: &Value) -> String {
    match v {
        Value::Int(n) => format!("{n}px"),
        Value::Float(f) => format!("{}px", js_num(*f)),
        Value::Theme(t) => format!("calc(var(--{t}) * 1px)"),
        Value::List(xs) => xs.iter().map(px).collect::<Vec<_>>().join(" "),
        _ => String::new(),
    }
}

fn raw(v: &Value) -> String {
    match v {
        Value::Theme(t) => format!("var(--{t})"),
        other => other.display(),
    }
}

fn flex_pos(v: &str) -> &'static str {
    match v {
        "start" => "flex-start",
        "end" => "flex-end",
        "center" => "center",
        "stretch" => "stretch",
        "space_between" => "space-between",
        "space_around" => "space-around",
        _ => "space-evenly",
    }
}

/// `top_left` -> ("start", "start"): vertical, horizontal.
fn split_align(a: &str) -> (&'static str, &'static str) {
    let v = if a.starts_with("top") {
        "start"
    } else if a.starts_with("bottom") {
        "end"
    } else {
        "center"
    };
    let h = if a.ends_with("left") {
        "start"
    } else if a.ends_with("right") {
        "end"
    } else {
        "center"
    };
    (v, h)
}

/// CSS declarations for a property with a known value. `el` is the element kind,
/// or `None` for the wrapper of a user widget.
pub fn decls(el: Option<&str>, name: &str, v: &Value) -> Decls {
    let one = |k: &'static str, val: String| vec![(k, val)];
    match name {
        "width" | "height" if el == Some("image") && !matches!(v, Value::Theme(_)) => vec![],
        "width" => one("width", px(v)),
        "height" => one("height", px(v)),
        "color" => one("color", raw(v)),
        "bg" => one("background", raw(v)),
        "padding" => one("padding", px(v)),
        "margin" => one("margin", px(v)),
        "flex" => one("flex", raw(v)),
        "radius" => one("border-radius", px(v)),
        "opacity" => one("opacity", raw(v)),
        "x" => one("left", px(v)),
        "y" => one("top", px(v)),
        "right" => one("right", px(v)),
        "bottom" => one("bottom", px(v)),
        "size" => one("font-size", px(v)),
        "bold" => one("font-weight", if *v == Value::Bool(true) { "bold".into() } else { "normal".into() }),
        "spacing" => one("gap", px(v)),
        "main_align" => one("justify-content", flex_pos(&v.display()).into()),
        "cross_align" => one("align-items", flex_pos(&v.display()).into()),
        "direction" => match v.display().as_str() {
            "horizontal" => vec![("flex-direction", "row".into()), ("overflow-x", "auto".into()), ("overflow-y", "hidden".into())],
            "both" => one("overflow", "auto".into()),
            _ => vec![("overflow-x", "hidden".into()), ("overflow-y", "auto".into())],
        },
        "alignment" => {
            let (vert, hor) = split_align(&v.display());
            match el {
                Some("stack") => one("place-items", format!("{vert} {hor}")),
                Some("column") => vec![("justify-content", flex_pos(vert).into()), ("align-items", flex_pos(hor).into())],
                Some("row") => vec![("justify-content", flex_pos(hor).into()), ("align-items", flex_pos(vert).into())],
                _ => vec![("display", "flex".into()), ("justify-content", flex_pos(hor).into()), ("align-items", flex_pos(vert).into())],
            }
        }
        _ => vec![],
    }
}

/// For a property whose value changes at runtime: the CSS property and a JS
/// expression that converts the value. `None` if it is not a style property.
pub fn dynamic(name: &str, js: &str) -> Option<(&'static str, String)> {
    let px = |p: &'static str| Some((p, format!("$R.px({js})")));
    match name {
        "width" => px("width"),
        "height" => px("height"),
        "x" => px("left"),
        "y" => px("top"),
        "right" => px("right"),
        "bottom" => px("bottom"),
        "radius" => px("border-radius"),
        "size" => px("font-size"),
        "spacing" => px("gap"),
        "color" => Some(("color", js.into())),
        "bg" => Some(("background", js.into())),
        "opacity" => Some(("opacity", js.into())),
        "flex" => Some(("flex", js.into())),
        "padding" => Some(("padding", format!("$R.box({js})"))),
        "margin" => Some(("margin", format!("$R.box({js})"))),
        "bold" => Some(("font-weight", format!("({js} ? \"bold\" : \"normal\")"))),
        _ => None,
    }
}

/// Properties that a `display: contents` wrapper can still apply.
pub fn inheritable(name: &str) -> bool {
    matches!(name, "color" | "id")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lowering() {
        assert_eq!(decls(Some("column"), "spacing", &Value::Int(8)), vec![("gap", "8px".to_string())]);
        assert_eq!(decls(None, "padding", &Value::List(vec![Value::Int(8), Value::Int(16)])), vec![("padding", "8px 16px".to_string())]);
        assert_eq!(decls(None, "radius", &Value::Theme("gap".into())), vec![("border-radius", "calc(var(--gap) * 1px)".to_string())]);
        assert_eq!(decls(Some("stack"), "alignment", &Value::Enum("bottom_right".into())), vec![("place-items", "end end".to_string())]);
        assert_eq!(decls(Some("image"), "width", &Value::Int(4)), vec![]);
        let mut css = Css::default();
        let a = css.class_for(&vec![("color", "red".into())]);
        let b = css.class_for(&vec![("color", "red".into())]);
        assert_eq!(a, b);
    }
}
