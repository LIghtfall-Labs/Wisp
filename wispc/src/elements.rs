//! The element table (spec section 4.7) and base property types (section 4.6).

/// Property value kinds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PT {
    Int,
    Float,
    Str,
    Bool,
    Color,
    /// `int` or `list<int>` (padding, margin)
    Size,
    Align,
    Main,
    Cross,
    /// `scroll`'s `direction`
    Dir,
    Id,
    Bind,
    /// x / y / right / bottom: only under a `stack`
    Pos,
}

pub struct Element {
    pub name: &'static str,
    pub tag: &'static str,
    pub positional: Option<(&'static str, PT)>,
    pub props: &'static [(&'static str, PT)],
    pub children: bool,
}

pub const BASE: &[(&str, PT)] = &[
    ("id", PT::Id),
    ("x", PT::Pos),
    ("y", PT::Pos),
    ("right", PT::Pos),
    ("bottom", PT::Pos),
    ("width", PT::Int),
    ("height", PT::Int),
    ("color", PT::Color),
    ("bg", PT::Color),
    ("padding", PT::Size),
    ("margin", PT::Size),
    ("alignment", PT::Align),
    ("flex", PT::Int),
    ("radius", PT::Int),
    ("opacity", PT::Float),
];

const FLEX: &[(&str, PT)] = &[("spacing", PT::Int), ("main_align", PT::Main), ("cross_align", PT::Cross)];

pub const ELEMENTS: &[Element] = &[
    Element { name: "text", tag: "span", positional: Some(("value", PT::Str)), props: &[("size", PT::Int), ("bold", PT::Bool)], children: false },
    Element { name: "button", tag: "button", positional: Some(("label", PT::Str)), props: &[], children: false },
    Element {
        name: "input",
        tag: "input",
        positional: None,
        props: &[("value", PT::Str), ("bind", PT::Bind), ("placeholder", PT::Str)],
        children: false,
    },
    Element {
        name: "textarea",
        tag: "textarea",
        positional: None,
        props: &[("value", PT::Str), ("bind", PT::Bind), ("placeholder", PT::Str), ("rows", PT::Int)],
        children: false,
    },
    Element {
        name: "frame",
        tag: "iframe",
        positional: None,
        props: &[("html", PT::Str), ("src", PT::Str), ("sandbox", PT::Bool)],
        children: false,
    },
    Element {
        name: "scroll",
        tag: "div",
        positional: None,
        props: &[("direction", PT::Dir), ("spacing", PT::Int), ("main_align", PT::Main), ("cross_align", PT::Cross)],
        children: true,
    },
    Element { name: "column", tag: "div", positional: None, props: FLEX, children: true },
    Element { name: "row", tag: "div", positional: None, props: FLEX, children: true },
    Element { name: "stack", tag: "div", positional: None, props: &[], children: true },
    Element { name: "image", tag: "img", positional: Some(("src", PT::Str)), props: &[("alt", PT::Str)], children: false },
    Element { name: "link", tag: "a", positional: Some(("label", PT::Str)), props: &[("href", PT::Str)], children: false },
];

pub fn element(name: &str) -> Option<&'static Element> {
    ELEMENTS.iter().find(|e| e.name == name)
}

/// Type of a named property on an element, or on a user widget when `el` is `None`.
pub fn prop_type(el: Option<&Element>, name: &str) -> Option<PT> {
    el.and_then(|e| e.props.iter().find(|p| p.0 == name))
        .or_else(|| BASE.iter().find(|p| p.0 == name))
        .map(|p| p.1)
}

pub const ALIGN: &[&str] = &["center", "top_left", "top", "top_right", "left", "right", "bottom_left", "bottom", "bottom_right"];
pub const MAIN: &[&str] = &["start", "center", "end", "space_between", "space_around", "space_evenly"];
pub const CROSS: &[&str] = &["start", "center", "end", "stretch"];
pub const DIRECTION: &[&str] = &["vertical", "horizontal", "both"];

pub fn enum_values(kind: &str) -> &'static [&'static str] {
    match kind {
        "alignment" => ALIGN,
        "main_align" => MAIN,
        "direction" => DIRECTION,
        _ => CROSS,
    }
}

pub const NAMED_COLORS: &[&str] = &[
    "black", "white", "red", "green", "blue", "yellow", "orange", "purple", "pink", "brown", "gray", "grey",
    "silver", "gold", "navy", "teal", "olive", "maroon", "lime", "aqua", "cyan", "magenta", "fuchsia", "indigo",
    "violet", "coral", "salmon", "crimson", "tomato", "khaki", "beige", "ivory", "lavender", "turquoise",
    "skyblue", "slategray", "darkgray", "lightgray", "whitesmoke", "transparent",
];

/// Normalises a `key` clause combination: `"Shift+Ctrl+S"` -> `"ctrl+shift+s"`.
/// Modifiers come first in the order ctrl, alt, shift, meta (spec 5.2).
pub fn key_combo(s: &str) -> Result<String, String> {
    let parts: Vec<String> = s.split('+').map(|p| p.trim().to_lowercase()).collect();
    let (key, mods) = parts.split_last().unwrap();
    let key = match key.as_str() {
        "" => return Err("a key combination needs a key, like \"ctrl+s\"".into()),
        "esc" => "escape",
        k if MODIFIERS.contains(&k) => return Err(format!("`{k}` is a modifier; add the key it goes with, like \"{k}+s\"")),
        k => k,
    };
    let mut out = String::new();
    for m in MODIFIERS {
        match mods.iter().filter(|x| *x == m).count() {
            0 => {}
            1 => out += &format!("{m}+"),
            _ => return Err(format!("`{m}` is given twice")),
        }
    }
    if let Some(bad) = mods.iter().find(|m| !MODIFIERS.contains(&m.as_str())) {
        return Err(format!("unknown modifier `{bad}`; use `ctrl`, `alt`, `shift` or `meta`"));
    }
    Ok(out + key)
}

const MODIFIERS: [&str; 4] = ["ctrl", "alt", "shift", "meta"];

#[cfg(test)]
mod tests {
    use super::key_combo;

    #[test]
    fn key_combos() {
        assert_eq!(key_combo("ctrl+s").unwrap(), "ctrl+s");
        assert_eq!(key_combo("Shift+Ctrl+S").unwrap(), "ctrl+shift+s");
        assert_eq!(key_combo("Enter").unwrap(), "enter");
        assert_eq!(key_combo("esc").unwrap(), "escape");
        assert_eq!(key_combo("alt+space").unwrap(), "alt+space");
        assert!(key_combo("ctrl+").is_err());
        assert!(key_combo("ctrl").is_err());
        assert!(key_combo("ctrl+ctrl+s").is_err());
        assert!(key_combo("cmd+s").is_err());
        assert_eq!(key_combo("meta+shift+z").unwrap(), "shift+meta+z");
    }
}
