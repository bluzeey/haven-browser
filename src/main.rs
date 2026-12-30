//! Haven: a small, fast browser on the Mac's own web engine, with a work safe filter built in.
mod blocker;
#[cfg(feature = "selftest")]
mod selftest;
mod store;

use blocker::{Reason, Verdict};
use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::*;
use objc2_foundation::*;
use objc2_web_kit::*;
use std::cell::RefCell;
use std::path::PathBuf;
use store::{Store, esc};

const BAR: f64 = 84.0;
const START: &str = "haven:start";

struct Tab {
    id: u64,
    web: Retained<WKWebView>,
    title: String,
    url: String,
    seen: String,
    /// Our own page (start, blocked, error) is showing for this address.
    own: Option<String>,
}

#[derive(Default)]
struct State {
    window: Option<Retained<NSWindow>>,
    bar: Option<Retained<WKWebView>>,
    pages: Option<Retained<WKUserContentController>>,
    tabs: Vec<Tab>,
    current: u64,
    next: u64,
    closed: Vec<String>,
    pushed: String,
    msg: String,
    msg_until: u64,
    ticks: u64,
    ready: bool,
    waiting: Vec<String>,
    store: Store,
    downloads: Vec<(Retained<WKDownload>, String)>,
}

pub struct Ivars {
    s: RefCell<State>,
}

