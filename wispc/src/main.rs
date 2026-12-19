use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage: wisp <command> ...

commands:
  build <file.wsp> [-o <dir>] [--pwa] [--release] [--target script]
                                 compile to <dir>/index.html (default dir: dist); --pwa adds
                                 a manifest and service worker from the `app` block; --release
                                 drops runtime checks and minifies; --target script writes
                                 <dir>/<name>.js for Node, Deno and Bun
  run <file.wsp> [--port <n>]    serve on http://127.0.0.1:<n> (default 8080), rebuilding on refresh
  run <file.wsp> --target script [--runtime node|deno|bun] [-- args...]
                                 build the script and run it
  check <file.wsp> [--json] [--target script]
                                 type-check only; --json prints the errors as JSON
  test [path]                    run the `test` blocks of the files under path (default .)
                                 [--runtime node|deno|bun]
  fmt [path] [--check]           format the file, or every .wsp file under path, in place
                                 (--check: only report)
  new <name>                     create a starter project in folder <name>
  install                        (Windows) copy this exe to your user folder and add it to PATH
";

fn main() -> ExitCode {
    // The parser and checker recurse once per nesting level; give them room.
    let worker = std::thread::Builder::new().stack_size(64 << 20).spawn(real_main);
    worker.map(|h| h.join().unwrap_or(ExitCode::FAILURE)).unwrap_or(ExitCode::FAILURE)
}

fn real_main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((cmd, rest)) = args.split_first() else {
        if double_clicked() {
            return finish_double_click();
        }
        eprint!("{USAGE}");
        return ExitCode::FAILURE;
    };
    let result = match cmd.as_str() {
        "build" => build(rest),
        "run" => run(rest),
        "check" => check(rest),
        "test" => test(rest),
        "fmt" => fmt(rest),
        "new" => new(rest),
        "install" => install(),
        "help" | "--help" | "-h" => {
            print!("{USAGE}");
            Ok(0)
        }
        _ => Err(format!("unknown command `{cmd}`\n\n{USAGE}")),
    };
    match result {
        Ok(0) => ExitCode::SUCCESS,
        Ok(n) => ExitCode::from(n.clamp(1, 255) as u8),
        Err(msg) => {
            eprintln!("{}", msg.trim_end());
            ExitCode::FAILURE
        }
    }
}

/// Parsed command-line arguments: positionals, `--flag value` options, `--switch`es, and
/// everything after `--`.
struct Args {
    pos: Vec<String>,
    opts: Vec<(String, String)>,
    switches: Vec<String>,
    tail: Vec<String>,
}

impl Args {
    fn parse(rest: &[String], valued: &[&str], switches: &[&str]) -> Result<Args, String> {
        let mut a = Args { pos: vec![], opts: vec![], switches: vec![], tail: vec![] };
        let mut it = rest.iter();
        while let Some(x) = it.next() {
            if x == "--" {
                a.tail = it.cloned().collect();
                break;
            } else if valued.contains(&x.as_str()) {
                let v = it.next().ok_or(format!("`{x}` needs a value"))?;
                a.opts.push((x.clone(), v.clone()));
            } else if switches.contains(&x.as_str()) {
                a.switches.push(x.clone());
            } else if x.starts_with('-') {
                return Err(format!("unknown option `{x}`"));
            } else {
                a.pos.push(x.clone());
            }
        }
        Ok(a)
    }

