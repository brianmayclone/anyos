// SPDX-License-Identifier: MIT
//! Cookies as in RFC 6265. Only pages of the same site send and set them;
//! what other sites embed never does. `kept` writes the lasting ones to a file.
use super::{cookie_date, parse_url, Url};
use alloc::{string::String, sync::Arc, vec::Vec};
use core::{
    cell::UnsafeCell,
    sync::atomic::{AtomicBool, Ordering},
};
use libwebview::js::FirstPartyCookies;

const MAX_COOKIE: usize = 4096;
const MAX_HOST: usize = 180;
const MAX_ALL: usize = 3000;
const MAX_HEADER: usize = 16384;
/// No cookie lasts longer than 400 days.
const MAX_AGE: u32 = 400 * 86_400;

#[path = "cookies/kept.rs"]
mod kept;

#[derive(Clone, Copy, Debug, PartialEq)]
enum SameSite {
    None,
    Lax,
    Strict,
}

#[derive(Clone, Copy, PartialEq)]
enum Access {
    Document,
    SameOrigin,
    Navigation { safe: bool },
}

#[derive(Clone, Debug, PartialEq)]
struct Cookie {
    same_site: SameSite,
    host: String,
    /// Without the attribute `Domain`: not for names below `host`.
    host_only: bool,
    path: String,
    name: String,
    value: String,
    secure: bool,
    http_only: bool,
    expires: Option<u32>,
}

impl Cookie {
    /// Whether both take the same place in the jar.
    fn replaces(&self, other: &Cookie) -> bool {
        self.name == other.name && self.path == other.path && self.host == other.host && self.host_only == other.host_only
    }

    fn reaches(&self, host: &str) -> bool {
        host.eq_ignore_ascii_case(&self.host) || !self.host_only && is_below(host, &self.host)
    }
}

/// Whether `host` is a name inside of `domain`.
fn is_below(host: &str, domain: &str) -> bool {
    host.len() > domain.len()
        && host.as_bytes()[host.len() - domain.len()..].eq_ignore_ascii_case(domain.as_bytes())
        && host.as_bytes()[host.len() - domain.len() - 1] == b'.'
}

#[derive(Default)]
struct Entries {
    list: Vec<Cookie>,
    /// What the file does not know yet, as it was or is.
    changed: Vec<Cookie>,
}

#[derive(Default)]
struct Shared {
    locked: AtomicBool,
    entries: UnsafeCell<Entries>,
}

// SAFETY: entries is only accessed inside with_entries while the exclusive
// guard is held. No I/O, JS callback or network wait occurs inside the lock.
unsafe impl Sync for Shared {}
struct Guard<'a>(&'a AtomicBool);
impl Drop for Guard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[derive(Clone, Default)]
pub struct CookieJar(Arc<Shared>);

impl CookieJar {
    pub fn new() -> Self {
        Self::default()
    }