define_class!(
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "HavenApp"]
    #[ivars = Ivars]
    pub struct App;

    unsafe impl NSObjectProtocol for App {}

    unsafe impl NSApplicationDelegate for App {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn launched(&self, _n: &NSNotification) { self.start(); }

        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn quit_on_close(&self, _a: &NSApplication) -> bool { true }

        #[unsafe(method(applicationWillTerminate:))]
        fn ending(&self, _n: &NSNotification) { self.save(); }

        #[unsafe(method(application:openURLs:))]
        fn open_urls(&self, _a: &NSApplication, urls: &NSArray<NSURL>) {
            for u in urls.iter() {
                if let Some(s) = u.absoluteString() {
                    let s = s.to_string();
                    if self.ivars().s.borrow().ready { self.new_tab(&s, true); } else { self.ivars().s.borrow_mut().waiting.push(s); }
                }
            }
        }
    }

    unsafe impl WKScriptMessageHandler for App {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn message(&self, _c: &WKUserContentController, m: &WKScriptMessage) {
            let Ok(body) = unsafe { m.body() }.downcast::<NSString>() else { return };
            let (name, body) = (unsafe { m.name() }.to_string(), body.to_string());
            if name == "bar" {
                self.command(&body);
            } else if name == "guard" {
                if let Some(web) = unsafe { m.webView() } { self.block_page(&web, &body); }
            }
        }
    }

    unsafe impl WKNavigationDelegate for App {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide(&self, web: &WKWebView, action: &WKNavigationAction, done: &DynBlock<dyn Fn(WKNavigationActionPolicy)>) {
            let url = unsafe { action.request() }.URL().and_then(|u| u.absoluteString()).map(|s| s.to_string()).unwrap_or_default();
            if self.is_bar(web) {
                done.call((if url == "about:blank" { WKNavigationActionPolicy::Allow } else { WKNavigationActionPolicy::Cancel },));
                return;
            }
            let frame = unsafe { action.targetFrame() };
            let main = frame.as_ref().is_none_or(|f| unsafe { f.isMainFrame() });
            if main && outside(&url) {
                done.call((WKNavigationActionPolicy::Cancel,));
                if let Some(u) = NSURL::URLWithString(&NSString::from_str(&url)) { NSWorkspace::sharedWorkspace().openURL(&u); }
                return;
            }
            match blocker::check(&url, main) {
                Verdict::Block(why) => {
                    done.call((WKNavigationActionPolicy::Cancel,));
                    if main && frame.is_some() { self.block_page(web, why.text()); }
                    else if main { self.say(why.text()); }
                }
                Verdict::Rewrite(to) => {
                    done.call((WKNavigationActionPolicy::Cancel,));
                    load(web, &to);
                }
                Verdict::Allow => {
                    let link = unsafe { action.navigationType() } == WKNavigationType::LinkActivated;
                    let cmd = unsafe { action.modifierFlags() }.contains(NSEventModifierFlags::Command);
                    if main && link && (cmd || unsafe { action.buttonNumber() } == 4) {
                        done.call((WKNavigationActionPolicy::Cancel,));
                        self.new_tab(&url, false);
                    } else if unsafe { action.shouldPerformDownload() } {
                        done.call((WKNavigationActionPolicy::Download,));
                    } else {
                        done.call((WKNavigationActionPolicy::Allow,));
                    }
                }
            }
        }

        #[unsafe(method(webView:decidePolicyForNavigationResponse:decisionHandler:))]
        fn decide_response(&self, _w: &WKWebView, r: &WKNavigationResponse, done: &DynBlock<dyn Fn(WKNavigationResponsePolicy)>) {
            let response = unsafe { r.response() };
            let attached = response.downcast_ref::<NSHTTPURLResponse>()
                .and_then(|h| h.valueForHTTPHeaderField(ns_string!("Content-Disposition")))
                .is_some_and(|v| v.to_string().to_lowercase().starts_with("attachment"));
            let policy = if attached || !unsafe { r.canShowMIMEType() } { WKNavigationResponsePolicy::Download } else { WKNavigationResponsePolicy::Allow };
            done.call((policy,));
        }

        #[unsafe(method(webView:navigationAction:didBecomeDownload:))]
        fn action_download(&self, _w: &WKWebView, _a: &WKNavigationAction, d: &WKDownload) { unsafe { d.setDelegate(Some(ProtocolObject::from_ref(self))) } }

        #[unsafe(method(webView:navigationResponse:didBecomeDownload:))]
        fn response_download(&self, _w: &WKWebView, _r: &WKNavigationResponse, d: &WKDownload) { unsafe { d.setDelegate(Some(ProtocolObject::from_ref(self))) } }

        #[unsafe(method(webView:didCommitNavigation:))]
        fn committed(&self, web: &WKWebView, _n: Option<&WKNavigation>) {
            let url = address(web);
            if url.starts_with("http") {
                let mut s = self.ivars().s.borrow_mut();
                if let Some(t) = s.tabs.iter_mut().find(|t| same(&t.web, web)) { t.own = None; }
                s.store.visited(&url);
            }
        }

        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn failed(&self, web: &WKWebView, _n: Option<&WKNavigation>, e: &NSError) {
            // -999: replaced by another page. 102: we stopped it ourselves or it became a download.
            if matches!(e.code(), -999 | 102) || self.is_bar(web) { return; }
            let url = e.userInfo().objectForKey(ns_string!("NSErrorFailingURLStringKey")).and_then(|o| o.downcast::<NSString>().ok()).map(|s| s.to_string()).unwrap_or_default();
            let text = e.localizedDescription().to_string();
            store::health("failed", &format!("{} {} {text}", host(&url).unwrap_or_default(), e.code()));
            self.own_page(web, &url, &page("This page didn't load", &text, &format!("<a class=go href=\"{}\">Try again</a>", esc(&url))));
        }

        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        fn crashed(&self, web: &WKWebView) {
            store::health("crashed", &host(&address(web)).unwrap_or_default());
            unsafe { web.reload() };
        }
    }

    unsafe impl WKUIDelegate for App {
        #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        fn popup(&self, _w: &WKWebView, config: &WKWebViewConfiguration, _a: &WKNavigationAction, _f: &WKWindowFeatures) -> Option<Retained<WKWebView>> {
            Some(self.add_tab(config, true))
        }

        #[unsafe(method(webViewDidClose:))]
        fn closed(&self, web: &WKWebView) {
            let id = self.ivars().s.borrow().tabs.iter().find(|t| same(&t.web, web)).map(|t| t.id);
            if let Some(id) = id { self.close(id); }
        }

        #[unsafe(method(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn alert(&self, _w: &WKWebView, text: &NSString, f: &WKFrameInfo, done: &DynBlock<dyn Fn()>) {
            self.ask(f, text, false, None);
            done.call(());
        }

        #[unsafe(method(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn confirm(&self, _w: &WKWebView, text: &NSString, f: &WKFrameInfo, done: &DynBlock<dyn Fn(Bool)>) {
            let ok = self.ask(f, text, true, None).is_some();
            done.call((Bool::new(ok),));
        }

        #[unsafe(method(webView:runJavaScriptTextInputPanelWithPrompt:defaultText:initiatedByFrame:completionHandler:))]
        fn prompt(&self, _w: &WKWebView, text: &NSString, start: Option<&NSString>, f: &WKFrameInfo, done: &DynBlock<dyn Fn(*mut NSString)>) {
            let answer = self.ask(f, text, true, Some(start.map(|s| s.to_string()).unwrap_or_default()));
            match answer {
                Some(a) => { let a = NSString::from_str(&a); done.call((Retained::as_ptr(&a) as *mut _,)) }
                None => done.call((std::ptr::null_mut(),)),
            }
        }

        #[unsafe(method(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:))]
        fn media(&self, _w: &WKWebView, _o: &WKSecurityOrigin, _f: &WKFrameInfo, _t: WKMediaCaptureType, done: &DynBlock<dyn Fn(WKPermissionDecision)>) {
            done.call((WKPermissionDecision::Prompt,));
        }

        #[unsafe(method(webView:runOpenPanelWithParameters:initiatedByFrame:completionHandler:))]
        fn upload(&self, _w: &WKWebView, p: &WKOpenPanelParameters, _f: &WKFrameInfo, done: &DynBlock<dyn Fn(*mut NSArray<NSURL>)>) {
            let panel = NSOpenPanel::openPanel(self.mtm());
            panel.setAllowsMultipleSelection(unsafe { p.allowsMultipleSelection() });
            panel.setCanChooseDirectories(unsafe { p.allowsDirectories() });
            if panel.runModal() == NSModalResponseOK {
                let urls = panel.URLs();
                done.call((Retained::as_ptr(&urls) as *mut _,));
            } else {
                done.call((std::ptr::null_mut(),));
            }
        }
    }

    unsafe impl WKDownloadDelegate for App {
        #[unsafe(method(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:))]
        fn destination(&self, d: &WKDownload, r: &NSURLResponse, name: &NSString, done: &DynBlock<dyn Fn(*mut NSURL)>) {
            let from = r.URL().and_then(|u| u.absoluteString()).map(|s| s.to_string()).unwrap_or_default();
            if !from.starts_with("blob:") && !from.starts_with("data:") {
                if let Verdict::Block(why) = blocker::check(&from, true) {
                    self.say(why.text());
                    done.call((std::ptr::null_mut(),));
                    return;
                }
            }
            let path = free_path(&name.to_string());
            let short = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            self.say(&format!("Downloading {short}"));
            self.ivars().s.borrow_mut().downloads.push((unsafe { Retained::retain(d as *const _ as *mut WKDownload) }.unwrap(), short));
            let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
            done.call((Retained::as_ptr(&url) as *mut _,));
        }

        #[unsafe(method(downloadDidFinish:))]
        fn downloaded(&self, d: &WKDownload) { self.download_over(d, "Saved to Downloads:"); }

        #[unsafe(method(download:didFailWithError:resumeData:))]
        fn download_failed(&self, d: &WKDownload, _e: &NSError, _r: Option<&NSData>) { self.download_over(d, "Download failed:"); }
    }

    impl App {
        #[unsafe(method(tick:))]
        fn tick_action(&self, _t: Option<&AnyObject>) { self.tick(); }
        #[unsafe(method(menuCommand:))]
        fn menu_command(&self, item: &NSMenuItem) {
            if let Some(o) = item.representedObject() {
                if let Ok(s) = o.downcast::<NSString>() { self.command(&serde_json::json!({"cmd": s.to_string(), "v": ""}).to_string()); }
            }
        }
    }
);

