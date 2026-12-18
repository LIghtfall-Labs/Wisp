//! `wisp run`: a minimal local HTTP server on the standard library. The page is
//! rebuilt on every request for `/`, so a browser refresh shows the latest source.

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;

pub fn run(entry: &Path, port: u16) -> Result<(), String> {
    let listener = TcpListener::bind(("127.0.0.1", port)).map_err(|e| format!("cannot listen on port {port}: {e}"))?;
    println!("serving {} at http://127.0.0.1:{port}/", entry.display());
    println!("refresh the page to rebuild; press Ctrl+C to stop");
    let root = entry.parent().unwrap_or(Path::new("."));
    for stream in listener.incoming().flatten() {
        let _ = handle(stream, entry, root);
    }
    Ok(())
}

fn handle(mut s: TcpStream, entry: &Path, root: &Path) -> std::io::Result<()> {
    let mut buf = [0u8; 8192];
    let n = s.read(&mut buf)?;
    let req = String::from_utf8_lossy(&buf[..n]);
    let path = req.split_whitespace().nth(1).unwrap_or("/");
    let path = path.split('?').next().unwrap_or("/");
    let (status, ctype, body) = if path == "/" || path == "/index.html" {
        match crate::build_file(entry) {
            Ok(html) => ("200 OK", "text/html; charset=utf-8", html.into_bytes()),
            Err(msg) => {
                let page = format!("<!DOCTYPE html><title>wisp error</title><pre>{}</pre>", msg.replace('&', "&amp;").replace('<', "&lt;"));
                ("500 Internal Server Error", "text/html; charset=utf-8", page.into_bytes())
            }
        }
    } else {
        let rel = path.trim_start_matches('/');
        // a trailing slash means the folder's index.html
        let rel = if rel.ends_with('/') { format!("{rel}index.html") } else { rel.to_string() };
        let rel = rel.as_str();
        // only plain relative paths inside the project folder
        if rel.split('/').any(|seg| seg == ".." || seg.is_empty()) || rel.contains(['\\', ':']) {
            ("403 Forbidden", "text/plain", b"forbidden".to_vec())
        } else {
            match fs::read(root.join(rel)) {
                Ok(bytes) => ("200 OK", content_type(rel), bytes),
                Err(_) => ("404 Not Found", "text/plain", b"not found".to_vec()),
            }
        }
    };
    write!(s, "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", body.len())?;
    s.write_all(&body)
}

fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css",
        "js" => "text/javascript",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "json" => "application/json",
        _ => "application/octet-stream",
    }
}
