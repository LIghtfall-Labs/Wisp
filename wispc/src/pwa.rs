//! `wisp build`: writes the page, copies the `extern` JavaScript files next to it and,
//! with `--pwa`, adds a web app manifest, a service worker and the `app` block's files.

use std::fs;
use std::path::Path;

use crate::ast::{ExprKind, File, StrSeg};

/// A string value of the `app` block, such as its `name`.
pub fn app_str(f: &File, key: &str) -> Option<String> {
    value_str(f, app_value(f, key)?)
}

fn value_str(f: &File, e: &crate::ast::Expr) -> Option<String> {
    match &e.kind {
        // `theme.primary`: the default theme's token
        ExprKind::Member(t, name) if matches!(&t.kind, ExprKind::Name(n) if n == "theme") => {
            let theme = f.themes.iter().find(|t| t.name.is_none()).or(f.themes.first())?;
            value_str(f, &theme.tokens.iter().find(|p| p.name == *name)?.value)
        }
        ExprKind::Str(segs) => Some(lit(segs)),
        ExprKind::Color(c) => Some(format!("#{c}")),
        ExprKind::Name(n) => Some(n.clone()),
        _ => None,
    }
}

fn app_list(f: &File, key: &str) -> Vec<String> {
    match app_value(f, key).map(|e| &e.kind) {
        Some(ExprKind::List(xs)) => xs.iter().filter_map(|x| if let ExprKind::Str(s) = &x.kind { Some(lit(s)) } else { None }).collect(),
        _ => vec![],
    }
}

fn app_value<'f>(f: &'f File, key: &str) -> Option<&'f crate::ast::Expr> {
    f.app.as_ref()?.props.iter().find(|p| p.name == key).map(|p| &p.value)
}

fn lit(segs: &[StrSeg]) -> String {
    segs.iter().map(|s| if let StrSeg::Lit(t) = s { t.as_str() } else { "" }).collect()
}

/// Builds `entry` into `out`. Returns the paths written, relative to `out`.
pub fn build(entry: &Path, out: &Path, pwa: bool, release: bool) -> Result<Vec<String>, String> {
    let prog = crate::module::load(entry).map_err(|(src, ds)| src.render_all(&ds))?;
    let dir = entry.parent().unwrap_or(Path::new("."));
    let mut copies: Vec<String> = vec![];
    for (k, f) in prog.files.iter().enumerate() {
        copies.extend(f.externs.iter().filter_map(|x| crate::module::extern_rel(&prog, k, &x.path)));
    }
    let app = prog.files[prog.entry].clone();
    let checked = crate::check_program(prog).map_err(|(src, ds)| src.render_all(&ds))?;
    let mut html = crate::codegen::generate_page(&checked, crate::codegen::Opts { release });
    let mut written = vec!["index.html".to_string()];
    let mut extra = vec![];
    if pwa {
        let name = app_str(&app, "name").ok_or_else(|| format!("`--pwa` needs an `app` block with a `name` in {}", entry.display()))?;
        let icons = app_list(&app, "icons");
        copies.extend(icons.iter().cloned());
        copies.extend(app_list(&app, "files"));
        let color = app_str(&app, "color");
        let mut icon_json = vec![];
        for i in &icons {
            let bytes = fs::read(dir.join(i)).map_err(|e| format!("cannot read icon `{i}`: {e}"))?;
            let (ty, sizes) = icon_kind(i, &bytes);
            icon_json.push(format!("{{\"src\":{},\"sizes\":\"{sizes}\",\"type\":\"{ty}\"}}", json(i)));
        }
        let manifest = format!(
            "{{\"name\":{},\"short_name\":{},\"start_url\":\"./\",\"scope\":\"./\",\"display\":\"standalone\",\"background_color\":{},\"theme_color\":{},\"icons\":[{}]}}\n",
            json(&name),
            json(&app_str(&app, "short_name").unwrap_or_else(|| name.clone())),
            json(&app_str(&app, "background").unwrap_or_else(|| "#ffffff".into())),
            json(color.as_deref().unwrap_or("#ffffff")),
            icon_json.join(",")
        );
        let theme = color.map_or(String::new(), |c| format!("<meta name=\"theme-color\" content=\"{c}\">\n"));
        html = html.replacen("</head>", &format!("<link rel=\"manifest\" href=\"manifest.webmanifest\">\n{theme}</head>"), 1);
        html = html.replacen("</body>", "<script>if (\"serviceWorker\" in navigator) navigator.serviceWorker.register(\"sw.js\")</script>\n</body>", 1);
        extra.push(("manifest.webmanifest".to_string(), manifest));
    }
    fs::create_dir_all(out).map_err(|e| format!("cannot create `{}`: {e}", out.display()))?;
    let mut hash: u64 = 0xcbf29ce484222325;
    let mut feed = |b: &[u8]| b.iter().for_each(|x| hash = (hash ^ *x as u64).wrapping_mul(0x100000001b3));
    feed(html.as_bytes());
    copies.sort();
    copies.dedup();
    for rel in &copies {
        let to = out.join(rel);
        if let Some(p) = to.parent() {
            fs::create_dir_all(p).map_err(|e| format!("cannot create `{}`: {e}", p.display()))?;
        }
        let bytes = fs::read(dir.join(rel)).map_err(|e| format!("cannot read `{rel}`: {e}"))?;
        feed(&bytes);
        fs::write(&to, bytes).map_err(|e| format!("cannot write `{}`: {e}", to.display()))?;
        written.push(rel.clone());
    }
    if pwa {
        let mut cached: Vec<String> = vec!["./".into(), "index.html".into(), "manifest.webmanifest".into()];
        cached.extend(copies.iter().cloned());
        let list: Vec<String> = cached.iter().map(|p| json(p)).collect();
        // Cache-first. Any change to the app changes the cache name, so the new worker replaces the old cache.
        let sw = format!(
            "const C = \"wisp-{hash:016x}\", F = [{}];\n\
             self.oninstall = e => e.waitUntil(caches.open(C).then(c => c.addAll(F)).then(() => self.skipWaiting()));\n\
             self.onactivate = e => e.waitUntil(caches.keys().then(ks => Promise.all(ks.filter(k => k !== C).map(k => caches.delete(k)))).then(() => self.clients.claim()));\n\
             self.onfetch = e => {{ if (e.request.method === \"GET\") e.respondWith(caches.match(e.request, {{ ignoreSearch: true }}).then(r => r || fetch(e.request))) }};\n",
            list.join(", ")
        );
        extra.push(("sw.js".to_string(), sw));
    }
    let index = out.join("index.html");
    fs::write(&index, &html).map_err(|e| format!("cannot write `{}`: {e}", index.display()))?;
    for (name, text) in extra {
        fs::write(out.join(&name), text).map_err(|e| format!("cannot write `{name}`: {e}"))?;
        written.push(name);
    }
    Ok(written)
}