fn same(a: &WKWebView, b: &WKWebView) -> bool { std::ptr::eq(a, b) }

fn address(web: &WKWebView) -> String {
    unsafe { web.URL() }.and_then(|u| u.absoluteString()).map(|s| s.to_string()).unwrap_or_default()
}

/// Links that belong to other apps. Browsers are not on this list on purpose.
fn outside(url: &str) -> bool {
    let scheme = url.split(':').next().unwrap_or("").to_lowercase();
    ["mailto", "tel", "facetime", "zoommtg", "zoomus", "slack", "vscode", "cursor", "claude", "whatsapp", "tg", "figma", "msteams", "spotify", "discord", "obsidian"].contains(&scheme.as_str())
}

fn load(web: &WKWebView, url: &str) {
    if let Some(u) = NSURL::URLWithString(&NSString::from_str(url)) {
        unsafe { web.loadRequest(&NSURLRequest::requestWithURL(&u)) };
    }
}

fn free_path(name: &str) -> PathBuf {
    let clean: String = name.chars().map(|c| if c == '/' || c == ':' { '_' } else { c }).collect();
    let clean = clean.trim_start_matches('.');
    let dir = store::home().join("Downloads");
    let (stem, ext) = clean.rsplit_once('.').map(|(a, b)| (a.to_string(), format!(".{b}"))).unwrap_or((clean.to_string(), String::new()));
    let mut p = dir.join(if clean.is_empty() { "download" } else { clean });
    let mut n = 2;
    while p.exists() { p = dir.join(format!("{stem} {n}{ext}")); n += 1; }
    p
}