    fn opt(&self, name: &str) -> Option<&str> {
        self.opts.iter().rev().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    fn on(&self, name: &str) -> bool {
        self.switches.iter().any(|s| s == name)
    }

    /// The one source file.
    fn file(&self) -> Result<PathBuf, String> {
        match self.pos.as_slice() {
            [f] => Ok(PathBuf::from(f)),
            [] => Err(format!("missing source file\n\n{USAGE}")),
            [_, x, ..] => Err(format!("unexpected argument `{x}`")),
        }
    }

    /// Whether `--target script` was given.
    fn script(&self) -> Result<bool, String> {
        match self.opt("--target") {
            None | Some("web") => Ok(false),
            Some("script") => Ok(true),
            Some(t) => Err(format!("unknown target `{t}` (use web or script)")),
        }
    }
}

fn build(rest: &[String]) -> Result<i32, String> {
    let a = Args::parse(rest, &["-o", "--target"], &["--pwa", "--release"])?;
    let file = a.file()?;
    let dir = PathBuf::from(a.opt("-o").unwrap_or("dist"));
    if a.script()? {
        if a.on("--pwa") {
            return Err("`--pwa` is for pages, not `--target script`".into());
        }
        let js = wispc::tool::build_script(&file, a.on("--release"))?;
        fs::create_dir_all(&dir).map_err(|e| format!("cannot create `{}`: {e}", dir.display()))?;
        let stem = file.file_stem().map_or("main".into(), |s| s.to_string_lossy().to_string());
        let out = dir.join(format!("{stem}.js"));
        fs::write(&out, js).map_err(|e| format!("cannot write `{}`: {e}", out.display()))?;
        println!("wrote {}", out.display());
        return Ok(0);
    }
    for f in wispc::pwa::build(&file, &dir, a.on("--pwa"), a.on("--release"))? {
        println!("wrote {}", dir.join(f).display());
    }
    Ok(0)
}

fn run(rest: &[String]) -> Result<i32, String> {
    let a = Args::parse(rest, &["--port", "--target", "--runtime"], &[])?;
    let file = a.file()?;
    if a.script()? {
        return wispc::tool::run_script(&file, a.opt("--runtime"), &a.tail);
    }
    let port = match a.opt("--port") {
        Some(p) => p.parse().map_err(|_| format!("bad port `{p}`"))?,
        None => 8080,
    };
    wispc::build_file(&file)?;
    wispc::serve::run(&file, port).map(|()| 0)
}

fn check(rest: &[String]) -> Result<i32, String> {
    let a = Args::parse(rest, &["--target"], &["--json"])?;
    let file = a.file()?;
    let target = if a.script()? { wispc::types::Target::Script } else { wispc::types::Target::Web };
    if a.on("--json") {
        let (ok, out) = wispc::tool::check_json(&file, target);
        println!("{out}");
        return Ok(if ok { 0 } else { 1 });
    }
    let prog = wispc::module::load(&file).map_err(|(src, ds)| src.render_all(&ds))?;
    let n = prog.files.len();
    wispc::check_for(prog, target).map_err(|(src, ds)| src.render_all(&ds))?;
    println!("ok: {n} file(s) checked");
    Ok(0)
}

fn test(rest: &[String]) -> Result<i32, String> {
    let a = Args::parse(rest, &["--runtime"], &[])?;
    let path = match a.pos.as_slice() {
        [] => PathBuf::from("."),
        [p] => PathBuf::from(p),
        [_, x, ..] => return Err(format!("unexpected argument `{x}`")),
    };
    let (results, errors) = wispc::tool::run_tests(&path, a.opt("--runtime"))?;
    for e in &errors {
        eprintln!("{}", e.trim_end());
    }
    let mut failed = 0;
    for r in &results {
        match &r.failure {
            None => println!("ok    {}: {}", r.file, r.name),
            Some(m) => {
                failed += 1;
                println!("FAIL  {}: {}\n      {m}", r.file, r.name);
            }
        }
    }
    let passed = results.len() - failed;
    println!("{passed} passed, {failed} failed{}", if errors.is_empty() { String::new() } else { format!(", {} file(s) did not compile", errors.len()) });
    Ok(if failed == 0 && errors.is_empty() { 0 } else { 1 })
}

fn fmt(rest: &[String]) -> Result<i32, String> {
    let a = Args::parse(rest, &[], &["--check"])?;
    let only_check = a.on("--check");
    let path = match a.pos.as_slice() {
        [] => PathBuf::from("."),
        [p] => PathBuf::from(p),
        [_, x, ..] => return Err(format!("unexpected argument `{x}`")),
    };
    let files = wispc::tool::wsp_files(&path)?;
    let mut bad = vec![];
    let mut errors = vec![];
    for file in &files {
        let src = fs::read_to_string(file).map_err(|e| format!("cannot read `{}`: {e}", file.display()))?;
        let formatted = match wispc::fmt::format(&src) {
            Ok(f) => f,
            Err(d) => {
                let mut sm = wispc::diag::SourceMap::default();
                sm.add(file.to_string_lossy().replace('\\', "/"), src.clone());
                errors.push(sm.render(&d));
                continue;
            }
        };
        if formatted == src {
            if files.len() == 1 {
                println!("{} is already formatted", file.display());
            }
        } else if only_check {
            bad.push(file.display().to_string());
        } else {
            fs::write(file, formatted).map_err(|e| format!("cannot write `{}`: {e}", file.display()))?;
            println!("formatted {}", file.display());
        }
    }
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    if !bad.is_empty() {
        return Err(bad.iter().map(|b| format!("{b} is not formatted")).collect::<Vec<_>>().join("\n"));
    }
    Ok(0)
}

const STARTER: &str = r#"widget App
  var count: int = 0

