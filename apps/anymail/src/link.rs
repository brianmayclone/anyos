// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Link handling for mail HTML: `mailto:` parsing (RFC 6068) and the
//! anti-phishing checks that decide whether a click needs confirmation.

use alloc::{string::String, vec::Vec};

/// Prefill for a new message taken from a `mailto:` link.
#[derive(Default)]
pub(crate) struct Mailto {
    pub(crate) to: String,
    pub(crate) cc: String,
    pub(crate) subject: String,
    pub(crate) body: String,
}

/// Why a link needs the user's confirmation.
pub(crate) enum Suspicion {
    /// Visible text names one site, the link goes to another.
    Mismatch { shown: String, real: String },
    /// `https://trusted.example@evil.example/`.
    UserInfo,
    /// Internationalized (`xn--`) host name that can imitate another site.
    Punycode,
    /// Numeric IP address instead of a name.
    IpHost,
}

pub(crate) fn ascii_lower(s: &str) -> String {
    let mut r = String::with_capacity(s.len());
    for c in s.chars() {
        r.push(c.to_ascii_lowercase());
    }
    r
}

// ── mailto ─────────────────────────────────────────────────────────────────

pub(crate) fn is_mailto(url: &str) -> bool {
    ascii_lower(url.trim()).starts_with("mailto:")
}

fn percent_decode(s: &str) -> String {
    // mailto keeps malformed escapes as text.
    let bytes = percent_bytes(s, false).unwrap_or_default();
    String::from_utf8_lossy(&bytes).into_owned()
}

fn percent_bytes(s: &str, file_path: bool) -> Option<Vec<u8>> {
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hi = (b[i + 1] as char).to_digit(16);
            let lo = (b[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                let byte = (h * 16 + l) as u8;
                if file_path && byte == b'/' {
                    return None;
                }
                out.push(byte);
                i += 3;
                continue;
            }
        }
        if file_path && b[i] == b'%' {
            return None;
        }
        out.push(b[i]);
        i += 1;
    }
    Some(out)
}

/// Native file lists already contain paths. A percent sign is literal here.
pub(crate) fn dropped_paths(bytes: &[u8]) -> impl Iterator<Item = &str> {
    bytes.split(|&b| b == 0)
        .filter_map(|path| core::str::from_utf8(path).ok())
        .filter(|path| !path.is_empty())
}

/// Each URI identifies a local file. Decode exactly once after separating
/// lines and authority, so an escaped character cannot become a delimiter.
pub(crate) fn dropped_file_uris(bytes: &[u8]) -> impl Iterator<Item = String> + '_ {
    bytes.split(|&b| b == b'\n').filter_map(|line| {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let uri = core::str::from_utf8(line).ok()?;
        let (scheme, rest) = uri.split_once("://")?;
        if !scheme.eq_ignore_ascii_case("file") || rest.contains(['?', '#']) {
            return None;
        }
        let slash = rest.find('/')?;
        let host = &rest[..slash];
        if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
            return None;
        }
        let path = String::from_utf8(percent_bytes(&rest[slash..], true)?).ok()?;
        if path.chars().any(char::is_control) || path.ends_with('/') {
            return None;
        }
        Some(path)
    })
}

/// Header values must stay on one line (no header injection).
fn one_line(s: &str) -> String {
    let mut r = String::with_capacity(s.len());
    for c in s.chars() {
        r.push(if c == '\r' || c == '\n' || c == '\0' { ' ' } else { c });
    }
    r.trim().into()
}