fn page(title: &str, text: &str, more: &str) -> String {
    format!("<!doctype html><meta charset=utf-8><title>{t}</title><style>{css}.go{{background:var(--accent);color:var(--bg);padding:9px 18px;border-radius:10px;font-weight:600}}</style><h1>{t}</h1><p>{p}</p>{more}",
        t = esc(title), css = include_str!("../ui/page.css"), p = esc(text))
}

impl App {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars { s: RefCell::new(State::default()) });
        unsafe { msg_send![super(this), init] }
    }

    fn is_bar(&self, web: &WKWebView) -> bool { self.ivars().s.borrow().bar.as_ref().is_some_and(|b| same(b, web)) }

    fn start(&self) {
        store::health("started", env!("CARGO_PKG_VERSION"));
        let mtm = self.mtm();
        let app = NSApplication::sharedApplication(mtm);
        self.menus(&app);
        let rect = NSRect::new(NSPoint::new(120.0, 120.0), NSSize::new(1320.0, 860.0));
        let style = NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::Miniaturizable | NSWindowStyleMask::Resizable | NSWindowStyleMask::FullSizeContentView;
        let window = unsafe { NSWindow::initWithContentRect_styleMask_backing_defer(NSWindow::alloc(mtm), rect, style, NSBackingStoreType::Buffered, false) };
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitlebarAppearsTransparent(true);
        window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
        window.setTitle(ns_string!("Haven"));
        window.setContentMinSize(NSSize::new(560.0, 380.0));
        window.setFrameAutosaveName(ns_string!("HavenWindow"));

        // Toolbar: its own web view, with its own message channel that pages can't reach
        let config = unsafe { WKWebViewConfiguration::new(mtm) };
        let ucc = unsafe { WKUserContentController::new(mtm) };
        unsafe {
            ucc.addScriptMessageHandler_name(ProtocolObject::from_ref(self), ns_string!("bar"));
            config.setUserContentController(&ucc);
        }
        let size = window.contentView().unwrap().frame().size;
        let bar = unsafe { WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), NSRect::new(NSPoint::new(0.0, size.height - BAR), NSSize::new(size.width, BAR)), &config) };
        bar.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewMinYMargin);
        unsafe {
            bar.setNavigationDelegate(Some(ProtocolObject::from_ref(self)));
            window.contentView().unwrap().addSubview(&bar);
        }

        // Pages: the guard script runs in every page, in a world of its own
        let pages = unsafe { WKUserContentController::new(mtm) };
        let world = unsafe { WKContentWorld::worldWithName(ns_string!("haven-guard"), mtm) };
        unsafe {
            pages.addScriptMessageHandler_contentWorld_name(ProtocolObject::from_ref(self), &world, ns_string!("guard"));
            let script = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(WKUserScript::alloc(mtm),
                &NSString::from_str(include_str!("../ui/guard.js")), WKUserScriptInjectionTime::AtDocumentStart, true, &world);
            pages.addUserScript(&script);
        }
        self.ad_rules(&pages);
        {
            let mut s = self.ivars().s.borrow_mut();
            s.window = Some(window.clone());
            s.bar = Some(bar.clone());
            s.pages = Some(pages);
            s.store = Store::open();
        }
        unsafe { bar.loadHTMLString_baseURL(&NSString::from_str(include_str!("../ui/bar.html")), None) };
        window.makeKeyAndOrderFront(None);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);

        let (mut open, waiting) = {
            let mut s = self.ivars().s.borrow_mut();
            s.ready = true;
            (s.store.session.clone(), std::mem::take(&mut s.waiting))
        };
        open.extend(waiting);
        #[cfg(feature = "selftest")]
        open.clear();
        if open.is_empty() { open.push(START.into()); }
        for u in &open { self.new_tab(u, false); }
        let last = self.ivars().s.borrow().tabs.last().map(|t| t.id).unwrap();
        self.select(last);
        unsafe { NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(0.2, self, sel!(tick:), None, true) };
    }

    /// Ads and trackers: Brave's converter made these rules from EasyList; WebKit compiles them once and keeps them.
    fn ad_rules(&self, pages: &Retained<WKUserContentController>) {
        const ID: &str = concat!("ads-", env!("HAVEN_ADS_ID"));
        let Some(store) = (unsafe { WKContentRuleListStore::defaultStore(self.mtm()) }) else { return };
        let (pages, store2) = (pages.clone(), store.clone());
        let found = RcBlock::new(move |list: *mut WKContentRuleList, _e: *mut NSError| {
            if let Some(list) = unsafe { Retained::retain(list) } { unsafe { pages.addContentRuleList(&list) }; return; }
            let pages = pages.clone();
            let made = RcBlock::new(move |list: *mut WKContentRuleList, e: *mut NSError| {
                if let Some(list) = unsafe { Retained::retain(list) } { unsafe { pages.addContentRuleList(&list) } }
                else if let Some(e) = unsafe { e.as_ref() } { eprintln!("ad rules: {}", e.localizedDescription()) }
            });
            unsafe { store2.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(Some(&NSString::from_str(ID)), Some(&NSString::from_str(include_str!("../data/ads.json"))), Some(&made)) };
        });
        unsafe { store.lookUpContentRuleListForIdentifier_completionHandler(Some(&NSString::from_str(ID)), Some(&found)) };
    }

    fn config(&self) -> Retained<WKWebViewConfiguration> {
        let c = unsafe { WKWebViewConfiguration::new(self.mtm()) };
        let pages = self.ivars().s.borrow().pages.clone().unwrap();
        unsafe {
            c.setUserContentController(&pages);
            // Names this browser, with the usual Safari label that sites need to send their full pages
            c.setApplicationNameForUserAgent(Some(ns_string!("Version/26.1 Haven/0.1 Safari/605.1.15")));
            c.preferences().setElementFullscreenEnabled(true);
            c.preferences().setFraudulentWebsiteWarningEnabled(true);
        }
        c
    }

    fn add_tab(&self, config: &WKWebViewConfiguration, select: bool) -> Retained<WKWebView> {
        let view = self.ivars().s.borrow().window.clone().unwrap().contentView().unwrap();
        let size = view.frame().size;
        let web = unsafe { WKWebView::initWithFrame_configuration(WKWebView::alloc(self.mtm()), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(size.width, size.height - BAR)), config) };
        web.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable);
        unsafe {
            web.setNavigationDelegate(Some(ProtocolObject::from_ref(self)));
            web.setUIDelegate(Some(ProtocolObject::from_ref(self)));
            web.setAllowsBackForwardNavigationGestures(true);
            web.setAllowsMagnification(true);
        }
        web.setHidden(true);
        view.addSubview(&web);
        let id = {
            let mut s = self.ivars().s.borrow_mut();
            s.next += 1;
            let id = s.next;
            let at = s.tabs.iter().position(|t| t.id == s.current).map_or(s.tabs.len(), |i| i + 1);
            s.tabs.insert(at, Tab { id, web: web.clone(), title: String::new(), url: String::new(), seen: String::new(), own: None });
            id
        };
        if select { self.select(id); }
        web
    }

    fn new_tab(&self, url: &str, select: bool) {
        let web = self.add_tab(&self.config(), select);
        self.go(&web, url);
    }

    fn go(&self, web: &WKWebView, url: &str) {
        if url == START || url.is_empty() {
            let html = self.ivars().s.borrow().store.start_page(include_str!("../ui/page.css"));
            self.own_page(web, "", &html);
        } else {
            match blocker::check(url, true) {
                Verdict::Block(why) => self.block_page(web, why.text()),
                Verdict::Rewrite(to) => load(web, &to),
                Verdict::Allow => load(web, url),
            }
        }
    }

    fn own_page(&self, web: &WKWebView, shown: &str, html: &str) {
        if let Some(t) = self.ivars().s.borrow_mut().tabs.iter_mut().find(|t| same(&t.web, web)) { t.own = Some(shown.into()); }
        unsafe { web.loadHTMLString_baseURL(&NSString::from_str(html), None) };
    }

    fn block_page(&self, web: &WKWebView, why: &str) {
        store::health("blocked", why);
        self.own_page(web, "", &page("Not here", why, ""));
    }

    fn select(&self, id: u64) {
        let (window, tabs) = {
            let mut s = self.ivars().s.borrow_mut();
            if !s.tabs.iter().any(|t| t.id == id) { return; }
            s.current = id;
            (s.window.clone().unwrap(), s.tabs.iter().map(|t| (t.id, t.web.clone())).collect::<Vec<_>>())
        };
        for (i, web) in &tabs { web.setHidden(*i != id); }
        if let Some((_, web)) = tabs.iter().find(|t| t.0 == id) { window.makeFirstResponder(Some(web)); }
        self.push();
    }

    fn close(&self, id: u64) {
        let (web, next) = {
            let mut s = self.ivars().s.borrow_mut();
            let Some(i) = s.tabs.iter().position(|t| t.id == id) else { return };
            let t = s.tabs.remove(i);
            if t.url.starts_with("http") { s.closed.push(t.url); }
            let next = (s.current == id).then(|| s.tabs.get(i).or(s.tabs.last()).map(|t| t.id));
            (t.web, next)
        };
        unsafe {
            web.stopLoading();
            web.setNavigationDelegate(None);
            web.setUIDelegate(None);
            // Ends sound and video at once
            web.loadHTMLString_baseURL(ns_string!(""), None);
        }
        web.removeFromSuperview();
        match next {
            Some(Some(n)) => self.select(n),
            Some(None) => { self.new_tab(START, true); self.focus_address(); }
            None => self.push(),
        }
        self.save();
    }

    fn current(&self) -> Option<Retained<WKWebView>> {
        let s = self.ivars().s.borrow();
        s.tabs.iter().find(|t| t.id == s.current).map(|t| t.web.clone())
    }

    fn js_bar(&self, js: &str) {
        let bar = self.ivars().s.borrow().bar.clone();
        if let Some(b) = bar { unsafe { b.evaluateJavaScript_completionHandler(&NSString::from_str(js), None) } }
    }

    fn focus_address(&self) {
        let s = self.ivars().s.borrow();
        let (w, b) = (s.window.clone().unwrap(), s.bar.clone().unwrap());
        drop(s);
        w.makeFirstResponder(Some(&b));
        self.js_bar("focusUrl()");
    }

    fn find(&self, text: &str, back: bool) {
        let Some(web) = self.current() else { return };
        let config = unsafe { WKFindConfiguration::new(self.mtm()) };
        unsafe { config.setBackwards(back) };
        let this = self.retain_self();
        let done = RcBlock::new(move |r: std::ptr::NonNull<WKFindResult>| {
            if !unsafe { r.as_ref().matchFound() } { this.say("Not found on this page"); }
        });
        unsafe { web.findString_withConfiguration_completionHandler(&NSString::from_str(text), Some(&config), &done) };
    }

    fn retain_self(&self) -> Retained<Self> { unsafe { Retained::retain(self as *const Self as *mut Self) }.unwrap() }

    fn command(&self, body: &str) {
        let Ok(j) = serde_json::from_str::<serde_json::Value>(body) else { return };
        let (cmd, v) = (j["cmd"].as_str().unwrap_or(""), j["v"].as_str().unwrap_or(""));
        let id = v.parse::<u64>().unwrap_or(0);
        let web = self.current();
        let web = web.as_deref();
        match cmd {
            "ready" => { self.ivars().s.borrow_mut().pushed.clear(); self.push(); }
            "new" => { self.new_tab(START, true); self.focus_address(); }
            "select" => self.select(id),
            "close" => { let n = if v.is_empty() { self.ivars().s.borrow().current } else { id }; self.close(n) }
            "reopen" => { let u = self.ivars().s.borrow_mut().closed.pop(); if let Some(u) = u { self.new_tab(&u, true) } }
            "next" | "prev" => {
                let n = { let s = self.ivars().s.borrow(); let len = s.tabs.len(); let i = s.tabs.iter().position(|t| t.id == s.current).unwrap_or(0);
                    s.tabs[if cmd == "next" { (i + 1) % len } else { (i + len - 1) % len }].id };
                self.select(n)
            }
            "go" if !v.trim().is_empty() => if let Some(w) = web { self.go(w, &blocker::typed(v)); self.page_focus(); },
            "back" => if let Some(w) = web { unsafe { w.goBack() }; },
            "fwd" => if let Some(w) = web { unsafe { w.goForward() }; },
            "reload" => if let Some(w) = web {
                let own = self.ivars().s.borrow().tabs.iter().find(|t| same(&t.web, w)).and_then(|t| t.own.clone());
                match own { Some(u) if u.is_empty() => {} Some(u) => self.go(w, &u), None => { unsafe { w.reload() }; } }
            },
            "address" => self.focus_address(),
            "page" => self.page_focus(),
            "openfind" => { let s = self.ivars().s.borrow(); let (w, b) = (s.window.clone().unwrap(), s.bar.clone().unwrap()); drop(s); w.makeFirstResponder(Some(&b)); self.js_bar("openFind()"); }
            "find" | "findup" => self.find(v, cmd == "findup"),
            "mark" => if let Some(w) = web {
                let title = unsafe { w.title() }.map(|t| t.to_string()).unwrap_or_default();
                let url = address(w);
                if url.starts_with("http") { let text = self.ivars().s.borrow_mut().store.mark(&url, &title); self.say(text); }
            },
            "bigger" | "smaller" | "actual" => if let Some(w) = web {
                let z = unsafe { w.pageZoom() };
                unsafe { w.setPageZoom(match cmd { "bigger" => (z * 1.1).min(4.0), "smaller" => (z / 1.1).max(0.3), _ => 1.0 }) };
            },
            "drag" => {
                let w = self.ivars().s.borrow().window.clone().unwrap();
                if let Some(e) = NSApplication::sharedApplication(self.mtm()).currentEvent() {
                    if matches!(e.r#type(), NSEventType::LeftMouseDown | NSEventType::LeftMouseDragged) { w.performWindowDragWithEvent(&e); }
                }
            }
            "zoom" => { let w = self.ivars().s.borrow().window.clone().unwrap(); w.performZoom(None) }
            _ => {}
        }
    }

    fn page_focus(&self) {
        let w = self.ivars().s.borrow().window.clone().unwrap();
        if let Some(web) = self.current() { w.makeFirstResponder(Some(&web)); }
    }

    fn say(&self, text: &str) {
        { let mut s = self.ivars().s.borrow_mut(); s.msg = text.into(); s.msg_until = s.ticks + 30; }
        self.push();
    }

    fn download_over(&self, d: &WKDownload, text: &str) {
        let name = {
            let mut s = self.ivars().s.borrow_mut();
            s.downloads.iter().position(|(x, _)| std::ptr::eq(&**x, d)).map(|i| s.downloads.remove(i).1)
        };
        if text.contains("failed") { store::health("download failed", ""); }
        if let Some(n) = name { self.say(&format!("{text} {n}")); }
    }

    /// Five times a second: follow address changes that pages make without loading, and refresh the toolbar.
    fn tick(&self) {
        let tabs: Vec<_> = { let mut s = self.ivars().s.borrow_mut(); s.ticks += 1; if s.msg_until == s.ticks { s.msg.clear(); }
            s.tabs.iter().map(|t| (t.id, t.web.clone(), t.seen.clone(), t.own.clone())).collect() };
        let mut changed = false;
        for (id, web, seen, own) in tabs {
            let url = address(&web);
            let title = unsafe { web.title() }.map(|t| t.to_string()).unwrap_or_default();
            if url != seen {
                changed = true;
                if url.starts_with("http") {
                    if let Verdict::Block(why) = blocker::check(&url, true) { self.block_page(&web, why.text()); }
                }
            }
            let mut s = self.ivars().s.borrow_mut();
            if let Some(t) = s.tabs.iter_mut().find(|t| t.id == id) {
                t.seen = url.clone();
                t.url = own.unwrap_or(if url.starts_with("http") { url } else { String::new() });
                t.title = if title.is_empty() { host(&t.url).unwrap_or("New tab".into()) } else { title };
            }
        }
        if changed { self.save(); }
        self.push();
        #[cfg(feature = "selftest")]
        selftest::step(self);
    }

    fn push(&self) {
        let Some(web) = self.current() else { return };
        let json = {
            let mut s = self.ivars().s.borrow_mut();
            let full = s.window.as_ref().is_some_and(|w| w.styleMask().contains(NSWindowStyleMask::FullScreen));
            let cur = s.tabs.iter().find(|t| t.id == s.current).map(|t| t.url.clone()).unwrap_or_default();
            let tabs: Vec<_> = s.tabs.iter().map(|t| serde_json::json!({"id": t.id, "title": t.title, "host": host(&t.url), "loading": unsafe { t.web.isLoading() }})).collect();
            let j = serde_json::json!({"tabs": tabs, "cur": s.current, "url": cur, "back": unsafe { web.canGoBack() }, "fwd": unsafe { web.canGoForward() },
                "progress": if unsafe { web.isLoading() } { unsafe { web.estimatedProgress() } } else { 1.0 }, "msg": s.msg, "marked": s.store.marked(&cur), "hosts": s.store.hosts, "full": full}).to_string();
            if j == s.pushed { return; }
            s.pushed = j.clone();
            j
        };
        self.js_bar(&format!("window.render&&render({json})"));
    }

    fn save(&self) {
        let mut s = self.ivars().s.borrow_mut();
        s.store.session = s.tabs.iter().filter(|t| t.url.starts_with("http")).map(|t| t.url.clone()).collect();
        s.store.save();
    }

    /// Alert, question or text prompt from a page. None means cancelled.
    fn ask(&self, frame: &WKFrameInfo, text: &NSString, cancel: bool, input: Option<String>) -> Option<String> {
        let mtm = self.mtm();
        let a = NSAlert::new(mtm);
        let host = unsafe { frame.securityOrigin().host() }.to_string();
        a.setMessageText(&NSString::from_str(&if host.is_empty() { "This page says".into() } else { format!("{host} says") }));
        a.setInformativeText(text);
        a.addButtonWithTitle(ns_string!("OK"));
        if cancel { a.addButtonWithTitle(ns_string!("Cancel")); }
        let field = input.map(|t| {
            let f = NSTextField::textFieldWithString(&NSString::from_str(&t), mtm);
            f.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(280.0, 24.0)));
            a.setAccessoryView(Some(&f));
            f
        });
        (a.runModal() == NSAlertFirstButtonReturn).then(|| field.map(|f| f.stringValue().to_string()).unwrap_or_default())
    }

    fn menus(&self, app: &NSApplication) {
        let mtm = self.mtm();
        let main = NSMenu::new(mtm);
        let cmd = NSEventModifierFlags::Command;
        let shift = cmd | NSEventModifierFlags::Shift;
        let menu = |title: &str| {
            let holder = NSMenuItem::new(mtm);
            let m = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(title));
            holder.setSubmenu(Some(&m));
            main.addItem(&holder);
            m
        };
        let system = |m: &NSMenu, title: &str, action: Sel, key: &str, mods: NSEventModifierFlags| {
            let i = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &NSString::from_str(title), Some(action), &NSString::from_str(key)) };
            i.setKeyEquivalentModifierMask(mods);
            m.addItem(&i);
        };
        let ours = |m: &NSMenu, title: &str, command: &str, key: &str, mods: NSEventModifierFlags| {
            let i = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &NSString::from_str(title), Some(sel!(menuCommand:)), &NSString::from_str(key)) };
            i.setKeyEquivalentModifierMask(mods);
            unsafe { i.setTarget(Some(self)); i.setRepresentedObject(Some(&NSString::from_str(command))); }
            m.addItem(&i);
        };
        let m = menu("Haven");
        system(&m, "About Haven", sel!(orderFrontStandardAboutPanel:), "", cmd);
        system(&m, "Hide Haven", sel!(hide:), "h", cmd);
        system(&m, "Quit Haven", sel!(terminate:), "q", cmd);
        let m = menu("File");
        ours(&m, "New Tab", "new", "t", cmd);
        ours(&m, "Close Tab", "close", "w", cmd);
        ours(&m, "Reopen Closed Tab", "reopen", "t", shift);
        ours(&m, "Open Address", "address", "l", cmd);
        let m = menu("Edit");
        system(&m, "Undo", sel!(undo:), "z", cmd);
        system(&m, "Redo", sel!(redo:), "z", shift);
        system(&m, "Cut", sel!(cut:), "x", cmd);
        system(&m, "Copy", sel!(copy:), "c", cmd);
        system(&m, "Paste", sel!(paste:), "v", cmd);
        system(&m, "Paste and Match Style", sel!(pasteAsPlainText:), "v", shift);
        system(&m, "Select All", sel!(selectAll:), "a", cmd);
        ours(&m, "Find on This Page", "openfind", "f", cmd);
        let m = menu("View");
        ours(&m, "Reload", "reload", "r", cmd);
        ours(&m, "Zoom In", "bigger", "=", cmd);
        ours(&m, "Zoom Out", "smaller", "-", cmd);
        ours(&m, "Actual Size", "actual", "0", cmd);
        system(&m, "Full Screen", sel!(toggleFullScreen:), "f", cmd | NSEventModifierFlags::Control);
        let m = menu("Go");
        ours(&m, "Back", "back", "[", cmd);
        ours(&m, "Forward", "fwd", "]", cmd);
        ours(&m, "Bookmark This Page", "mark", "d", cmd);
        ours(&m, "Next Tab", "next", "\t", NSEventModifierFlags::Control);
        ours(&m, "Previous Tab", "prev", "\t", NSEventModifierFlags::Control | NSEventModifierFlags::Shift);
        let m = menu("Window");
        system(&m, "Minimize", sel!(performMiniaturize:), "m", cmd);
        app.setWindowsMenu(Some(&m));
        app.setMainMenu(Some(&main));
    }
}

fn host(url: &str) -> Option<String> { url::Url::parse(url).ok()?.host_str().map(String::from) }

fn main() {
    // Reason is only used through its text here
    let _ = Reason::Adult;
    let mtm = MainThreadMarker::new().unwrap();
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    let delegate = App::new(mtm);
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    app.run();
}
