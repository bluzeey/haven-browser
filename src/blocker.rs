//! Decides what may load. Everything here is compiled into the app: there is no setting that turns it off.
use percent_encoding::percent_decode_str;
use std::net::IpAddr;
use url::{Host, Url};

static ADULT: &[u8] = include_bytes!("../data/adult.bin");
static BYPASS: &[u8] = include_bytes!("../data/bypass.bin");

#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    Allow,
    Block(Reason),
    /// Load this address instead (SafeSearch forced on).
    Rewrite(String),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Reason {
    Adult,
    Search,
    Bypass,
    Engine,
    Address,
}

impl Reason {
    pub fn text(self) -> &'static str {
        match self {
            Reason::Adult => "This site is blocked.",
            Reason::Search => "This search is blocked.",
            Reason::Bypass => "Proxy sites and Tor are blocked, because they show other sites inside their own page.",
            Reason::Engine => "This search engine is blocked, because its safe search can't be locked. Use Google, Bing or DuckDuckGo.",
            Reason::Address => "This kind of address is blocked.",
        }
    }
}

fn hash(s: &str) -> u64 {
    let mut x: u64 = 0xcbf29ce484222325;
    for b in b"haven-v1:".iter().chain(s.as_bytes()) {
        x = (x ^ *b as u64).wrapping_mul(0x100000001b3);
    }
    x
}

fn in_list(list: &[u8], domain: &str) -> bool {
    let want = hash(domain);
    let (mut lo, mut hi) = (0usize, list.len() / 8);
    while lo < hi {
        let mid = (lo + hi) / 2;
        let v = u64::from_le_bytes(list[mid * 8..mid * 8 + 8].try_into().unwrap());
        match v.cmp(&want) {
            std::cmp::Ordering::Equal => return true,
            std::cmp::Ordering::Less => lo = mid + 1,
            std::cmp::Ordering::Greater => hi = mid,
        }
    }
    false
}

/// The host itself or any parent domain is on the list.
fn listed(list: &[u8], host: &str) -> bool {
    let mut h = host;
    loop {
        if in_list(list, h) {
            return true;
        }
        match h.split_once('.') {
            Some((_, rest)) if rest.contains('.') => h = rest,
            _ => return false,
        }
    }
}

const ADULT_TLDS: &[&str] = &["xxx", "porn", "adult", "sex", "sexy", "cam", "webcam"];

/// Found anywhere inside a word.
const STRONG: &[&str] = &[
    "porn", "xvideo", "xnxx", "hentai", "xhamster", "redtube", "brazzers", "onlyfans", "camgirl",
    "camwhore", "nsfw", "blowjob", "rule34", "gonewild", "chaturbate", "stripchat", "deepfake nude",
    "nudify", "undressai", "handjob", "creampie", "cumshot", "gangbang", "deepthroat", "bangbros",
    "fansly", "thothub", "fapello", "bhabhi sex", "desi sex",
];

/// Only as a whole word.
const WORDS: &[&str] = &[
    "sex", "sexy", "nude", "nudes", "naked", "milf", "milfs", "boobs", "tits", "pussy", "erotic", "erotica",
    "escort", "escorts", "fap", "fapping", "bdsm", "fetish", "stripper", "striptease", "topless", "horny",
    "masturbate", "masturbating", "orgasm", "dildo", "threesome", "incest", "playboy", "erome", "sexvideo", "sexvideos", "sexcam", "sexcams",
    "chudai", "chut", "desimms", "nangi", "bigass", "bigboobs",
];

/// Searching for help or for health and news facts stays open.
const HELP: &[&str] = &[
    "addiction", "addicted", "quit", "quitting", "stop", "stopping", "blocker", "block", "blocking", "recovery",
    "recover", "help", "therapy", "therapist", "education", "health", "trafficking", "offender", "assault",
    "abuse", "law", "laws", "ban", "banned", "ratio", "determination", "discrimination", "harassment",
];

