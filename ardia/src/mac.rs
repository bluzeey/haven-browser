//! WebKit tabs. Ardia's extension can't see them, so this library is loaded with the app and puts Haven's
//! check in front of Ardia's own navigation delegate, and the page guard into every web view.
use crate::blocker::{check, Verdict};
use block2::DynBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Imp, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
use objc2_core_foundation::CGRect;
use objc2_foundation::{ns_string, NSString};
use objc2_web_kit::*;
use std::collections::HashMap;
use std::ptr::NonNull;
use std::sync::{Mutex, OnceLock};

type Decide = unsafe extern "C-unwind" fn(&AnyObject, Sel, &WKWebView, &WKNavigationAction, &WKWebpagePreferences, &DynBlock<dyn Fn(WKNavigationActionPolicy, NonNull<WKWebpagePreferences>)>);
type SetDelegate = unsafe extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject);
type Init = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, CGRect, &WKWebViewConfiguration) -> *mut AnyObject;

static OLD_SET: OnceLock<SetDelegate> = OnceLock::new();
static OLD_INIT: OnceLock<Init> = OnceLock::new();
static OLD_DECIDE: Mutex<Option<HashMap<usize, Decide>>> = Mutex::new(None);

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "HavenPageGuard"]
    struct Guard;
    unsafe impl NSObjectProtocol for Guard {}
    unsafe impl WKScriptMessageHandler for Guard {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn heard(&self, _pages: &WKUserContentController, message: &WKScriptMessage) {
            let why = unsafe { message.body() }.downcast::<NSString>().map(|s| s.to_string()).unwrap_or_default();
            if let Some(web) = unsafe { message.webView() } { show(&web, &why) }
        }
    }
);

pub fn page(why: &str) -> String {
    include_str!("../ext/blocked.html")
        .replace("<link rel=\"stylesheet\" href=\"blocked.css\">", concat!("<style>", include_str!("../ext/blocked.css"), "</style>"))
        .replace("<script src=\"blocked.js\"></script>", "")
        .replace("This page is blocked.", why)
}

fn show(web: &WKWebView, why: &str) {
    unsafe {
        web.stopLoading();
        web.loadHTMLString_baseURL(&NSString::from_str(&page(why)), None);
    }
}

unsafe extern "C-unwind" fn decide(
    me: &AnyObject, cmd: Sel, web: &WKWebView, action: &WKNavigationAction, prefs: &WKWebpagePreferences,
    answer: &DynBlock<dyn Fn(WKNavigationActionPolicy, NonNull<WKWebpagePreferences>)>,
) {
    let main = action.targetFrame().is_none_or(|f| f.isMainFrame());
    let request = action.request();
    let raw = request.URL().and_then(|u| u.absoluteString()).map(|s| s.to_string()).unwrap_or_default();
    if raw.starts_with("http:") || raw.starts_with("https:") || raw.starts_with("blob:") {
        match check(&raw, main) {
            Verdict::Allow => {}
            Verdict::Block(why) => {
                answer.call((WKNavigationActionPolicy::Cancel, NonNull::from(prefs)));
                if main { show(web, why.text()) }
                return;
            }
            Verdict::Rewrite(to) => {
                answer.call((WKNavigationActionPolicy::Cancel, NonNull::from(prefs)));
                if let Some(url) = objc2_foundation::NSURL::URLWithString(&NSString::from_str(&to)) {
                    web.loadRequest(&objc2_foundation::NSURLRequest::requestWithURL(&url));
                }
                return;
            }
        }
    }
    let old = OLD_DECIDE.lock().unwrap().as_ref().and_then(|m| m.get(&(me.class() as *const AnyClass as usize)).copied());
    match old {
        Some(old) => old(me, cmd, web, action, prefs, answer),
        None => answer.call((WKNavigationActionPolicy::Cancel, NonNull::from(prefs))),
    }
}

unsafe extern "C-unwind" fn set_delegate(me: &AnyObject, cmd: Sel, to: *mut AnyObject) {
    if let Some(d) = to.as_ref() {
        let class = d.class();
        let key = class as *const AnyClass as usize;
        let which = sel!(webView:decidePolicyForNavigationAction:preferences:decisionHandler:);
        let mut known = OLD_DECIDE.lock().unwrap();
        let known = known.get_or_insert_with(HashMap::new);
        if !known.contains_key(&key) {
            if let Some(method) = class.instance_method(which) {
                let new: Imp = std::mem::transmute::<Decide, Imp>(decide);
                known.insert(key, std::mem::transmute::<Imp, Decide>(method.set_implementation(new)));
            }
        }
    }
    (OLD_SET.get().unwrap())(me, cmd, to)
}

unsafe extern "C-unwind" fn init(me: *mut AnyObject, cmd: Sel, frame: CGRect, config: &WKWebViewConfiguration) -> *mut AnyObject {
    if let Some(mtm) = MainThreadMarker::new() {
        let pages = config.userContentController();
        let world = WKContentWorld::worldWithName(ns_string!("haven-guard"), mtm);
        // one controller can serve several views; a second handler with the same name would throw
        pages.removeScriptMessageHandlerForName_contentWorld(ns_string!("guard"), &world);
        let guard: Retained<Guard> = msg_send![Guard::alloc(mtm), init];
        pages.addScriptMessageHandler_contentWorld_name(ProtocolObject::from_ref(&*guard), &world, ns_string!("guard"));
        let script = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
            mtm.alloc(), &NSString::from_str(include_str!("../../ui/guard.js")), WKUserScriptInjectionTime::AtDocumentStart, true, &world);
        pages.addUserScript(&script);
    }
    (OLD_INIT.get().unwrap())(me, cmd, frame, config)
}

extern "C" fn start() {
    unsafe { crate::chromium::_dyld_register_func_for_add_image(crate::chromium::image_loaded) }
    unsafe {
        let Some(class) = AnyClass::get(c"WKWebView") else { return };
        if let Some(m) = class.instance_method(sel!(setNavigationDelegate:)) {
            let _ = OLD_SET.set(std::mem::transmute::<Imp, SetDelegate>(m.implementation()));
            m.set_implementation(std::mem::transmute::<SetDelegate, Imp>(set_delegate));
        }
        if let Some(m) = class.instance_method(sel!(initWithFrame:configuration:)) {
            let _ = OLD_INIT.set(std::mem::transmute::<Imp, Init>(m.implementation()));
            m.set_implementation(std::mem::transmute::<Init, Imp>(init));
        }
    }
}

#[used]
#[link_section = "__DATA,__mod_init_func"]
static START: extern "C" fn() = start;
