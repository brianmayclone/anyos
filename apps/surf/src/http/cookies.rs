// SPDX-License-Identifier: MIT
//! Session-only cookies. Domain cookies stay confined to their issuing host
//! until a public suffix policy is available. Third-party scripts never get
//! the transport handle for a cross-origin request.
use super::{parse_url, script_cache::http_date, Url};
use alloc::{string::String, sync::Arc, vec::Vec};
use core::{
    cell::UnsafeCell,
    sync::atomic::{AtomicBool, Ordering},
};
use libwebview::js::FirstPartyCookies;

const MAX_COOKIE: usize = 4096;
const MAX_HOST: usize = 64;
const MAX_ALL: usize = 512;
const MAX_HEADER: usize = 8192;

#[derive(Clone, Copy, PartialEq)]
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

struct Cookie {
    same_site: SameSite,
    host: String,
    path: String,
    name: String,
    value: String,
    secure: bool,
    http_only: bool,
    expires: Option<u32>,
}

#[derive(Default)]
struct Shared {
    locked: AtomicBool,
    entries: UnsafeCell<Vec<Cookie>>,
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

    fn with_entries<R>(&self, action: impl FnOnce(&mut Vec<Cookie>, u32) -> R) -> R {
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
        entries.retain(|c| c.expires.is_none_or(|t| t > now));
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
                    if d.is_empty()
                        || d.starts_with('.')
                        || d.ends_with('.')
                        || (d != host
                            && (!d.contains('.')
                                || host.bytes().all(|c| c.is_ascii_digit() || c == b'.')
                                || !host.strip_suffix(&d).is_some_and(|p| p.ends_with('.'))))
                    {
                        return;
                    }
                    explicit_domain = true;
                }
                "path" if v.starts_with('/') => explicit_path = Some(v),
                "max-age" => max_age = v.parse::<i64>().ok(),
                "expires" => expires = http_date(v),
                "samesite" => {
                    same_site = if v.eq_ignore_ascii_case("none") {
                        SameSite::None
                    } else if v.eq_ignore_ascii_case("strict") {
                        SameSite::Strict
                    } else {
                        SameSite::Lax
                    }
                }
                "partitioned" => return,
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
        self.with_entries(|entries, now| {
            let old = entries
                .iter()
                .position(|c| c.host == host && c.name == name && c.path == path);
            if old.is_some_and(|i| script && entries[i].http_only)
                || (url.scheme != "https"
                    && entries.iter().any(|c| {
                        c.host == host && c.name == name && c.secure && path_matches(path, &c.path)
                    }))
            {
                return;
            }
            let expires = max_age
                .map(|seconds| now.saturating_add(seconds.clamp(0, i64::from(u32::MAX)) as u32))
                .or(expires);
            if expires.is_some_and(|t| t <= now) {
                if let Some(i) = old {
                    entries.remove(i);
                }
                return;
            }
            if old.is_none()
                && (entries.len() >= MAX_ALL
                    || entries.iter().filter(|c| c.host == host).count() >= MAX_HOST)
            {
                return;
            }
            let next = Cookie {
                same_site,
                host,
                path: path.into(),
                name: name.into(),
                value: value.into(),
                secure,
                http_only,
                expires,
            };
            if let Some(i) = old {
                entries[i] = next;
            } else {
                entries.push(next);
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
                .iter()
                .filter(|c| {
                    host.eq_ignore_ascii_case(&c.host)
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
            && url.host.eq_ignore_ascii_case(&self.document.host)
            && url.port == self.document.port)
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
        assert!(doc.request("https://news.example.test:444/page").is_none());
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
        assert!(jar
            .cookie_header("sibling.example.test", "/player", true)
            .is_none());
        assert!(jar
            .cookie_header("cdn.news.example.test", "/player", true)
            .is_none());
        let http = parse_url("http://news.example.test/index").ok().unwrap();
        jar.store_from_headers("Set-Cookie: x=1; Secure", &http);
        assert!(jar
            .cookie_header("news.example.test", "/index", true)
            .is_none());
        let clone = jar.clone();
        clone.store_from_headers("Set-Cookie: pref=0; Path=/player; Max-Age=0", &url);
        assert_eq!(doc.document(None), "");
    }
}
