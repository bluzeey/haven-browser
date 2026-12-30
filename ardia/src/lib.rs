//! Haven's filter for Ardia. The same rules are built twice: as WebAssembly for Chromium tabs
//! (used by ext/haven.js) and as a Mac library for WebKit tabs (mac.rs).
#[path = "../../src/blocker.rs"]
#[allow(dead_code)]
mod blocker;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
mod chromium;

#[cfg(target_arch = "wasm32")]
mod wasm {
    use crate::blocker::{check, Reason, Verdict};
    use std::cell::RefCell;

    thread_local!(static TEXT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) });

    /// Makes room for an address of `len` bytes and says where to write it.
    #[no_mangle]
    pub extern "C" fn room(len: usize) -> *mut u8 {
        TEXT.with_borrow_mut(|t| { t.clear(); t.resize(len, 0); t.as_mut_ptr() })
    }

    /// 0 allow, 1 blocked as unsuitable, 2 load the address in `text` instead, 3 blocked for another reason.
    #[no_mangle]
    pub extern "C" fn decide(main_frame: u32) -> u32 {
        TEXT.with_borrow_mut(|t| {
            let (code, text) = match check(&String::from_utf8_lossy(t), main_frame != 0) {
                Verdict::Allow => (0, String::new()),
                Verdict::Rewrite(to) => (2, to),
                Verdict::Block(why) => (if why == Reason::Adult { 1 } else { 3 }, why.text().to_string()),
            };
            *t = text.into_bytes();
            code
        })
    }

    #[no_mangle]
    pub extern "C" fn text() -> *const u8 { TEXT.with_borrow(|t| t.as_ptr()) }
    #[no_mangle]
    pub extern "C" fn text_len() -> usize { TEXT.with_borrow(|t| t.len()) }
}
