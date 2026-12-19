//! The script target and `wisp test`, run on the first of Node, Deno and Bun found
//! (skipped when there is none). `tests/script/<case>/main.wsp` prints `expected.out`
//! when run with the arguments `a b`, and exits with code 3.

use std::path::Path;

use wispc::tool;

fn runtime() -> Option<String> {
    tool::find_runtime(std::env::var("WISP_RUNTIME").ok().as_deref()).ok()
}

#[test]
fn script_runs() {
    let Some(rt) = runtime() else {
        eprintln!("skipping script tests: no JavaScript runtime found");
        return;
    };
    let dir = Path::new("tests/script/hello");
    let js = tool::build_script(&dir.join("main.wsp"), false).unwrap_or_else(|e| panic!("{e}"));
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("hello.mjs");
    std::fs::write(&file, &js).unwrap();
    let out = tool::runtime_cmd(&rt, &file, &["a".into(), "b".into()]).output().unwrap();
    let expected = std::fs::read_to_string(dir.join("expected.out")).unwrap().replace("\r\n", "\n");
    assert_eq!(String::from_utf8_lossy(&out.stdout), expected, "stderr: {}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.code(), Some(3));
    // a release build gives the same output without the checks
    let rel = tool::build_script(&dir.join("main.wsp"), true).unwrap();
    assert!(rel.len() < js.len() && !rel.contains("$L.ci(") && !rel.contains("\n  "));
    std::fs::write(&file, &rel).unwrap();
    let out = tool::runtime_cmd(&rt, &file, &["a".into(), "b".into()]).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
}

#[test]
fn tests_run() {
    let Some(rt) = runtime() else { return };
    let (results, errors) = tool::run_tests(Path::new("tests/script/hello"), Some(&rt)).unwrap();
    assert!(errors.is_empty(), "{errors:?}");
    let got: Vec<(String, Option<String>)> = results.iter().map(|r| (format!("{}: {}", r.file, r.name), r.failure.clone())).collect();
    assert_eq!(
        got,
        [
            ("tests/script/hello/lib/words.wsp: count skips empty words".to_string(), None),
            ("tests/script/hello/main.wsp: half".to_string(), None),
            ("tests/script/hello/main.wsp: fails".to_string(), Some("assert failed at tests/script/hello/main.wsp:61:10: nope".to_string())),
            ("tests/script/hello/main.wsp: match result".to_string(), None),
        ]
    );
}

#[test]
fn script_rules() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("script_rules");
    std::fs::create_dir_all(&dir).unwrap();
    let cases = [
        ("widget A\n  @text \"a\"\n", "a script cannot have visible widgets"),
        ("hidden widget A\n  fn main() -> int\n    return 0\n", "a script starts at `fn main(args: list<string>) -> int`"),
        ("hidden widget A\n  fn main(args: list<string>) -> int\n    save(\"k\", 1)\n    return 0\n", "only works in a page"),
    ];
    for (i, (src, want)) in cases.iter().enumerate() {
        let f = dir.join(format!("c{i}.wsp"));
        std::fs::write(&f, src).unwrap();
        let e = tool::build_script(&f, false).unwrap_err();
        assert!(e.contains(want), "case {i}: {e}");
    }
}
