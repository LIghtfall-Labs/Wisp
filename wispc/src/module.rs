//! Module loader (spec 8.1): parses the entry file, every directory it imports and the
//! widgets of its own directory that it mentions, rejects circular directory imports,
//! and orders files so that imports come before importers.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use crate::ast::{File, Id};
use crate::token::{StrPart, Token, T};
use crate::diag::{err, Diag, SourceMap, Span, NO_FILE};
use crate::{lexer, parser};

/// A name a file can use without declaring it.
#[derive(Debug, Clone)]
pub enum Bound {
    /// A widget from the same directory or from a directory imported without `as`.
    Widget(usize),
    /// `import "./ui" as ui`: widget name -> file.
    Prefix(HashMap<String, usize>),
}

pub struct Program {
    /// Indexed like `SourceMap::files` and `Span::file`.
    pub files: Vec<File>,
    pub src: SourceMap,
    /// Load order: every file after the files it imports. The entry is last.
    pub order: Vec<usize>,
    pub entry: usize,
    /// Per file: the names its imports and its directory give it.
    pub imports: Vec<HashMap<String, Bound>>,
}

impl Program {
    /// The file whose widget is rendered as the page: the entry's, or the one its `@Root` line names.
    pub fn root(&self) -> usize {
        let e = self.entry;
        match &self.files[e].root {
            Some((name, _)) => match self.imports[e].get(name) {
                Some(Bound::Widget(k)) => *k,
                _ => e,
            },
            None => e,
        }
    }
}

pub fn load(entry: &Path) -> Result<Program, (SourceMap, Vec<Diag>)> {
    load_with(entry, Source::Disk)
}

/// Like `load`, but files come from `read` (path -> text) and `list` (directory -> the
/// `.wsp` paths directly inside it) instead of the disk. Paths are `/`-separated and
/// normalised, e.g. `lib/card.wsp`; the top directory is `""`. Used by the browser build.
pub fn load_vfs(
    entry: &str,
    read: &dyn Fn(&str) -> Option<String>,
    list: &dyn Fn(&str) -> Vec<String>,
) -> Result<Program, (SourceMap, Vec<Diag>)> {
    load_with(Path::new(entry), Source::Vfs { read, list })
}

enum Source<'a> {
    Disk,
    Vfs { read: &'a dyn Fn(&str) -> Option<String>, list: &'a dyn Fn(&str) -> Vec<String> },
}

fn load_with(entry: &Path, fs: Source) -> Result<Program, (SourceMap, Vec<Diag>)> {
    let mut l = Loader {
        fs,
        files: vec![],
        src: SourceMap::default(),
        order: vec![],
        imports: vec![],
        keys: HashMap::new(),
        dir_stack: vec![],
        listing: HashMap::new(),
        ids: 0,
        diags: vec![],
    };
    let display = entry.to_string_lossy().replace('\\', "/");
    l.dir_stack.push(dir_of(&display).to_string());
    let e = l.file(&display, None);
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
    fs: Source<'a>,
    files: Vec<File>,
    src: SourceMap,
    order: Vec<usize>,
    imports: Vec<HashMap<String, Bound>>,
    /// display path -> file index
    keys: HashMap<String, usize>,
    /// Directories whose imports are being loaded, to find cycles.
    dir_stack: Vec<String>,
    /// directory -> its `.wsp` files and the widget each declares
    listing: HashMap<String, Vec<(String, Option<String>)>>,
    ids: Id,
    diags: Vec<Diag>,
}

fn dir_of(display: &str) -> &str {
    display.rsplit_once('/').map_or("", |d| d.0)
}

fn shown_dir(dir: &str) -> String {
    if dir.is_empty() {
        "./".into()
    } else {
        format!("{dir}/")
    }
}

/// The name declared by the file's `widget` or `hidden widget` line, found from tokens alone.
fn widget_name(toks: &[Token]) -> Option<String> {
    toks.windows(2).find_map(|w| match (&w[0].t, &w[1].t) {
        (T::Kw("widget"), T::Ident(n)) => Some(n.clone()),
        _ => None,
    })
}

/// Every name the file mentions, including inside string interpolations.
fn mentioned(toks: &[Token], out: &mut HashSet<String>) {
    for t in toks {
        match &t.t {
            T::Ident(n) => {
                out.insert(n.clone());
            }
            T::Str(parts) => {
                for p in parts {
                    if let StrPart::Code(code) = p {
                        mentioned(code, out);
                    }
                }
            }
            _ => {}
        }
    }
}

