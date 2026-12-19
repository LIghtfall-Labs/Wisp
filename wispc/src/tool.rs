//! The parts of the command-line tool that are not page builds: the script target,
//! `wisp test`, `wisp check --json` and finding files under a path.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::codegen::{self, Opts};
use crate::diag::{Diag, SourceMap};
use crate::types::Target;

/// Reads an `extern` host file by its display path.
fn host(p: &str) -> Option<String> {
    fs::read_to_string(p).ok()
}

/// Loads, checks and compiles `entry` for `--target script`.
pub fn build_script(entry: &Path, release: bool) -> Result<String, String> {
    let prog = crate::module::load(entry).map_err(|(src, ds)| src.render_all(&ds))?;
    let c = crate::check_for(prog, Target::Script).map_err(|(src, ds)| src.render_all(&ds))?;
    Ok(codegen::generate_script(&c, Opts { release }, &host))
}

/// The JavaScript runtimes a script can run on, in the order `wisp run` tries them.
pub const RUNTIMES: [&str; 3] = ["node", "deno", "bun"];

/// The first runtime on `PATH`, or `want` if it is given and present.
pub fn find_runtime(want: Option<&str>) -> Result<String, String> {
    if let Some(w) = want {
        if !RUNTIMES.contains(&w) {
            return Err(format!("unknown runtime `{w}` (use node, deno or bun)"));
        }
        return if on_path(w) { Ok(w.to_string()) } else { Err(format!("`{w}` is not on PATH")) };
    }
    RUNTIMES.iter().find(|r| on_path(r)).map(|r| r.to_string()).ok_or_else(|| "no JavaScript runtime found: install Node, Deno or Bun".to_string())
}

fn on_path(name: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else { return false };
    std::env::split_paths(&path).any(|d| {
        let p = d.join(name);
        p.is_file() || p.with_extension("exe").is_file() || p.with_extension("cmd").is_file()
    })
}

/// A command that runs the script at `file` on `runtime` with `args`.
pub fn runtime_cmd(runtime: &str, file: &Path, args: &[String]) -> Command {
    let mut c = Command::new(runtime);
    if runtime == "deno" {
        c.args(["run", "-A", "--quiet"]);
    }
    c.arg(file).args(args);
    c
}

/// A scratch file path for a generated script.
fn scratch(tag: &str) -> PathBuf {
    let n = std::process::id();
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    std::env::temp_dir().join(format!("wisp-{tag}-{n}-{t}.mjs"))
}

/// Builds `entry` as a script and runs it; returns the program's exit code.
pub fn run_script(entry: &Path, runtime: Option<&str>, args: &[String]) -> Result<i32, String> {
    let js = build_script(entry, false)?;
    let rt = find_runtime(runtime)?;
    let file = scratch("run");
    fs::write(&file, js).map_err(|e| format!("cannot write `{}`: {e}", file.display()))?;
    let status = runtime_cmd(&rt, &file, args).status();
    let _ = fs::remove_file(&file);
    let status = status.map_err(|e| format!("cannot start `{rt}`: {e}"))?;
    Ok(status.code().unwrap_or(1))
}

/// Every `.wsp` file under `path` (or `path` itself), sorted. Hidden folders, `target`
/// and `node_modules` are skipped.
pub fn wsp_files(path: &Path) -> Result<Vec<PathBuf>, String> {
    if path.is_file() {
        return Ok(vec![path.to_path_buf()]);
    }
    if !path.is_dir() {
        return Err(format!("cannot find `{}`", path.display()));
    }
    let mut out = vec![];
    let mut stack = vec![path.to_path_buf()];
    while let Some(d) = stack.pop() {
        let rd = fs::read_dir(&d).map_err(|e| format!("cannot read `{}`: {e}", d.display()))?;
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if p.is_dir() {
                if !name.starts_with('.') && name != "target" && name != "node_modules" {
                    stack.push(p);
                }
            } else if name.ends_with(".wsp") {
                out.push(p.strip_prefix("./").map_or(p.clone(), Path::to_path_buf));
            }
        }
    }
    out.sort();
    Ok(out)
}

/// The outcome of one `test` block.
pub struct TestResult {
    pub file: String,
    pub name: String,
    /// `None` when it passed; otherwise what went wrong, such as `assert failed at f.wsp:3:5`.
    pub failure: Option<String>,
}

