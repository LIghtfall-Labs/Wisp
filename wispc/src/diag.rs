//! Diagnostics: every error carries a span and renders with the source line and a caret.

/// A source location. `line` and `col` count from 1, in characters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub file: u32,
    pub line: u32,
    pub col: u32,
    pub offset: u32,
    pub len: u32,
}

/// File index used for errors that have no source location (bad CLI path, ...).
pub const NO_FILE: u32 = u32::MAX;

impl Span {
    /// The span from the start of `self` to the end of `end`.
    pub fn to(self, end: Span) -> Span {
        let stop = end.offset + end.len;
        Span { len: stop.saturating_sub(self.offset).max(1), ..self }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Diag {
    pub span: Span,
    pub msg: String,
    pub note: Option<String>,
}

pub fn err(span: Span, msg: impl Into<String>) -> Diag {
    Diag { span, msg: msg.into(), note: None }
}

impl Diag {
    pub fn note(mut self, note: impl Into<String>) -> Diag {
        self.note = Some(note.into());
        self
    }
}

/// Display paths and sources of every loaded file, indexed by `Span::file`.
#[derive(Default, Debug)]
pub struct SourceMap {
    pub files: Vec<(String, String)>,
}

impl SourceMap {
    pub fn add(&mut self, path: String, src: String) -> u32 {
        self.files.push((path, src));
        (self.files.len() - 1) as u32
    }

    /// Renders like:
    /// ```text
    /// error: unknown property `colr` on `text`
    ///  --> app.wsp:3:16
    ///   |
    /// 3 |   @text "hi", colr: red
    ///   |               ^^^^
    /// ```
    pub fn render(&self, d: &Diag) -> String {
        let mut out = format!("error: {}\n", d.msg);
        if let Some((path, src)) = self.files.get(d.span.file as usize) {
            let line_no = d.span.line.max(1);
            let text = src.lines().nth(line_no as usize - 1).unwrap_or("");
            let text = text.trim_end_matches('\r');
            let width = line_no.to_string().len();
            let pad = " ".repeat(width);
            let col = d.span.col.max(1) as usize;
            let line_chars = text.chars().count();
            let len = (d.span.len.max(1) as usize).min(line_chars.saturating_sub(col - 1).max(1));
            out += &format!("{pad}--> {path}:{line_no}:{col}\n");
            out += &format!("{pad} |\n");
            out += &format!("{line_no} | {text}\n");
            out += &format!("{pad} | {}{}\n", " ".repeat(col - 1), "^".repeat(len));
        }
        if let Some(n) = &d.note {
            out += &format!("note: {n}\n");
        }
        out
    }

    pub fn render_all(&self, ds: &[Diag]) -> String {
        ds.iter().map(|d| self.render(d)).collect::<Vec<_>>().join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_excerpt_and_caret() {
        let mut sm = SourceMap::default();
        sm.add("app.wsp".into(), "widget A\n  @text \"hi\", colr: red\n".into());
        let d = err(Span { file: 0, line: 2, col: 15, offset: 0, len: 4 }, "unknown property `colr`");
        assert_eq!(
            sm.render(&d),
            "error: unknown property `colr`\n --> app.wsp:2:15\n  |\n2 |   @text \"hi\", colr: red\n  |               ^^^^\n"
        );
    }

    #[test]
    fn caret_is_clamped_to_line() {
        let mut sm = SourceMap::default();
        sm.add("a.wsp".into(), "ab\n".into());
        let d = err(Span { file: 0, line: 1, col: 2, offset: 1, len: 50 }, "x");
        assert!(sm.render(&d).ends_with("  |  ^\n"));
    }
}