impl Loader<'_> {
    fn fail(&mut self, from: Option<Span>, msg: String) -> Option<usize> {
        let span = from.unwrap_or(Span { file: NO_FILE, ..Span::default() });
        self.diags.push(err(span, msg));
        None
    }

    fn read(&self, display: &str) -> Option<String> {
        match &self.fs {
            Source::Disk => fs::read_to_string(display).ok(),
            Source::Vfs { read, .. } => read(display),
        }
    }

    /// The `.wsp` files directly inside `dir`, sorted, with the widget each declares.
    fn list(&mut self, dir: &str) -> Option<Vec<(String, Option<String>)>> {
        if let Some(l) = self.listing.get(dir) {
            return Some(l.clone());
        }
        let mut paths: Vec<String> = match &self.fs {
            Source::Disk => {
                let rd = fs::read_dir(if dir.is_empty() { "." } else { dir }).ok()?;
                rd.filter_map(|e| e.ok())
                    .filter(|e| e.path().is_file())
                    .map(|e| e.file_name().to_string_lossy().to_string())
                    .filter(|n| n.ends_with(".wsp"))
                    .map(|n| if dir.is_empty() { n } else { format!("{dir}/{n}") })
                    .collect()
            }
            Source::Vfs { list, .. } => list(dir),
        };
        paths.sort();
        let mut out = vec![];
        for p in paths {
            let name = self.read(&p).and_then(|text| lexer::lex(&text, 0).ok()).and_then(|t| widget_name(&t));
            out.push((p, name));
        }
        self.listing.insert(dir.to_string(), out.clone());
        Some(out)
    }

    fn bind(&mut self, fi: usize, name: String, k: usize, span: Span) {
        match self.imports[fi].get(&name) {
            Some(Bound::Widget(j)) if *j != k => {
                let (a, b) = (self.src.files[*j].0.clone(), self.src.files[k].0.clone());
                self.diags.push(
                    err(span, format!("`{name}` is declared in both `{a}` and `{b}`")).note("import one of the directories with `as`, like `import \"./ui\" as ui`"),
                );
            }
            Some(_) => {}
            None => {
                self.imports[fi].insert(name, Bound::Widget(k));
            }
        }
    }

    fn file(&mut self, display: &str, from: Option<Span>) -> Option<usize> {
        if let Some(&i) = self.keys.get(display) {
            return Some(i);
        }
        let Some(text) = self.read(display) else {
            return self.fail(from, format!("cannot read `{display}`"));
        };
        let fi = self.src.add(display.to_string(), text.clone()) as usize;
        self.keys.insert(display.to_string(), fi);
        let mut names = HashSet::new();
        let file = match lexer::lex(&text, fi as u32) {
            Ok(toks) => {
                mentioned(&toks, &mut names);
                if let Some(own) = widget_name(&toks) {
                    names.remove(&own);
                }
                match parser::parse(toks, &mut self.ids) {
                    Ok(f) => f,
                    Err(d) => {
                        // a file that does not parse pulls in no siblings: their errors would only add noise
                        names.clear();
                        self.diags.push(d);
                        File::empty()
                    }
                }
            }
            Err(d) => {
                self.diags.push(d);
                File::empty()
            }
        };
        let imports = file.imports.clone();
        if let Some(w) = file.widgets.first() {
            names.remove(&w.name);
        }
        self.files.push(file);
        self.imports.push(HashMap::new());
        let dir = dir_of(display).to_string();
        for imp in imports {
            if imp.path.ends_with(".wsp") {
                self.diags.push(
                    err(imp.span, "an import names a directory, not a file")
                        .note("write `import \"./ui\"`; widgets in the same directory need no import"),
                );
                continue;
            }
            if !(imp.path.starts_with("./") || imp.path.starts_with("../")) {
                self.diags.push(err(imp.span, "an import path starts with `./` or `../`"));
                continue;
            }
            let target = join_display(display, &imp.path);
            if target == dir {
                self.diags.push(err(imp.span, "a file cannot import its own directory").note("widgets in the same directory are visible without an import"));
                continue;
            }
            if let Some(pos) = self.dir_stack.iter().position(|d| *d == target) {
                let mut chain: Vec<String> = self.dir_stack[pos..].iter().map(|d| shown_dir(d)).collect();
                chain.push(shown_dir(&target));
                self.diags.push(err(imp.span, format!("circular import: {}", chain.join(" -> "))));
                continue;
            }
            let Some(listing) = self.list(&target).filter(|l| !l.is_empty()) else {
                self.diags.push(err(imp.span, format!("cannot find any .wsp files in `{}`", shown_dir(&target))));
                continue;
            };
            let mut seen: HashMap<String, String> = HashMap::new();
            for (p, n) in &listing {
                if let Some(n) = n {
                    if let Some(prev) = seen.insert(n.clone(), p.clone()) {
                        self.diags.push(err(imp.span, format!("`{n}` is declared twice in `{}`: `{prev}` and `{p}`", shown_dir(&target))));
                    }
                }
            }
            self.dir_stack.push(target.clone());
            let mut found: HashMap<String, usize> = HashMap::new();
            for (p, _) in &listing {
                if let Some(k) = self.file(p, Some(imp.span)) {
                    if let Some(w) = self.files[k].widgets.first() {
                        found.insert(w.name.clone(), k);
                    }
                }
            }
            self.dir_stack.pop();
            match &imp.alias {
                Some(a) => {
                    if self.imports[fi].insert(a.clone(), Bound::Prefix(found)).is_some() {
                        self.diags.push(err(imp.span, format!("`{a}` is already imported")));
                    }
                }
                None => {
                    let mut found: Vec<(String, usize)> = found.into_iter().collect();
                    found.sort();
                    for (n, k) in found {
                        self.bind(fi, n, k, imp.span);
                    }
                }
            }
        }
        // widgets in the same directory that this file mentions
        let siblings = self.list(&dir).unwrap_or_default();
        let mut names: Vec<String> = names.into_iter().collect();
        names.sort();
        for n in names {
            let hits: Vec<&String> = siblings.iter().filter(|(p, w)| w.as_deref() == Some(n.as_str()) && p != display).map(|(p, _)| p).collect();
            match hits.as_slice() {
                [] => {}
                [p] => {
                    let p = (*p).clone();
                    let span = Span { file: fi as u32, line: 1, col: 1, offset: 0, len: 1 };
                    if let Some(k) = self.file(&p, Some(span)) {
                        self.imports[fi].entry(n).or_insert(Bound::Widget(k));
                    }
                }
                [a, b, ..] => {
                    let span = Span { file: fi as u32, line: 1, col: 1, offset: 0, len: 1 };
                    let msg = format!("`{n}` is declared twice in `{}`: `{a}` and `{b}`", shown_dir(&dir));
                    self.diags.push(err(span, msg));
                }
            }
        }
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

/// The display path of an `extern` file of file `k`.
pub fn extern_path(prog: &Program, k: usize, path: &str) -> String {
    join_display(&prog.src.files[k].0, path)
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
