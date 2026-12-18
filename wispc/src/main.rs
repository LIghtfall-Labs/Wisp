use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage: wisp <command> ...

commands:
  build <file.wsp> [-o <dir>] [--pwa]
                                 compile to <dir>/index.html (default dir: dist); --pwa adds
                                 a manifest and service worker from the `app` block
  run <file.wsp> [--port <n>]    serve on http://127.0.0.1:<n> (default 8080), rebuilding on refresh
  check <file.wsp>               type-check only
  fmt <file.wsp> [--check]       format the file in place (--check: only report)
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
        "fmt" => fmt(rest),
        "new" => new(rest),
        "install" => install(),
        "help" | "--help" | "-h" => {
            print!("{USAGE}");
            Ok(())
        }
        _ => Err(format!("unknown command `{cmd}`\n\n{USAGE}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("{}", msg.trim_end());
            ExitCode::FAILURE
        }
    }
}

/// The source file argument and the value of `flag`, if given.
fn parse_args(rest: &[String], flag: &str) -> Result<(PathBuf, Option<String>), String> {
    let mut file = None;
    let mut value = None;
    let mut it = rest.iter();
    while let Some(a) = it.next() {
        if a == flag {
            value = Some(it.next().ok_or(format!("`{flag}` needs a value"))?.clone());
        } else if a.starts_with('-') {
            return Err(format!("unknown option `{a}`"));
        } else if file.is_none() {
            file = Some(PathBuf::from(a));
        } else {
            return Err(format!("unexpected argument `{a}`"));
        }
    }
    Ok((file.ok_or(format!("missing source file\n\n{USAGE}"))?, value))
}

fn build(rest: &[String]) -> Result<(), String> {
    let pwa = rest.iter().any(|a| a == "--pwa");
    let rest: Vec<String> = rest.iter().filter(|a| *a != "--pwa").cloned().collect();
    let (file, out) = parse_args(&rest, "-o")?;
    let dir = PathBuf::from(out.unwrap_or_else(|| "dist".into()));
    for f in wispc::pwa::build(&file, &dir, pwa)? {
        println!("wrote {}", dir.join(f).display());
    }
    Ok(())
}

fn run(rest: &[String]) -> Result<(), String> {
    let (file, port) = parse_args(rest, "--port")?;
    let port = match port {
        Some(p) => p.parse().map_err(|_| format!("bad port `{p}`"))?,
        None => 8080,
    };
    wispc::build_file(&file)?;
    wispc::serve::run(&file, port)
}

fn check(rest: &[String]) -> Result<(), String> {
    let (file, _) = parse_args(rest, "")?;
    let prog = wispc::module::load(&file).map_err(|(src, ds)| src.render_all(&ds))?;
    let n = prog.files.len();
    wispc::check_program(prog).map_err(|(src, ds)| src.render_all(&ds))?;
    println!("ok: {n} file(s) checked");
    Ok(())
}

fn fmt(rest: &[String]) -> Result<(), String> {
    let only_check = rest.iter().any(|a| a == "--check");
    let rest: Vec<String> = rest.iter().filter(|a| *a != "--check").cloned().collect();
    let (file, _) = parse_args(&rest, "")?;
    let src = fs::read_to_string(&file).map_err(|e| format!("cannot read `{}`: {e}", file.display()))?;
    let formatted = wispc::fmt::format(&src).map_err(|d| {
        let mut sm = wispc::diag::SourceMap::default();
        sm.add(file.to_string_lossy().replace('\\', "/"), src.clone());
        sm.render(&d)
    })?;
    if formatted == src {
        println!("{} is already formatted", file.display());
    } else if only_check {
        return Err(format!("{} is not formatted", file.display()));
    } else {
        fs::write(&file, formatted).map_err(|e| format!("cannot write `{}`: {e}", file.display()))?;
        println!("formatted {}", file.display());
    }
    Ok(())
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

fn new(rest: &[String]) -> Result<(), String> {
    let [name] = rest else { return Err(format!("usage: wisp new <name>\n\n{USAGE}")) };
    let dir = Path::new(name);
    if dir.exists() {
        return Err(format!("`{name}` already exists"));
    }
    fs::create_dir_all(dir).map_err(|e| format!("cannot create `{name}`: {e}"))?;
    fs::write(dir.join("app.wsp"), STARTER).map_err(|e| format!("cannot write app.wsp: {e}"))?;
    println!("created {name}/app.wsp\nnext: wisp run {name}/app.wsp");
    Ok(())
}

/// Copies this exe into a per-user folder and appends it to the user PATH.
fn install() -> Result<(), String> {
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
    Ok(())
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
        Ok(()) => println!("
Done. Open a new terminal (PowerShell) and type: wisp new hello"),
        Err(e) => eprintln!("error: {e}"),
    }
    println!("Press Enter to close.");
    let _ = std::io::stdin().read_line(&mut String::new());
    if r.is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
