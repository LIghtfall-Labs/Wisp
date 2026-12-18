//! End-to-end tests in a real browser engine.
//! Each `tests/e2e/<case>/` has `app.wsp`, `actions.js` (run after the page loads)
//! and `expected.dom`, the page's body afterwards. `console.log` output is appended
//! as `<pre id="log">`. Needs a Chromium-based browser (Edge or Chrome; override
//! with `WISP_BROWSER`); the test is skipped when none is found.
//! Run with `WISP_BLESS=1` to rewrite the snapshots.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn browser() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("WISP_BROWSER") {
        return Some(PathBuf::from(p));
    }
    [
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/usr/bin/google-chrome",
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
    ]
    .iter()
    .map(PathBuf::from)
    .find(|p| p.exists())
}

const CAPTURE: &str = "<script>window.$log=[];const $l=console.log;console.log=(...a)=>{$log.push(a.join(' '));$l(...a)};\
window.onerror=(m)=>{$log.push('ERROR: '+m)};</script>";

/// The body of the dumped DOM, one tag per line, without scripts and empty comments.
fn normalize(dom: &str) -> String {
    let body = dom.split("<body>").nth(1).unwrap_or(dom);
    let body = body.split("</body>").next().unwrap_or(body);
    let mut out = String::new();
    let mut rest = body;
    while let Some(i) = rest.find("<script>") {
        out += &rest[..i];
        rest = rest[i..].split_once("</script>").map_or("", |x| x.1);
    }
    out += rest;
    out.replace("<!---->", "").replace("><", ">\n<").lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n") + "\n"
}

#[test]
fn browser_behaviour() {
    let Some(browser) = browser() else {
        eprintln!("skipping e2e tests: no Chromium-based browser found (set WISP_BROWSER)");
        return;
    };
    let work = Path::new(env!("CARGO_TARGET_TMPDIR")).join("e2e");
    fs::create_dir_all(&work).unwrap();
    let mut dirs: Vec<PathBuf> = fs::read_dir("tests/e2e").unwrap().map(|e| e.unwrap().path()).collect();
    dirs.sort();
    let mut failures = vec![];
    for dir in dirs {
        let name = dir.file_name().unwrap().to_string_lossy().to_string();
        let html = wispc::build_file(&dir.join("app.wsp")).unwrap_or_else(|e| panic!("{name}: {e}"));
        let actions = fs::read_to_string(dir.join("actions.js")).unwrap_or_default();
        let tail = format!(
            "<script>\ntry {{\n{actions}\n}} catch (e) {{ $log.push('ERROR: ' + e.message) }}\n\
             document.body.insertAdjacentHTML('beforeend', '<pre id=\"log\">' + $log.join('\\n') + '</pre>');\n</script>\n</body>"
        );
        let page = html.replacen("<head>", &format!("<head>\n{CAPTURE}"), 1).replacen("</body>", &tail, 1);
        let file = work.join(format!("{name}.html"));
        fs::write(&file, page).unwrap();
        let url = format!("file:///{}", file.to_string_lossy().replace('\\', "/").trim_start_matches('/'));
        let out = Command::new(&browser)
            .args(["--headless", "--disable-gpu", "--no-first-run", "--no-default-browser-check"])
            // lets `after` timers fire before the DOM is captured
            .arg("--virtual-time-budget=2000")
            .arg(format!("--user-data-dir={}", work.join("profile").display()))
            .args(["--dump-dom", &url])
            .output()
            .expect("failed to start the browser");
        let actual = normalize(&String::from_utf8_lossy(&out.stdout));
        let expected_path = dir.join("expected.dom");
        if std::env::var_os("WISP_BLESS").is_some() {
            fs::write(&expected_path, &actual).unwrap();
            continue;
        }
        let expected = fs::read_to_string(&expected_path).unwrap_or_default().replace("\r\n", "\n");
        if expected != actual {
            failures.push(format!("{name}\n--- expected\n{expected}--- actual\n{actual}"));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}