fn words(text: &str) -> Vec<String> {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect()
}

fn has_strong(text: &str) -> bool {
    let t = text.to_lowercase();
    // "p-o-r-n" and "x_videos" read as one word; so do single letters with spaces between them
    let tight: String = t.chars().filter(|c| !matches!(c, '-' | '_' | '*' | '\'')).collect();
    let mut spelled = String::new();
    for w in t.split_whitespace() {
        if w.chars().count() == 1 { spelled.push_str(w) } else { spelled.push(' ') }
    }
    if STRONG.iter().any(|k| {
        let one = k.replace(' ', "");
        t.contains(k) || t.contains(&one) || tight.contains(&one) || spelled.contains(&one)
    }) {
        return true;
    }
    // xxx, but not the Roman numbers xxxi to xxxix
    words(&t).iter().any(|w| (w.starts_with("xxx") || w.ends_with("xxx")) && !w.chars().skip(3).all(|c| matches!(c, 'i' | 'v')) || w == "xxx")
}

/// Would this search bring up adult results?
pub fn adult_query(q: &str) -> bool {
    let w = words(q);
    if w.iter().any(|x| HELP.contains(&x.as_str())) {
        return false;
    }
    has_strong(q) || w.iter().any(|x| WORDS.contains(&x.as_str()))
}

fn host_words_adult(host: &str) -> bool {
    has_strong(host)
        || host.split(['.', '-']).any(|l| matches!(l, "sex" | "nude" | "nudes" | "milf" | "milfs" | "bdsm" | "fap" | "escorts" | "camgirls" | "sexcams"))
}

fn adult_host(host: &str) -> bool {
    let tld = host.rsplit('.').next().unwrap_or("");
    host.contains('.') && (ADULT_TLDS.contains(&tld) || listed(ADULT, host) || host_words_adult(host))
}

/// VPNs are fine to use. The block list lives in this app, so a VPN doesn't open anything here.
/// Web proxies and Tor stay blocked: they show other sites inside their own page or replace this browser.
fn vpn_site(host: &str) -> bool {
    const NAMED: &[&str] = &["mullvad.net", "surfshark.com", "windscribe.com", "tunnelbear.com", "tailscale.com", "wireguard.com", "privateinternetaccess.com",
        "proton.me", "cyberghost.com", "zerotier.com", "warp.plus", "one.one.one.one", "nordaccount.com", "hotspotshield.com", "ivpn.net", "hide.me", "tunnelblick.net"];
    let proxy = ["proxy", "unblock", "tor2web", "onion", "torproject", "mirror"].iter().any(|w| host.contains(w));
    !proxy && (host.contains("vpn") || NAMED.iter().any(|n| is_site(host, n)))
}

fn private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_loopback() || v.is_private() || v.is_link_local(),
        IpAddr::V6(v) => v.is_loopback() || (v.segments()[0] & 0xfe00) == 0xfc00 || (v.segments()[0] & 0xffc0) == 0xfe80,
    }
}

fn is_site(host: &str, base: &str) -> bool {
    host == base || host.strip_suffix(base).is_some_and(|p| p.ends_with('.'))
}

/// google.com, google.co.in and so on, only for the search hosts.
fn is_google(host: &str) -> bool {
    let h = host.strip_prefix("www.").or_else(|| host.strip_prefix("images.")).unwrap_or(host);
    h.strip_prefix("google.").is_some_and(|t| t.len() <= 6 && t.split('.').all(|p| p.len() <= 3))
}

const OPEN_ENGINES: &[&str] = &[
    "yandex.com", "yandex.ru", "ya.ru", "startpage.com", "qwant.com", "baidu.com", "searx.be", "mojeek.com", "swisscows.com",
    "search.brave.com", "search.yahoo.com", "images.search.yahoo.com", "ecosia.org", "metager.org", "dogpile.com",
    "gibiru.com", "search.aol.com", "ask.com", "you.com", "presearch.com", "kagi.com", "duckduckgogg42xjoc72x3sjasowoarfbgcmvfimaftt6twagswzczad.onion",
];

