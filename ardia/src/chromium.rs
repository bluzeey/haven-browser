//! Chromium tabs, second lock. ext/haven.js stops a page before it loads, but an extension can be switched
//! off. This check sits in the app itself: Ardia reports every address change of a tab through
//! `-[ArdiaCoreTab notify:]`, so an unsuitable page that got as far as opening is replaced at once.
use crate::blocker::{check, Verdict};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{msg_send, sel};
use objc2_foundation::NSString;
use std::ffi::c_void;
use std::sync::OnceLock;

type Notify = unsafe extern "C-unwind" fn(&AnyObject, Sel, Sel);
static OLD_NOTIFY: OnceLock<Notify> = OnceLock::new();

/// The page where an extension, and with it the first lock, could be switched off. Its shortcuts page stays open.
fn closed_page(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("chrome://extensions") else { return false };
    !rest.trim_start_matches('/').starts_with("shortcuts")
}

fn origin(url: &str) -> &str {
    let start = url.find("://").map_or(0, |i| i + 3);
    url[start..].find(['/', '?', '#']).map_or(url, |i| &url[..start + i])
}

unsafe fn text(tab: &AnyObject, which: Sel) -> String {
    let s: Option<Retained<NSString>> = msg_send![tab, performSelector: which];
    s.map(|s| s.to_string()).unwrap_or_default()
}

/// Where the tab should go instead, if it may not stay where it is.
unsafe fn elsewhere(tab: &AnyObject) -> Option<String> {
    let url = text(tab, sel!(url));
    let page = |why: &str| {
        let html = crate::mac::page(why);
        let mut out = String::from("data:text/html;charset=utf-8,");
        for b in html.bytes() {
            if b.is_ascii_alphanumeric() { out.push(b as char) } else { out.push_str(&format!("%{b:02X}")) }
        }
        out
    };
    if closed_page(&url) {
        return Some(page("This page is closed, because the filter could be switched off here."));
    }
    if !(url.starts_with("http:") || url.starts_with("https:")) {
        return None;
    }
    match check(&url, true) {
        Verdict::Allow => None,
        // Still on its way: the first lock stops it before anything opens and shows its own page
        _ if text(tab, sel!(committedOrigin)) != origin(&url) => None,
        Verdict::Rewrite(to) => Some(to),
        Verdict::Block(why) => Some(page(why.text())),
    }
}

unsafe extern "C" fn leave(tab: *mut c_void) {
    let Some(tab) = Retained::from_raw(tab.cast::<AnyObject>()) else { return };
    if let Some(to) = elsewhere(&tab) {
        let _: () = msg_send![&*tab, stop];
        let _: () = msg_send![&*tab, loadURL: &*NSString::from_str(&to), userInitiated: Bool::NO];
    }
}

unsafe extern "C-unwind" fn notify(tab: &AnyObject, cmd: Sel, what: Sel) {
    if elsewhere(tab).is_some() {
        // not from inside Chromium's own callback: right after it, on the same thread
        if let Some(kept) = Retained::retain(tab as *const _ as *mut AnyObject) {
            dispatch_async_f(&raw const _dispatch_main_q, Retained::into_raw(kept).cast(), leave);
        }
    }
    (OLD_NOTIFY.get().unwrap())(tab, cmd, what)
}

/// Chromium is loaded after us. When another library has arrived, look for its tab class once the app is idle.
/// Tabs that exist already are covered too, because the class itself is changed.
pub unsafe extern "C" fn image_loaded(_image: *const c_void, _slide: isize) {
    if OLD_NOTIFY.get().is_none() {
        dispatch_async_f(&raw const _dispatch_main_q, std::ptr::null_mut(), install);
    }
}

unsafe extern "C" fn install(_: *mut c_void) {
    if OLD_NOTIFY.get().is_some() { return }
    let Some(class) = AnyClass::get(c"ArdiaCoreTab") else { return };
    let method = class.instance_method(sel!(notify:)).filter(|_| class.instance_method(sel!(loadURL:userInitiated:)).is_some());
    match method {
        Some(m) => {
            let _ = OLD_NOTIFY.set(std::mem::transmute::<Imp, Notify>(m.implementation()));
            m.set_implementation(std::mem::transmute::<Notify, Imp>(notify));
        }
        None => eprintln!("[haven] this Ardia version has no known place for the second lock"),
    }
}

extern "C" {
    pub fn _dyld_register_func_for_add_image(func: unsafe extern "C" fn(*const c_void, isize));
}

extern "C" {
    static _dispatch_main_q: c_void;
    fn dispatch_async_f(queue: *const c_void, context: *mut c_void, work: unsafe extern "C" fn(*mut c_void));
}