    fn with_entries<R>(&self, action: impl FnOnce(&mut Entries, u32) -> R) -> R {
        let now = crate::net_worker::current_unix_secs();
        while self
            .0
            .locked
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            anyos_std::process::sleep(1);
        }
        let _guard = Guard(&self.0.locked);
        // SAFETY: the acquire above serializes all reads and writes.
        let entries = unsafe { &mut *self.0.entries.get() };
        entries.list.retain(|c| c.expires.is_none_or(|t| t > now));
        action(entries, now)
    }

    pub(super) fn store_from_headers(&self, headers: &str, url: &Url) {
        for line in headers.lines() {
            if let Some((key, value)) = line.split_once(':') {
                if key.eq_ignore_ascii_case("set-cookie") {
                    self.store(value.trim(), url, false);
                }
            }
        }
    }

    fn store(&self, input: &str, url: &Url, script: bool) {
        if input.len() > MAX_COOKIE || !input.bytes().all(|b| (0x20..=0x7e).contains(&b)) {
            return;
        }
        let host = url.host.to_ascii_lowercase();
        if host.is_empty() || host.len() > 253 {
            return;
        }
        let mut fields = input.split(';');
        let Some((name, value)) = fields.next().and_then(|v| v.split_once('=')) else {
            return;
        };
        let (name, value) = (name.trim(), value.trim());
        if name.is_empty()
            || name
                .bytes()
                .any(|b| b <= 32 || b"()<>@,;:\\\"/[]?={}".contains(&b))
        {
            return;
        }
        let mut secure = false;
        let mut http_only = false;
        let mut explicit_domain = false;
        let mut domain = host.clone();
        let mut explicit_path = None;
        let mut max_age = None;
        let mut expires = None;
        let mut same_site = SameSite::Lax;
        for attr in fields {
            let (key, v) = attr.split_once('=').unwrap_or((attr, ""));
            let v = v.trim();
            match key.trim().to_ascii_lowercase().as_str() {
                "secure" => secure = true,
                "httponly" => http_only = true,
                "domain" => {
                    let d = v.strip_prefix('.').unwrap_or(v).to_ascii_lowercase();
                    if d.is_empty() {
                        continue;
                    }
                    if d != host && !(is_below(&host, &d) && libpublicsuffix::registrable_domain(&d).is_some()) {
                        return;
                    }
                    explicit_domain = true;
                    domain = d;
                }
                "path" if v.starts_with('/') => explicit_path = Some(v),
                "max-age" => max_age = v.parse::<i64>().ok(),
                "expires" => expires = cookie_date::parse(v),
                "samesite" => {
                    same_site = if v.eq_ignore_ascii_case("none") {
                        SameSite::None
                    } else if v.eq_ignore_ascii_case("strict") {
                        SameSite::Strict
                    } else {
                        SameSite::Lax
                    }
                }
                _ => {}
            }
        }
        let prefix = name.to_ascii_lowercase();
        if (secure && url.scheme != "https")
            || (script && http_only)
            || ((same_site == SameSite::None
                || prefix.starts_with("__secure-")
                || prefix.starts_with("__host-"))
                && !secure)
            || (prefix.starts_with("__host-") && (explicit_domain || explicit_path != Some("/")))
            || ((prefix.starts_with("__http-") || prefix.starts_with("__host-http-"))
                && (!http_only || !secure))
        {
            return;
        }
        let path = explicit_path.unwrap_or_else(|| {
            request_path(&url.path)
                .rsplit_once('/')
                .map(|(dir, _)| dir)
                .filter(|s| !s.is_empty())
                .unwrap_or("/")
        });
        if path.len() > MAX_COOKIE {
            return;
        }
        // The name of a site others can register names below is no domain.
        let host_only = !explicit_domain || libpublicsuffix::registrable_domain(&domain).is_none();
        self.with_entries(|entries, now| {
            let next = Cookie {
                same_site,
                host: domain,
                host_only,
                path: path.into(),
                name: name.into(),
                value: value.into(),
                secure,
                http_only,
                expires: max_age
                    .map(|seconds| now.saturating_add(seconds.clamp(0, i64::from(MAX_AGE)) as u32))
                    .or(expires)
                    .map(|end| end.min(now.saturating_add(MAX_AGE))),
            };
            let old = entries.list.iter().position(|c| c.replaces(&next));
            if old.is_some_and(|i| script && entries.list[i].http_only)
                || (url.scheme != "https"
                    && entries.list.iter().any(|c| {
                        c.secure && c.name == next.name && path_matches(path, &c.path)
                            && (c.host == next.host || is_below(&c.host, &next.host) || is_below(&next.host, &c.host))
                    }))
            {
                return;
            }
            if next.expires.is_some() || old.is_some_and(|i| entries.list[i].expires.is_some()) {
                entries.changed.retain(|c| !c.replaces(&next));
                entries.changed.push(next.clone());
            }
            if next.expires.is_some_and(|end| end <= now) {
                if let Some(i) = old {
                    entries.list.remove(i);
                }
                return;
            }
            match old {
                Some(i) => entries.list[i] = next,
                None => {
                    // The oldest one makes room.
                    let full = entries.list.iter().filter(|c| c.host == next.host).count() >= MAX_HOST;
                    if full || entries.list.len() >= MAX_ALL {
                        if let Some(i) = entries.list.iter().position(|c| !full || c.host == next.host) {
                            let gone = entries.list.remove(i);
                            entries.changed.push(gone);
                        }
                    }
                    entries.list.push(next);
                }
            }
        });
    }

    pub(super) fn cookie_header(&self, host: &str, path: &str, secure: bool) -> Option<String> {
        self.header(host, path, secure, Access::SameOrigin)
    }

    // A navigation has no trustworthy initiator site on the network worker.
    // Apply cross-site restrictions on every hop, including after redirects.
    pub(super) fn navigation_header(&self, url: &Url, method: &str) -> Option<String> {
        self.header(
            &url.host,
            &url.path,
            url.scheme == "https",
            Access::Navigation {
                safe: matches!(method, "GET" | "HEAD"),
            },
        )
    }

    fn header(&self, host: &str, path: &str, secure: bool, access: Access) -> Option<String> {
        self.with_entries(|entries, _| {
            let mut matching: Vec<_> = entries
                .list
                .iter()
                .filter(|c| {
                    c.reaches(host)
                        && (!c.secure || secure)
                        && match access {
                            Access::Document => !c.http_only,
                            Access::SameOrigin => true,
                            Access::Navigation { safe } => {
                                c.same_site == SameSite::None
                                    || (safe && c.same_site == SameSite::Lax)
                            }
                        }
                        && path_matches(request_path(path), &c.path)
                })
                .collect();
            matching.sort_by_key(|c| core::cmp::Reverse(c.path.len()));
            let mut header = String::new();
            for c in matching {
                if header.len() + c.name.len() + c.value.len() + 3 > MAX_HEADER {
                    break;
                }
                if !header.is_empty() {
                    header.push_str("; ");
                }
                header.push_str(&c.name);
                header.push('=');
                header.push_str(&c.value);
            }
            (!header.is_empty()).then_some(header)
        })
    }

    pub(crate) fn for_document(&self, document: &Url) -> Arc<dyn FirstPartyCookies> {
        Arc::new(DocumentCookies {
            jar: self.clone(),
            document: document.clone(),
        })
    }
}