/// Forced safe search: returns the address with the right parameter, or None if it is already right.
fn force(url: &Url, key: &str, value: &str) -> Option<String> {
    let mut seen = 0;
    let mut right = true;
    for (k, v) in url.query_pairs() {
        if k == key {
            seen += 1;
            right &= v == value;
        }
    }
    if seen == 1 && right {
        return None;
    }
    let keep: Vec<(String, String)> =
        url.query_pairs().filter(|(k, _)| k != key).map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
    let mut u = url.clone();
    u.query_pairs_mut().clear().extend_pairs(keep).append_pair(key, value);
    Some(u.to_string())
}

/// Sites that carry other people's posts: here the community or tag name in the path counts too.
const SOCIAL: &[&str] = &["reddit.com", "x.com", "twitter.com", "tumblr.com", "t.me", "telegram.me", "pinterest.com", "instagram.com", "threads.net", "threads.com", "imgur.com", "discord.com", "patreon.com", "youtube.com", "medium.com", "quora.com"];

const QUERY_KEYS: &[&str] = &["q", "query", "search_query", "search", "keyword", "keywords", "k", "p", "term", "wd", "text"];

/// Addresses hidden inside other addresses: proxies, web archives, link wrappers.
fn hidden_adult(url: &Url) -> bool {
    let tail = &url[url::Position::BeforePath..];
    let mut text = tail.to_string();
    for _ in 0..3 {
        let next = percent_decode_str(&text).decode_utf8_lossy().into_owned();
        if next == text { break }
        text = next;
    }
    text.to_lowercase()
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '-'))
        .filter(|p| p.contains('.') && p.len() > 4 && p.len() < 200)
        .any(|p| {
            let p = p.trim_matches('.');
            // file names such as photo.sexy.jpg are not addresses; the list decides
            listed(ADULT, p)
        })
}

pub fn check(raw: &str, main_frame: bool) -> Verdict {
    use Verdict::*;
    if raw.is_empty() || raw == "about:blank" || raw == "about:srcdoc" {
        return Allow;
    }
    let Ok(url) = Url::parse(raw) else { return Block(Reason::Address) };
    match url.scheme() {
        "http" | "https" => {}
        "blob" | "data" if !main_frame => return Allow,
        "blob" => return check(url.path(), false),
        _ => return Block(Reason::Address),
    }
    let host = match url.host() {
        Some(Host::Domain(d)) => d.trim_end_matches('.').to_lowercase(),
        Some(Host::Ipv4(ip)) => return if private_ip(ip.into()) { Allow } else { Block(Reason::Address) },
        Some(Host::Ipv6(ip)) => return if private_ip(ip.into()) { Allow } else { Block(Reason::Address) },
        None => return Block(Reason::Address),
    };
    if host == "localhost" || host.ends_with(".localhost") {
        return Allow;
    }
    if adult_host(&host) {
        return Block(Reason::Adult);
    }
    if listed(BYPASS, &host) && !vpn_site(&host) {
        return Block(Reason::Bypass);
    }
    // Google Translate shows whole sites under its own name
    if let Some(inner) = host.strip_suffix(".translate.goog") {
        let real = inner.replace("--", "\u{1}").replace('-', ".").replace('\u{1}', "-");
        if adult_host(&real) {
            return Block(Reason::Adult);
        }
    }
    if !main_frame {
        return Allow;
    }
    if OPEN_ENGINES.iter().any(|e| is_site(&host, e)) {
        return Block(Reason::Engine);
    }
    if hidden_adult(&url) {
        return Block(Reason::Adult);
    }
    if url.query_pairs().any(|(k, v)| QUERY_KEYS.contains(&k.as_ref()) && adult_query(&v)) {
        return Block(Reason::Search);
    }
    if SOCIAL.iter().any(|s| is_site(&host, s)) {
        let path = percent_decode_str(url.path()).decode_utf8_lossy().into_owned();
        // only names (community, tag, account), not the long title of a post
        if path.split('/').filter(|p| p.len() <= 30).any(|p| has_strong(p) && !adult_free(p)) {
            return Block(Reason::Adult);
        }
    }
    let path = url.path();
    let fixed = if is_google(&host) && (path == "/search" || path == "/" || path.starts_with("/images") || path == "/imghp" || path == "/webhp" || path == "/videohp") {
        force(&url, "safe", "active")
    } else if is_site(&host, "bing.com") && !path.starts_with("/ck") && !path.starts_with("/fd") {
        force(&url, "adlt", "strict")
    } else if is_site(&host, "duckduckgo.com") && (path == "/" || path == "/html/" || path == "/lite/") {
        force(&url, "kp", "1")
    } else {
        None
    };
    fixed.map_or(Allow, Rewrite)
}