  @column padding: 24, spacing: 12, cross_align: start
    @text "Hello from Wisp", size: 24, bold: true
    @text "clicked $count times"
    @button "click me"
      click
        count += 1
"#;

fn new(rest: &[String]) -> Result<i32, String> {
    let [name] = rest else { return Err(format!("usage: wisp new <name>\n\n{USAGE}")) };
    let dir = Path::new(name);
    if dir.exists() {
        return Err(format!("`{name}` already exists"));
    }
    fs::create_dir_all(dir).map_err(|e| format!("cannot create `{name}`: {e}"))?;
    fs::write(dir.join("app.wsp"), STARTER).map_err(|e| format!("cannot write app.wsp: {e}"))?;
    println!("created {name}/app.wsp\nnext: wisp run {name}/app.wsp");
    Ok(0)
}

/// Copies this exe into a per-user folder and appends it to the user PATH.
fn install() -> Result<i32, String> {
    let base = std::env::var("LOCALAPPDATA").map_err(|_| "install is Windows-only (no %LOCALAPPDATA%)".to_string())?;
    let dir = PathBuf::from(base).join("Wisp").join("bin");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    fs::copy(&me, dir.join("wisp.exe")).map_err(|e| format!("copy failed (is wisp running?): {e}"))?;
    // Reads/writes the *user* PATH only, and skips the write if already present.
    let ps = format!(
        "$d='{}'; $p=[Environment]::GetEnvironmentVariable('Path','User');          if(($p -split ';') -notcontains $d){{[Environment]::SetEnvironmentVariable('Path',(($p.TrimEnd(';')+';'+$d).TrimStart(';')),'User')}}",
        dir.display()
    );
    let ok = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &ps]).status().map_err(|e| e.to_string())?.success();
    if !ok {
        return Err("could not update PATH".into());
    }
    println!("installed to {}
open a NEW terminal and run: wisp new hello", dir.display());
    Ok(0)
}

/// True when Windows made a fresh console just for us (exe opened from Explorer).
#[cfg(windows)]
fn double_clicked() -> bool {
    extern "system" {
        fn GetConsoleProcessList(list: *mut u32, count: u32) -> u32;
    }
    let mut pids = [0u32; 2];
    unsafe { GetConsoleProcessList(pids.as_mut_ptr(), 2) == 1 }
}
#[cfg(not(windows))]
fn double_clicked() -> bool {
    false
}

/// Double-click path: install, then keep the window open so the message can be read.
fn finish_double_click() -> ExitCode {
    let r = install();
    match &r {
        Ok(_) => println!("
Done. Open a new terminal (PowerShell) and type: wisp new hello"),
        Err(e) => eprintln!("error: {e}"),
    }
    println!("Press Enter to close.");
    let _ = std::io::stdin().read_line(&mut String::new());
    if r.is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
