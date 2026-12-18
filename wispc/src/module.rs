//! Module loader: parses the entry file and everything it imports, rejects cycles,
//! and orders files so that imports come before importers.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::ast::{File, Id};
use crate::diag::{err, Diag, SourceMap, Span, NO_FILE};
use crate::{lexer, parser};

pub struct Program {
    /// Indexed like `SourceMap::files` and `Span::file`.
    pub files: Vec<File>,
    pub src: SourceMap,
    /// Load order: every file after the files it imports. The entry is last.
    pub order: Vec<usize>,
    pub entry: usize,
    /// Per file: name bound by each import -> imported file.
    pub imports: Vec<HashMap<String, usize>>,
}

pub fn load(entry: &Path) -> Result<Program, (SourceMap, Vec<Diag>)> {
    load_with(entry, None)
}

/// Like `load`, but files come from `read` (path -> text) instead of the disk.
/// Paths are `/`-separated and normalised, e.g. `lib/card.wsp`. Used by the browser build.
pub fn load_vfs(entry: &str, read: &dyn Fn(&str) -> Option<String>) -> Result<Program, (SourceMap, Vec<Diag>)> {
    load_with(Path::new(entry), Some(read))
}

fn load_with(entry: &Path, vfs: Option<&dyn Fn(&str) -> Option<String>>) -> Result<Program, (SourceMap, Vec<Diag>)> {
    let mut l = Loader {
        vfs,
        files: vec![],
        src: SourceMap::default(),
        order: vec![],
        imports: vec![],
        keys: HashMap::new(),
        stack: vec![],
        ids: 0,
        diags: vec![],
    };
    let display = entry.to_string_lossy().replace('\\', "/");
    let e = l.visit(entry, display, None);
    if !l.diags.is_empty() || e.is_none() {
        return Err((l.src, l.diags));
    }
    Ok(Program { files: l.files, src: l.src, order: l.order, entry: e.unwrap(), imports: l.imports })
}

/// Parses a single source string as a one-file program (used by tests).
pub fn from_source(path: &str, text: &str) -> Result<Program, (SourceMap, Vec<Diag>)> {
    let mut src = SourceMap::default();
    src.add(path.into(), text.into());
    let mut ids = 0;
    match lexer::lex(text, 0).and_then(|t| parser::parse(t, &mut ids)) {
        Ok(f) => {
            if !f.imports.is_empty() {
                let d = err(f.imports[0].span, "imports need a real file; use `wisp build`");
                return Err((src, vec![d]));
            }
            Ok(Program { files: vec![f], src, order: vec![0], entry: 0, imports: vec![HashMap::new()] })
        }
        Err(d) => Err((src, vec![d])),
    }
}

struct Loader<'a> {
    vfs: Option<&'a dyn Fn(&str) -> Option<String>>,
    files: Vec<File>,
    src: SourceMap,
    order: Vec<usize>,
    imports: Vec<HashMap<String, usize>>,
    keys: HashMap<PathBuf, usize>,
    stack: Vec<(PathBuf, String)>,
    ids: Id,
    diags: Vec<Diag>,
}

impl Loader<'_> {
    fn fail(&mut self, from: Option<Span>, msg: String) -> Option<usize> {
        let span = from.unwrap_or(Span { file: NO_FILE, ..Span::default() });
        self.diags.push(err(span, msg));
        None
    }

    fn visit(&mut self, path: &Path, display: String, from: Option<Span>) -> Option<usize> {
        let key = match self.vfs {
            Some(_) => PathBuf::from(&display),
            None => match fs::canonicalize(path) {
                Ok(k) => k,
                Err(_) => return self.fail(from, format!("cannot find `{display}`")),
            },
        };
        if let Some(pos) = self.stack.iter().position(|(k, _)| *k == key) {
            let mut chain: Vec<&str> = self.stack[pos..].iter().map(|(_, d)| d.as_str()).collect();
            chain.push(&display);
            let msg = format!("circular import: {}", chain.join(" -> "));
            return self.fail(from, msg);
        }
        if let Some(&i) = self.keys.get(&key) {
            return Some(i);
        }
        let text = match self.vfs {
            Some(read) => read(&display),
            None => fs::read_to_string(path).ok(),
        };
        let Some(text) = text else {
            return self.fail(from, format!("cannot read `{display}`"));
        };
        let fi = self.src.add(display.clone(), text.clone()) as usize;
        self.keys.insert(key.clone(), fi);
        let file = match lexer::lex(&text, fi as u32).and_then(|t| parser::parse(t, &mut self.ids)) {
            Ok(f) => f,
            Err(d) => {
                self.diags.push(d);
                File { imports: vec![], externs: vec![], app: None, themes: vec![], widgets: vec![], items: vec![], styles: None }
            }
        };
        let imports = file.imports.clone();
        self.files.push(file);
        self.imports.push(HashMap::new());
        self.stack.push((key, display.clone()));
        let dir = path.parent().unwrap_or(Path::new("."));
        for imp in imports {
            if !imp.path.ends_with(".wsp") {
                self.diags.push(err(imp.span, "import paths must end in `.wsp`"));
                continue;
            }
            let Some(k) = self.visit(&dir.join(&imp.path), join_display(&display, &imp.path), Some(imp.span)) else {
                continue;
            };
            let name = match (&imp.alias, self.files[k].widgets.first()) {
                (Some(a), _) => a.clone(),
                (None, Some(w)) => w.name.clone(),
                (None, None) => continue, // the resolver reports the missing widget
            };
            if self.imports[fi].insert(name.clone(), k).is_some() {
                self.diags.push(err(imp.span, format!("`{name}` is already imported")).note("rename one of them with `as`"));
            }
        }
        self.stack.pop();
        self.order.push(fi);
        Some(fi)
    }
}

/// Where an `extern` file of file `k` sits, relative to the entry file's folder.
/// `None` if it is outside that folder (it could not be copied next to the page).
pub fn extern_rel(prog: &Program, k: usize, path: &str) -> Option<String> {
    let full = join_display(&prog.src.files[k].0, path);
    let entry = &prog.src.files[prog.entry].0;
    let dir = entry.rsplit_once('/').map_or("", |d| d.0);
    let rel = if dir.is_empty() { full.as_str() } else { full.strip_prefix(dir)?.strip_prefix('/')? };
    (!rel.split('/').any(|s| s == "..")).then(|| rel.to_string())
}

/// `a/b/app.wsp` + `../c.wsp` -> `a/c.wsp`, without touching the file system.
fn join_display(from: &str, rel: &str) -> String {
    let mut parts: Vec<&str> = from.split('/').collect();
    parts.pop();
    for seg in rel.split(['/', '\\']) {
        match seg {
            "" | "." => {}
            ".." if parts.last().is_some_and(|p| *p != "..") && !parts.is_empty() => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

#[cfg(test)]
mod tests {
    use super::join_display;

    #[test]
    fn display_paths() {
        assert_eq!(join_display("a/b/app.wsp", "./c.wsp"), "a/b/c.wsp");
        assert_eq!(join_display("a/b/app.wsp", "../c.wsp"), "a/c.wsp");
        assert_eq!(join_display("app.wsp", "./x/y.wsp"), "x/y.wsp");
    }
}