/// Runs every `test` block in the files under `path`, each in a fresh program.
/// Files that fail to compile are reported as errors, rendered.
pub fn run_tests(path: &Path, runtime: Option<&str>) -> Result<(Vec<TestResult>, Vec<String>), String> {
    let rt = find_runtime(runtime)?;
    let mut results = vec![];
    let mut errors = vec![];
    for f in wsp_files(path)? {
        let Ok(text) = fs::read_to_string(&f) else { continue };
        if !text.lines().any(|l| l.starts_with("test ")) {
            continue;
        }
        let shown = f.to_string_lossy().replace('\\', "/");
        let prog = match crate::module::load(&f) {
            Ok(p) => p,
            Err((src, ds)) => {
                errors.push(src.render_all(&ds));
                continue;
            }
        };
        let c = match crate::check_for(prog, Target::Test) {
            Ok(c) => c,
            Err((src, ds)) => {
                errors.push(src.render_all(&ds));
                continue;
            }
        };
        for (i, t) in c.prog.files[c.prog.entry].tests.iter().enumerate() {
            let js = codegen::generate_test(&c, i, &host);
            let file = scratch("test");
            fs::write(&file, js).map_err(|e| format!("cannot write `{}`: {e}", file.display()))?;
            let out = runtime_cmd(&rt, &file, &[]).output();
            let _ = fs::remove_file(&file);
            let out = out.map_err(|e| format!("cannot start `{rt}`: {e}"))?;
            let stdout = String::from_utf8_lossy(&out.stdout);
            let failure = if stdout.lines().any(|l| l == "wisp-test: ok") && out.status.success() {
                None
            } else if let Some(m) = stdout.lines().find_map(|l| l.strip_prefix("wisp-test: fail ")) {
                Some(m.to_string())
            } else {
                let err = String::from_utf8_lossy(&out.stderr);
                Some(err.lines().find(|l| !l.trim().is_empty()).unwrap_or("the test did not finish").to_string())
            };
            results.push(TestResult { file: shown.clone(), name: t.name.clone(), failure });
        }
    }
    Ok((results, errors))
}

/// `wisp check --json`: `{"ok":bool,"errors":[{file,line,col,len,code,message,fix}]}`.
pub fn check_json(entry: &Path, target: Target) -> (bool, String) {
    let res = crate::module::load(entry).and_then(|p| crate::check_for(p, target).map(|_| ()));
    match res {
        Ok(()) => (true, "{\"ok\":true,\"errors\":[]}".into()),
        Err((src, ds)) => (false, diags_json(&src, &ds)),
    }
}

fn diags_json(sm: &SourceMap, ds: &[Diag]) -> String {
    let items: Vec<String> = ds
        .iter()
        .map(|d| {
            let file = sm.files.get(d.span.file as usize).map_or("", |f| f.0.as_str());
            format!(
                "{{\"file\":{},\"line\":{},\"col\":{},\"len\":{},\"code\":\"{}\",\"message\":{},\"fix\":{}}}",
                json(file),
                d.span.line,
                d.span.col,
                d.span.len,
                code(&d.msg),
                json(&d.msg),
                d.note.as_deref().map_or("null".into(), json)
            )
        })
        .collect();
    format!("{{\"ok\":false,\"errors\":[{}]}}", items.join(","))
}

/// A stable code for an error message: its text with the `quoted` parts taken out, hashed.
pub fn code(msg: &str) -> String {
    let mut shape = String::new();
    let mut quoted = false;
    for c in msg.chars() {
        if c == '`' {
            quoted = !quoted;
            if quoted {
                shape.push('_');
            }
        } else if !quoted && !c.is_ascii_digit() {
            shape.push(c);
        }
    }
    let mut h: u32 = 0x811c9dc5;
    for b in shape.bytes() {
        h = (h ^ b as u32).wrapping_mul(0x01000193);
    }
    format!("W{:04X}", h & 0xffff)
}

pub fn json(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

#[cfg(test)]
mod tests {
    use super::code;

    #[test]
    fn codes_ignore_names() {
        assert_eq!(code("unknown name `foo`"), code("unknown name `bar`"));
        assert_ne!(code("unknown name `foo`"), code("unknown type `foo`"));
        assert!(code("x").starts_with('W'));
    }
}
