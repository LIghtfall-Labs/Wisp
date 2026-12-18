//! The V1 element table (spec section 10) and property types (section 7.4).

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

pub const ALIGN: &[&str] = &[
    "top_left", "top_center", "top_right", "center_left", "center", "center_right", "bottom_left", "bottom_center",
    "bottom_right",
];
pub const MAIN: &[&str] = &["start", "center", "end", "space_between", "space_around", "space_evenly"];
pub const CROSS: &[&str] = &["start", "center", "end", "stretch"];

pub fn enum_values(kind: &str) -> &'static [&'static str] {
    match kind {
        "alignment" => ALIGN,
        "main_align" => MAIN,
        _ => CROSS,
    }
}

pub const NAMED_COLORS: &[&str] = &[
    "black", "white", "red", "green", "blue", "yellow", "orange", "purple", "pink", "brown", "gray", "grey",
    "silver", "gold", "navy", "teal", "olive", "maroon", "lime", "aqua", "cyan", "magenta", "fuchsia", "indigo",
    "violet", "coral", "salmon", "crimson", "tomato", "khaki", "beige", "ivory", "lavender", "turquoise",
    "skyblue", "slategray", "darkgray", "lightgray", "whitesmoke", "transparent",
];
