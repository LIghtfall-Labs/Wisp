//! Golden tests.
//! - `tests/golden/<case>/app.wsp` compiles to `expected.html`, or fails with `expected.err`.
//! - `tests/errors/<name>.wsp` fails with the diagnostics in `<name>.err`.
//! Run with `WISP_BLESS=1` to rewrite the snapshots after an intended change.

use std::fs;
use std::path::{Path, PathBuf};

fn bless() -> bool {
    std::env::var_os("WISP_BLESS").is_some()
}

fn compile(entry: &Path) -> Result<String, String> {
    wispc::build_file(entry)
}

fn check_snapshot(path: &Path, actual: &str, failures: &mut Vec<String>) {
    if bless() {
        fs::write(path, actual).unwrap();
        return;
    }
    match fs::read_to_string(path) {
        Ok(expected) if expected.replace("\r\n", "\n") == actual => {}
        Ok(expected) => failures.push(format!("{}\n--- expected\n{expected}\n--- actual\n{actual}", path.display())),
        Err(_) => failures.push(format!("{} is missing; run with WISP_BLESS=1\n--- actual\n{actual}", path.display())),
    }
}

fn sorted_entries(dir: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
    v.sort();
    v
}

#[test]
fn golden_programs() {
    let mut failures = vec![];
    for dir in sorted_entries("tests/golden") {
        let entry = PathBuf::from(format!("tests/golden/{}/app.wsp", dir.file_name().unwrap().to_string_lossy()));
        match compile(&entry) {
            Ok(html) => {
                if dir.join("expected.err").exists() {
                    failures.push(format!("{}: expected an error but it compiled", entry.display()));
                }
                check_snapshot(&dir.join("expected.html"), &html, &mut failures);
            }
            Err(msg) => check_snapshot(&dir.join("expected.err"), &msg, &mut failures),
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n\n"));
}

#[test]
fn error_programs() {
    let mut failures = vec![];
    for path in sorted_entries("tests/errors") {
        if path.extension().is_none_or(|e| e != "wsp") {
            continue;
        }
        let entry = PathBuf::from(format!("tests/errors/{}", path.file_name().unwrap().to_string_lossy()));
        match compile(&entry) {
            Ok(_) => failures.push(format!("{}: expected an error but it compiled", entry.display())),
            Err(msg) => check_snapshot(&path.with_extension("err"), &msg, &mut failures),
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n\n"));
}

#[test]
fn static_program_emits_no_javascript() {
    let html = compile(Path::new("tests/golden/static/app.wsp")).unwrap();
    assert!(!html.contains("<script"), "a program without state should be plain HTML");
}

#[test]
fn runtime_is_tree_shaken() {
    let html = compile(Path::new("tests/golden/hello/app.wsp")).unwrap();
    assert!(html.contains("console.log((1 + 1));"));
    assert!(!html.contains("const $R"), "a print-only script needs no runtime");
    let counter = compile(Path::new("tests/golden/counter/app.wsp")).unwrap();
    assert!(counter.contains("$R.reactive = wrap"), "a reactive list needs the proxy");
    assert!(!counter.contains("$R.each ="), "no view `for`, so no list runtime");
}
