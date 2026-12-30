//! Automated checks, never part of the real app. HAVEN_TEST names a file: one address per line, or "js:" code.
use super::*;
use std::cell::Cell;
thread_local! { static AT: Cell<(usize, u64)> = const { Cell::new((0, 0)) }; }

pub fn step(app: &App) {
    let Ok(file) = std::env::var("HAVEN_TEST") else { return };
    let out = std::env::var("HAVEN_OUT").unwrap();
    let wait: u64 = std::env::var("HAVEN_WAIT").ok().and_then(|w| w.parse().ok()).unwrap_or(30);
    let lines: Vec<String> = std::fs::read_to_string(file).unwrap().lines().map(String::from).filter(|l| !l.is_empty()).collect();
    let (i, t) = AT.get();
    let web = app.current().unwrap();
    if t == 0 {
        let Some(l) = lines.get(i) else { NSApplication::sharedApplication(app.mtm()).terminate(None); return };
        if let Some(js) = l.strip_prefix("js:") {
            let l2 = js.to_string();
            let done = RcBlock::new(move |r: *mut AnyObject, e: *mut NSError| {
                let v = unsafe { r.as_ref() }.map(|o| { let d: Retained<NSString> = unsafe { msg_send![o, description] }; d.to_string() }).or(unsafe { e.as_ref() }.map(|e| format!("error {}", e.localizedDescription()))).unwrap_or("nothing".into());
                println!("JS {} => {}", &l2.chars().take(60).collect::<String>(), v);
            });
            unsafe { web.evaluateJavaScript_completionHandler(&NSString::from_str(js), Some(&done)) };
        } else if let Some(c) = l.strip_prefix("cmd:") {
            app.command(c);
        } else { app.command(&serde_json::json!({"cmd": "go", "v": l}).to_string()); }
        AT.set((i, 1));
    } else if t > u64::MAX - 100 {
        AT.set((i, t.wrapping_add(1)));
    } else if t >= wait || (t > 5 && (lines[i].starts_with("js:") || lines[i].starts_with("cmd:"))) {
        let s = app.ivars().s.borrow();
        let tab = s.tabs.iter().find(|t| t.id == s.current).unwrap();
        println!("{i:02} {} | shown={} | real={} | title={} | tabs={}", lines[i], tab.url, address(&web), tab.title, s.tabs.len());
        let views = [("bar", s.bar.clone().unwrap()), ("page", web.clone())];
        drop(s);
        for (n, v) in views {
            let path = format!("{out}/{i:02}-{n}.tiff");
            let done = RcBlock::new(move |img: *mut NSImage, _e: *mut NSError| {
                if let Some(d) = unsafe { img.as_ref() }.and_then(|i| i.TIFFRepresentation()) { let _ = std::fs::write(&path, d.to_vec()); }
            });
            unsafe { v.takeSnapshotWithConfiguration_completionHandler(None, &done) };
        }
        AT.set((i + 1, u64::MAX - 5));
    } else { AT.set((i, t + 1)); }
}