fn truncate(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// Parse a `mailto:` URL. Only to, cc, subject and body are honored;
/// `bcc`, `attach` and everything else are ignored on purpose.
pub(crate) fn parse_mailto(url: &str) -> Option<Mailto> {
    let url = url.trim();
    if !is_mailto(url) {
        return None;
    }
    let rest = &url["mailto:".len()..];
    let rest = rest.split('#').next().unwrap_or("");
    let (addr, query) = match rest.find('?') {
        Some(p) => (&rest[..p], &rest[p + 1..]),
        None => (rest, ""),
    };
    let mut m = Mailto::default();
    m.to = one_line(&percent_decode(addr));
    for pair in query.split('&') {
        let Some((k, v)) = pair.split_once('=') else { continue };
        let v = percent_decode(v);
        match ascii_lower(k).as_str() {
            "to" => {
                if !m.to.is_empty() {
                    m.to.push_str(", ");
                }
                m.to.push_str(&one_line(&v));
            }
            "cc" => m.cc = one_line(&v),
            "subject" => m.subject = truncate(&one_line(&v), 300),
            "body" => m.body = truncate(&v, 4000),
            _ => {}
        }
    }
    m.to = truncate(&m.to, 1000);
    m.cc = truncate(&m.cc, 1000);
    Some(m)
}

// ── Anti-phishing ──────────────────────────────────────────────────────────

/// Host part (lowercase, without port) and whether user info was present.
fn host_of(url: &str) -> Option<(String, bool)> {
    let after = url.split_once("://")?.1;
    let end = after.find(|c| matches!(c, '/' | '?' | '#')).unwrap_or(after.len());
    let authority = &after[..end];
    let (userinfo, hostport) = match authority.rfind('@') {
        Some(p) => (true, &authority[p + 1..]),
        None => (false, authority),
    };
    let host = if hostport.starts_with('[') {
        hostport.split(']').next().unwrap_or("")
    } else {
        hostport.split(':').next().unwrap_or("")
    };
    if host.is_empty() {
        return None;
    }
    Some((ascii_lower(host), userinfo))
}

fn strip_www(h: &str) -> &str {
    h.strip_prefix("www.").unwrap_or(h)
}

/// If `text` is shaped like a URL or domain, return the host it names.
fn host_in_text(text: &str) -> Option<String> {
    let t = text.trim().trim_end_matches(|c| matches!(c, '/' | '.' | ',' | ';'));
    if t.len() < 4 || t.len() > 200 || t.chars().any(|c| c.is_whitespace()) {
        return None;
    }
    let lower = ascii_lower(t);
    let no_scheme = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
        .unwrap_or(&lower);
    let host = no_scheme
        .split(|c| matches!(c, '/' | '?' | '#' | ':'))
        .next()
        .unwrap_or("");
    if !host.contains('.')
        || !host.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
        || host.split('.').any(|l| l.is_empty())
    {
        return None;
    }
    let tld = host.rsplit('.').next().unwrap_or("");
    if tld.len() < 2 || tld.len() > 24 || !tld.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    Some(String::from(host))
}

fn same_site(a: &str, b: &str) -> bool {
    let (a, b) = (strip_www(a), strip_www(b));
    if a == b {
        return true;
    }
    let sub = |long: &str, short: &str| {
        long.len() > short.len()
            && long.ends_with(short)
            && long.as_bytes()[long.len() - short.len() - 1] == b'.'
    };
    sub(a, b) || sub(b, a)
}

/// Check an `http(s)` link against its visible text.
pub(crate) fn check_web_link(url: &str, text: &str) -> Option<Suspicion> {
    let (host, userinfo) = host_of(url)?;
    if userinfo {
        return Some(Suspicion::UserInfo);
    }
    if host.split('.').any(|l| l.starts_with("xn--")) {
        return Some(Suspicion::Punycode);
    }
    let numeric = host.contains(':') || host.chars().all(|c| c.is_ascii_digit() || c == '.');
    if numeric {
        return Some(Suspicion::IpHost);
    }
    if let Some(shown) = host_in_text(text) {
        if !same_site(&shown, &host) {
            return Some(Suspicion::Mismatch { shown, real: host });
        }
    }
    None
}

/// A `mailto:` link whose visible text is another address is suspicious.
pub(crate) fn check_mailto(m: &Mailto, text: &str) -> Option<Suspicion> {
    let t = ascii_lower(text.trim());
    if t.contains('@') && !t.contains(' ') {
        let real = ascii_lower(&m.to);
        if !real.split(',').any(|a| a.trim() == t) {
            return Some(Suspicion::Mismatch { shown: String::from(text.trim()), real: m.to.clone() });
        }
    }
    None
}
