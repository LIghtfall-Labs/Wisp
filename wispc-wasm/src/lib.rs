//! Plain `extern "C"` wrapper around wispc for the browser (std-only, no wasm-bindgen).
//!
//! JS writes the request into memory from `wisp_alloc`, calls `wisp_run`, then reads the
//! JSON reply at `wisp_result_ptr()` / `wisp_result_len()`.
//!
//! Request: `entry \0 path \0 text \0 path \0 text ...` (UTF-8). For `fmt` the only file is `entry`.
//! Reply: `{"ok":bool,"out":"html | formatted text","diags":[{file,line,col,len,msg,note}]}`.

use std::collections::HashMap;
use std::fmt::Write;

use wispc::diag::{Diag, SourceMap};

static mut RESULT: Vec<u8> = Vec::new();

#[no_mangle]
pub extern "C" fn wisp_alloc(len: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(len);
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

#[no_mangle]
pub extern "C" fn wisp_free(ptr: *mut u8, len: usize) {
    unsafe { drop(Vec::from_raw_parts(ptr, 0, len)) }
}

#[no_mangle]
pub extern "C" fn wisp_result_ptr() -> *const u8 {
    unsafe { (*std::ptr::addr_of!(RESULT)).as_ptr() }
}

#[no_mangle]
pub extern "C" fn wisp_result_len() -> usize {
    unsafe { (*std::ptr::addr_of!(RESULT)).len() }
}

/// op: 0 = build, 1 = check, 2 = fmt
#[no_mangle]
pub extern "C" fn wisp_run(op: u32, ptr: *const u8, len: usize) {
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    let reply = run(op, &String::from_utf8_lossy(bytes));
    unsafe { *std::ptr::addr_of_mut!(RESULT) = reply.into_bytes() };
}

fn run(op: u32, req: &str) -> String {
    let mut parts = req.split('\0');
    let entry = parts.next().unwrap_or("app.wsp").to_string();
    let mut files: HashMap<String, String> = HashMap::new();
    while let (Some(p), Some(t)) = (parts.next(), parts.next()) {
        files.insert(p.to_string(), t.to_string());
    }
    if op == 2 {
        let src = files.get(&entry).cloned().unwrap_or_default();
        return match wispc::fmt::format(&src) {
            Ok(out) => reply(true, &out, &[], &SourceMap::default()),
            Err(d) => {
                let mut sm = SourceMap::default();
                sm.add(entry, src);
                reply(false, "", &[d], &sm)
            }
        };
    }
    let read = |p: &str| files.get(p).cloned();
    // the files directly inside a directory ("" is the top)
    let list = |dir: &str| -> Vec<String> {
        files
            .keys()
            .filter(|p| p.ends_with(".wsp"))
            .filter(|p| match p.rsplit_once('/') {
                Some((d, _)) => d == dir,
                None => dir.is_empty(),
            })
            .cloned()
            .collect()
    };
    let prog = match wispc::module::load_vfs(&entry, &read, &list) {
        Ok(p) => p,
        Err((sm, ds)) => return reply(false, "", &ds, &sm),
    };
    if op == 1 {
        return match wispc::check_program(prog) {
            Ok(_) => reply(true, "", &[], &SourceMap::default()),
            Err((sm, ds)) => reply(false, "", &ds, &sm),
        };
    }
    match wispc::compile(prog) {
        Ok(html) => reply(true, &html, &[], &SourceMap::default()),
        Err((sm, ds)) => reply(false, "", &ds, &sm),
    }
}

fn reply(ok: bool, out: &str, diags: &[Diag], sm: &SourceMap) -> String {
    let mut s = format!("{{\"ok\":{ok},\"out\":{},\"diags\":[", json(out));
    for (i, d) in diags.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let file = sm.files.get(d.span.file as usize).map_or("", |f| f.0.as_str());
        let _ = write!(
            s,
            "{{\"file\":{},\"line\":{},\"col\":{},\"len\":{},\"msg\":{},\"note\":{}}}",
            json(file),
            d.span.line,
            d.span.col,
            d.span.len,
            json(&d.msg),
            d.note.as_deref().map_or("null".to_string(), json)
        );
    }
    s + "]}"
}

fn json(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(o, "\\u{:04x}", c as u32);
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_checks_and_reports() {
        let ok = "app.wsp\0app.wsp\0widget App\n  @text \"hi\"\n";
        let r = run(0, ok);
        assert!(r.starts_with("{\"ok\":true") && !r.contains('\n'), "{r}");
        let bad = "app.wsp\0app.wsp\0widget App\n  @text \"hi\", colr: red\n";
        let r = run(1, bad);
        assert!(r.contains("\"ok\":false") && r.contains("\"line\":2"), "{r}");
        let imp = "app.wsp\0app.wsp\0import \"./ui\"\nwidget App\n  @B\0ui/b.wsp\0widget B\n  @text \"b\"\n";
        assert!(run(0, imp).starts_with("{\"ok\":true"), "{}", run(0, imp));
        let same = "app.wsp\0app.wsp\0widget App\n  @B\0b.wsp\0widget B\n  @text \"b\"\n";
        assert!(run(0, same).starts_with("{\"ok\":true"), "{}", run(0, same));
        assert!(run(0, imp).starts_with("{\"ok\":true"), "{}", run(0, imp));
    }
}
