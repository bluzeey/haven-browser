//! Bookmarks, open tabs and known site names, kept in one small file on this Mac.
use serde_json::{json, Value};
use std::path::PathBuf;

pub fn home() -> PathBuf { PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/tmp".into())) }

pub fn esc(s: &str) -> String { s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;") }

#[derive(Default)]
pub struct Store {
    pub session: Vec<String>,
    pub hosts: Vec<String>,
    marks: Vec<(String, String)>,
    last: String,
}

const FIRST: &[(&str, &str)] = &[
    ("https://www.youtube.com/", "YouTube"), ("https://studio.youtube.com/", "YouTube Studio"), ("https://mail.google.com/", "Gmail"), ("https://www.instagram.com/", "Instagram"), ("https://x.com/", "X"),
    ("https://www.reddit.com/", "Reddit"), ("https://www.threads.com/", "Threads"), ("https://substack.com/", "Substack"), ("https://github.com/", "GitHub"), ("https://claude.ai/", "Claude"),
];

fn file() -> PathBuf {
    let dir = home().join("Library/Application Support").join(if cfg!(feature = "selftest") { "Haven Test" } else { "Haven" });
    let _ = std::fs::create_dir_all(&dir);
    dir.join("haven.json")
}

/// Problems worth fixing, one line each. Site names only for pages that failed; for blocks only the kind, never the address.
pub fn health(kind: &str, detail: &str) {
    use std::io::Write;
    let path = file().with_file_name("health.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 1_000_000) { let _ = std::fs::rename(&path, path.with_extension("old.log")); }
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) { let _ = f.write_all(format!("{t}\t{kind}\t{}\n", detail.replace(['\n', '\t'], " ")).as_bytes()); }
}

impl Store {
    pub fn open() -> Self {
        let j: Value = std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
        let list = |k: &str| j[k].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect::<Vec<_>>()).unwrap_or_default();
        let marks = j["marks"].as_array().map(|a| a.iter().filter_map(|m| Some((m[0].as_str()?.to_string(), m[1].as_str()?.to_string()))).collect())
            .unwrap_or_else(|| FIRST.iter().map(|(u, t)| (u.to_string(), t.to_string())).collect());
        Store { session: list("session"), hosts: list("hosts"), marks, last: String::new() }
    }

    pub fn save(&mut self) {
        let text = json!({"session": self.session, "hosts": self.hosts, "marks": self.marks}).to_string();
        if text == self.last { return; }
        let tmp = file().with_extension("new");
        if std::fs::write(&tmp, &text).and_then(|_| std::fs::rename(&tmp, file())).is_ok() { self.last = text; }
    }

    /// Most recent first, for completing addresses while typing.
    pub fn visited(&mut self, url: &str) {
        let Some(h) = super::host(url) else { return };
        let h = h.trim_start_matches("www.").to_string();
        if self.hosts.first() == Some(&h) { return; }
        self.hosts.retain(|x| *x != h);
        self.hosts.insert(0, h);
        self.hosts.truncate(300);
    }

    pub fn marked(&self, url: &str) -> bool { self.marks.iter().any(|m| m.0 == url) }

    pub fn mark(&mut self, url: &str, title: &str) -> &'static str {
        let text = if self.marked(url) { self.marks.retain(|m| m.0 != url); "Bookmark removed" }
            else { self.marks.push((url.into(), if title.is_empty() { url.into() } else { title.into() })); "Bookmarked" };
        self.save();
        text
    }

    pub fn start_page(&self, css: &str) -> String {
        let tiles: String = self.marks.iter().map(|(u, t)| format!("<a href=\"{}\"><i>{}</i><img alt=\"\" src=\"https://{}/favicon.ico\" onload=\"this.previousSibling.remove()\" onerror=\"this.remove()\"><span>{}</span></a>", esc(u), esc(&t.chars().next().unwrap_or('?').to_uppercase().to_string()), esc(&super::host(u).unwrap_or_default()), esc(t))).collect();
        format!("<!doctype html><meta charset=utf-8><title>New tab</title><style>{css}</style><div class=grid>{tiles}</div>")
    }
}