fn request_path(path: &str) -> &str {
    path.split(['?', '#']).next().unwrap_or("/")
}
fn path_matches(path: &str, scope: &str) -> bool {
    path.strip_prefix(scope)
        .is_some_and(|tail| tail.is_empty() || scope.ends_with('/') || tail.starts_with('/'))
}

struct DocumentCookies {
    jar: CookieJar,
    document: Url,
}

impl DocumentCookies {
    fn target(&self, address: &str) -> Option<Url> {
        let url = parse_url(address).ok()?;
        (url.scheme == self.document.scheme
            && libpublicsuffix::same_site(&url.host, &self.document.host))
            .then_some(url)
    }
}

impl FirstPartyCookies for DocumentCookies {
    fn document(&self, set: Option<&str>) -> String {
        let url = &self.document;
        if let Some(value) = set {
            self.jar.store(value, url, true);
        }
        self.jar
            .header(
                &url.host,
                &url.path,
                url.scheme == "https",
                Access::Document,
            )
            .unwrap_or_default()
    }

    fn request(&self, address: &str) -> Option<String> {
        let url = self.target(address)?;
        self.jar
            .cookie_header(&url.host, &url.path, url.scheme == "https")
    }

    fn response(&self, address: &str, headers: &str) {
        if let Some(url) = self.target(address) {
            self.jar.store_from_headers(headers, &url);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page() -> Url {
        parse_url("https://news.example.test/player/index?fragment=/other")
            .ok()
            .unwrap()
    }

    #[test]
    fn unknown_navigation_initiator_restricts_samesite_cookies() {
        let jar = CookieJar::new();
        let url = page();
        for cookie in [
            "a=1; SameSite=sTrIcT",
            "b=2; SameSite=Lax",
            "c=3",
            "d=4; SameSite=None; Secure; HttpOnly",
            "e=5; SameSite=None",
        ] {
            jar.store_from_headers(&alloc::format!("Set-Cookie: {}", cookie), &url);
        }
        assert_eq!(
            jar.navigation_header(&url, "GET").as_deref(),
            Some("b=2; c=3; d=4")
        );
        assert_eq!(jar.navigation_header(&url, "POST").as_deref(), Some("d=4"));
        let doc = jar.for_document(&url);
        assert_eq!(doc.document(None), "a=1; b=2; c=3");
        assert_eq!(
            doc.request("https://news.example.test/player/next")
                .as_deref(),
            Some("a=1; b=2; c=3; d=4")
        );
    }

    #[test]
    fn host_view_keeps_http_only_out_of_document() {
        let jar = CookieJar::new();
        let url = page();
        let doc = jar.for_document(&url);
        jar.store_from_headers(
            "Set-Cookie: a=1; Path=/; Secure; HttpOnly\r\nSet-Cookie: b=2; Path=/",
            &url,
        );
        assert_eq!(doc.document(None), "b=2");
        assert_eq!(doc.document(Some("a=0; Path=/; Max-Age=0")), "b=2");
        assert_eq!(doc.document(Some("c=3; HttpOnly")), "b=2");
        assert_eq!(
            doc.request("https://news.example.test/page").as_deref(),
            Some("a=1; b=2")
        );
        assert!(doc.request("http://news.example.test/page").is_none());
        assert_eq!(doc.request("https://news.example.test:444/page").as_deref(), Some("a=1; b=2"));
        assert!(doc.request("https://www.example.test/page").is_none());
        doc.response("https://www.example.test/page", "Set-Cookie: b=3; Path=/");
        assert_eq!(doc.document(None), "b=2");
        assert_eq!(doc.document(Some("b=2; Path=/; Max-Age=0")), "");
    }

    #[test]
    fn session_confines_domain_paths_expiry_and_prefixes() {
        let jar = CookieJar::new();
        let url = page();
        let doc = jar.for_document(&url);
        for bad in [
            "bad=0; Domain=ample.test",
            "bad=0; Domain=test",
            "bad=0; SameSite=None",
            "__Host-bad=1; Path=/; Domain=.example.test; Secure",
            "__Secure-bad=1",
            "bad=1\r\n",
            "bad=1; Expires=Thu, 01 Jan 1970 00:00:00 GMT",
        ] {
            assert_eq!(doc.document(Some(bad)), "");
        }
        assert_eq!(
            doc.document(Some("pref=abc; Domain=.example.test")),
            "pref=abc"
        );
        assert_eq!(
            doc.request("https://news.example.test/player").as_deref(),
            Some("pref=abc")
        );
        assert!(doc.request("https://news.example.test/players").is_none());
        // The domain was given, so the cookie counts for all its names.
        for host in ["example.test", "sibling.example.test", "cdn.news.example.test"] {
            assert_eq!(jar.cookie_header(host, "/player", true).as_deref(), Some("pref=abc"));
        }
        assert!(jar.cookie_header("badexample.test", "/player", true).is_none());
        let http = parse_url("http://news.example.test/index").ok().unwrap();
        jar.store_from_headers("Set-Cookie: x=1; Secure", &http);
        assert!(jar
            .cookie_header("news.example.test", "/index", true)
            .is_none());
        let clone = jar.clone();
        clone.store_from_headers("Set-Cookie: pref=0; Path=/player; Domain=example.test; Max-Age=0", &url);
        assert_eq!(doc.document(None), "");
    }

    #[test]
    fn a_site_shares_cookies_with_its_own_names_only() {
        let jar = CookieJar::new();
        let www = parse_url("https://www.shop.co.uk/").ok().unwrap();
        let doc = jar.for_document(&www);
        for bad in ["a=1; Domain=co.uk", "a=1; Domain=uk", "a=1; Domain=login.shop.co.uk", "a=1; Domain=hop.co.uk"] {
            assert_eq!(doc.document(Some(bad)), "", "{bad}");
        }
        doc.document(Some("mine=1"));
        doc.document(Some("all=2; Domain=.shop.co.uk"));
        assert_eq!(doc.document(Some("cf=3; Domain=shop.co.uk; Secure; SameSite=None; Partitioned")), "mine=1; all=2; cf=3");
        assert_eq!(doc.request("https://api.shop.co.uk/x").as_deref(), Some("all=2; cf=3"));
        assert!(doc.request("https://other.co.uk/").is_none());
        assert!(doc.request("http://api.shop.co.uk/x").is_none());
        doc.response("https://api.shop.co.uk/x", "Set-Cookie: api=4\r\nSet-Cookie: too=5; Domain=shop.co.uk");
        assert_eq!(doc.document(None), "mine=1; all=2; cf=3; too=5");
        doc.response("https://other.co.uk/", "Set-Cookie: evil=1");
        let other = jar.for_document(&parse_url("https://other.co.uk/").ok().unwrap());
        assert_eq!(other.document(None), "");
        // A public suffix that is a site of its own keeps its cookies.
        let own = jar.for_document(&parse_url("https://github.io/").ok().unwrap());
        assert_eq!(own.document(Some("g=1; Domain=github.io")), "g=1");
        assert!(jar.cookie_header("someone.github.io", "/", true).is_none());
    }

    #[test]
    fn the_oldest_cookie_of_a_crowded_host_makes_room() {
        let jar = CookieJar::new();
        let doc = jar.for_document(&page());
        doc.document(Some("first=1"));
        for i in 0..MAX_HOST {
            doc.document(Some(&alloc::format!("c{i}=1")));
        }
        let all = doc.document(None);
        assert_eq!(all.split("; ").count(), MAX_HOST);
        assert!(!all.contains("first") && all.ends_with(&alloc::format!("c{}=1", MAX_HOST - 1)));
    }
}