/// Communities about quitting stay open, for example r/pornfree.
fn adult_free(name: &str) -> bool {
    let n = name.to_lowercase();
    ["free", "addict", "quit", "recover", "nofap", "block"].iter().any(|k| n.contains(k))
}

/// What the address bar does with typed text.
pub fn typed(text: &str) -> String {
    let t = text.trim();
    if t.starts_with("http://") || t.starts_with("https://") {
        return t.into();
    }
    let first = t.split(['/', '?', '#']).next().unwrap_or("");
    let (name, port) = first.split_once(':').unwrap_or((first, ""));
    let port_ok = port.chars().all(|c| c.is_ascii_digit());
    if port_ok && !t.contains(' ') {
        if name == "localhost" || name.parse::<IpAddr>().is_ok() {
            return format!("http://{t}");
        }
        let tld = name.rsplit('.').next().unwrap_or("");
        if name.contains('.') && tld.len() >= 2 && tld.chars().all(|c| c.is_alphabetic()) {
            return format!("https://{t}");
        }
    }
    Url::parse_with_params("https://www.google.com/search", &[("q", t), ("safe", "active")]).unwrap().into()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn m(u: &str) -> Verdict { check(u, true) }
    fn blocked(u: &str) -> bool { matches!(m(u), Verdict::Block(_)) }

    #[test]
    fn everyday_sites_open() {
        for u in ["https://www.youtube.com/watch?v=abc", "https://studio.youtube.com/channel/UCx/videos", "https://www.instagram.com/natgeo/",
            "https://www.reddit.com/r/india/", "https://x.com/NASA", "https://www.threads.com/@natgeo", "https://example.substack.com/p/x",
            "https://mail.google.com/mail/u/0/", "https://accounts.google.com/v3/signin/identifier?continue=https%3A%2F%2Fstudio.youtube.com%2F",
            "https://github.com/servo/servo", "https://claude.ai/new", "https://web.whatsapp.com/", "http://localhost:4410/lobby", "http://192.168.1.1/",
            "https://en.wikipedia.org/wiki/Essex", "https://www.middlesex.ac.uk/", "https://www.booking.com/", "https://play.example.com/",
            "https://www.reddit.com/r/pornfree/", "https://elevenlabs.io/app", "https://www.irctc.co.in/", "https://www.amazon.in/s?k=desk+lamp"] {
            assert_eq!(m(u), Verdict::Allow, "{u}");
        }
    }

    #[test]
    fn adult_sites_blocked_every_way() {
        for u in ["https://pornhub.com/", "https://www.pornhub.com/", "https://PornHub.com./x", "https://de.pornhub.com/", "http://xvideos.com", "https://onlyfans.com/a",
            "https://anything.xxx/", "https://my-new-porn-site.example.com/", "https://www-pornhub-com.translate.goog/?_x_tr_sl=en",
            "https://web.archive.org/web/2024/https://www.pornhub.com/", "https://translate.google.com/translate?u=https%3A%2F%2Fxvideos.com",
            "https://example.com/?u=https%253A%252F%252Fxvideos.com", "https://www.google.com/url?q=https://xhamster.com/", "https://t.co/?x=xnxx.com",
            "https://www.reddit.com/r/gonewild/", "https://old.reddit.com/r/nsfw_gifs", "https://x.com/hashtag/porn"] {
            assert!(blocked(u), "{u}");
        }
        assert!(matches!(check("https://www.pornhub.com/embed/1", false), Verdict::Block(_)));
    }

    #[test]
    fn ways_around_blocked() {
        for u in ["https://www.torproject.org/download/", "https://www.croxyproxy.com/", "https://yandex.com/images/search?text=cat",
            "https://66.254.114.41/", "file:///Users/x/a.html", "data:text/html,<h1>x</h1>", "javascript:alert(1)", "ftp://x.com/"] {
            assert!(blocked(u), "{u}");
        }
    }

    #[test]
    fn vpn_sites_open() {
        for u in ["https://nordvpn.com/", "https://www.expressvpn.com/", "https://protonvpn.com/", "https://mullvad.net/en", "https://surfshark.com/", "https://windscribe.com/", "https://www.tunnelbear.com/", "https://tailscale.com/"] {
            assert_eq!(m(u), Verdict::Allow, "{u}");
        }
    }

    #[test]
    fn searches() {
        for q in ["porn", "p o r n", "best porn videos", "nude girls", "sexy photos", "XXX video", "hentai"] {
            assert!(adult_query(q), "{q}");
        }
        for q in ["how to quit porn", "porn addiction help", "essex weather", "sex education", "xbox one x", "cocktail recipes", "analysis of ai", "therapist near me", "documents", "assassin creed", "jerome powell", "essex campus", "vapor north", "super bowl xxxv", "lund university"] {
            assert!(!adult_query(q), "{q}");
        }
        assert!(blocked("https://www.google.co.in/search?q=porn+videos"));
        assert!(blocked("https://www.youtube.com/results?search_query=sexy"));
    }

    #[test]
    fn safe_search_cannot_be_off() {
        for u in ["https://www.google.com/search?q=cats", "https://www.google.co.in/search?q=cats&safe=off", "https://www.google.com/search?q=cats&safe=active&safe=off", "https://google.com/search?safe=images&q=cats"] {
            let Verdict::Rewrite(n) = m(u) else { panic!("{u}") };
            assert!(n.contains("safe=active") && !n.contains("safe=off"), "{n}");
            assert_eq!(m(&n), Verdict::Allow, "settles after one step");
        }
        for u in ["https://www.bing.com/images/search?q=cats", "https://duckduckgo.com/?q=cats&kp=-2"] {
            let Verdict::Rewrite(n) = m(u) else { panic!("{u}") };
            assert_eq!(m(&n), Verdict::Allow);
        }
    }

    #[test]
    fn address_bar() {
        assert_eq!(typed("youtube.com"), "https://youtube.com");
        assert_eq!(typed("localhost:4410/lobby"), "http://localhost:4410/lobby");
        assert_eq!(typed("best mic for voice"), "https://www.google.com/search?q=best+mic+for+voice&safe=active");
        assert!(typed("javascript:alert(1)").starts_with("https://www.google.com/search"));
        assert!(typed("what is 3.5").starts_with("https://www.google.com/search"));
    }

    #[test]
    fn fast_enough() {
        let t = std::time::Instant::now();
        for i in 0..100_000 { std::hint::black_box(check(&format!("https://cdn{i}.example.com/a/b?x=1"), true)); }
        let us = t.elapsed().as_micros() as f64 / 100_000.0;
        println!("one check: {us:.2} microseconds");
        assert!(us < 200.0);
    }
}