/// MIME type and manifest `sizes` of an icon; PNG sizes come from its header.
fn icon_kind(path: &str, b: &[u8]) -> (&'static str, String) {
    let lower = path.to_lowercase();
    if lower.ends_with(".svg") {
        return ("image/svg+xml", "any".into());
    }
    if b.len() >= 24 && b.starts_with(b"\x89PNG") {
        let w = u32::from_be_bytes([b[16], b[17], b[18], b[19]]);
        let h = u32::from_be_bytes([b[20], b[21], b[22], b[23]]);
        return ("image/png", format!("{w}x{h}"));
    }
    let ty = if lower.ends_with(".webp") { "image/webp" } else if lower.ends_with(".ico") { "image/x-icon" } else { "image/jpeg" };
    (ty, "any".into())
}

fn json(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o += "\\\"",
            '\\' => o += "\\\\",
            c if (c as u32) < 0x20 => o += &format!("\\u{:04x}", c as u32),
            c => o.push(c),
        }
    }
    o + "\""
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pwa_output() {
        let src = std::env::temp_dir().join(format!("wisp-pwa-{}", std::process::id()));
        let _ = fs::remove_dir_all(&src);
        fs::create_dir_all(src.join("host")).unwrap();
        fs::write(src.join("app.wsp"), "extern \"./host/x.js\"\n  fn hi() -> string\n\napp\n  name: \"Demo \\\"App\\\"\"\n  color: #112233\n  icons: [\"icon.svg\"]\n  files: [\"data.txt\"]\n\nwidget App\n  @text hi()\n").unwrap();
        fs::write(src.join("host/x.js"), "export const hi = () => 'hi'\n").unwrap();
        fs::write(src.join("icon.svg"), "<svg/>").unwrap();
        fs::write(src.join("data.txt"), "data").unwrap();
        let out = src.join("dist");
        let written = build(&src.join("app.wsp"), &out, true, false).unwrap();
        assert_eq!(written, ["index.html", "data.txt", "host/x.js", "icon.svg", "manifest.webmanifest", "sw.js"]);
        let html = fs::read_to_string(out.join("index.html")).unwrap();
        assert!(html.contains("<title>Demo &quot;App&quot;</title>") || html.contains("<title>Demo \"App\"</title>"), "{html}");
        assert!(html.contains("<script type=\"module\">") && html.contains("import { hi as hi$0 } from \"./host/x.js\";"), "{html}");
        assert!(html.contains("rel=\"manifest\"") && html.contains("serviceWorker"));
        let m = fs::read_to_string(out.join("manifest.webmanifest")).unwrap();
        assert!(m.contains("\"name\":\"Demo \\\"App\\\"\"") && m.contains("\"theme_color\":\"#112233\"") && m.contains("\"sizes\":\"any\""), "{m}");
        let sw = fs::read_to_string(out.join("sw.js")).unwrap();
        assert!(sw.contains("\"host/x.js\"") && sw.contains("\"icon.svg\"") && sw.contains("\"data.txt\""), "{sw}");
        // without an app block, --pwa is refused
        fs::write(src.join("plain.wsp"), "widget P\n  @text \"p\"\n").unwrap();
        assert!(build(&src.join("plain.wsp"), &out, true, false).unwrap_err().contains("needs an `app` block"));
        fs::remove_dir_all(&src).unwrap();
    }

    #[test]
    fn png_icon_size() {
        let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        b.extend(512u32.to_be_bytes());
        b.extend(256u32.to_be_bytes());
        assert_eq!(icon_kind("a.png", &b), ("image/png", "512x256".to_string()));
    }
}
