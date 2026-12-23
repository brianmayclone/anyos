//! rustc --edition 2021 --test tests/browser/script_cache.rs -o /tmp/script-cache && /tmp/script-cache
#[path = "../../apps/surf/src/http/script_cache.rs"]
mod script_cache;
use script_cache::{Entry, CLASSIC_BYTES, CLASSIC_ENTRIES, MAX_BYTES, MAX_ENTRIES};

struct Cache;
impl Cache {
    #[allow(clippy::new_ret_no_self)]
    fn new() -> script_cache::Cache { script_cache::Cache::new(MAX_ENTRIES, MAX_BYTES) }
    fn classic() -> script_cache::Cache { script_cache::Cache::new(CLASSIC_ENTRIES, CLASSIC_BYTES) }
}

const NOW: u32 = 1_797_415_200;
const DATE: &str = "Wed, 16 Dec 2026 10:00:00 GMT";
const MODIFIED: &str = "Wed, 16 Dec 2026 09:00:00 GMT";

fn entry(key: &str, body: &str, directives: &str) -> Option<Entry> {
    let headers = format!("HTTP/1.1 200 OK\r\nDate: {DATE}\r\nLast-Modified: {MODIFIED}\r\nContent-Length: {}\r\n{directives}\r\n\r\n", body.len());
    Entry::new(key, body, &headers, body.len(), NOW, 1000, 120)
}

#[test]
fn explicit_policy_and_age_limit_reuse() {
    let mut c = Cache::new();
    c.put(
        entry(
            "a",
            "hello",
            "Cache-Control: public, max-age=10\r\nAge: 2\r\nVary: Accept-Encoding",
        )
        .unwrap(),
    );
    assert_eq!(c.get("a", NOW + 6, 7999).as_deref(), Some("hello"));
    assert!(c.get("a", NOW + 7, 8000).is_none());
    c.put(entry("a", "new", "Expires: Wed, 16 Dec 2026 10:00:03 GMT").unwrap());
    assert!(c.get("a", NOW + 2, 3000).is_none());
}

#[test]
fn heuristic_only_when_valid_and_never_after_expiry() {
    let mut c = Cache::new();
    c.put(entry("https://a.test/p?q=1", "old", "").unwrap());
    assert!(c.get("https://a.test/p?q=2", NOW, 1000).is_none());
    assert!(c.get("https://b.test/p?q=1", NOW, 1000).is_none());
    assert!(c.get("https://a.test/p?q=1", NOW + 120, 121000).is_some());
    assert!(c.get("https://a.test/p?q=1", NOW + 300, 301000).is_none());
    c.put(entry("a", "text", "").unwrap());
    assert!(c.get("a", NOW - 1, 2000).is_none());
    let headers = format!("HTTP/1.1 200 OK\r\nDate: {DATE}\r\nContent-Length: 1\r\n\r\n");
    assert!(Entry::new("x", "a", &headers, 1, NOW, 0, 0).is_none());
}

#[test]
fn reject_forbidden_ambiguous_partial_and_unvalidated_responses() {
    for headers in [
        "Cache-Control: no-store",
        "Cache-Control: no-cache",
        "Cache-Control: private",
        "Cache-Control: max-age=0",
        "cache-control: max-age=17\r\nCache-Control: NO-STORE",
        "cache-control: max-age=17, max-age=19",
        "Cache-Control: malformed",
        "Cache-Control: max-age=7\r\nAge: 7",
        "Expires: 0",
        "Pragma: no-cache",
        "Vary: *",
        "Vary: Cookie",
        "Set-Cookie: id=abc",
        "Content-Encoding: gzip",
        "Transfer-Encoding: chunked",
        "Content-Range: bytes 0-3/7",
        "Content-Length: 4",
        "Date: Wed, 16 Dec 2026 10:00:00 GMT",
        "Age: junk",
    ] {
        assert!(entry("a", "text", headers).is_none(), "{headers}");
    }
    let complete = format!(
        "HTTP/1.1 200 OK\r\nDate: {DATE}\r\nContent-Length: 5\r\nCache-Control: max-age=60\r\n\r\n"
    );
    assert!(Entry::new("x", "four", &complete, 4, NOW, 0, 0).is_none());
    assert!(Entry::new("x", "hello", &complete.replace("200", "206"), 5, NOW, 0, 0).is_none());
    assert!(Entry::new("x", "hello", &complete, 5, NOW + 65, 0, 0).is_none());
}

#[test]
fn count_byte_limits_and_invalidation() {
    let mut c = Cache::new();
    for n in 0..=MAX_ENTRIES {
        c.put(entry(&n.to_string(), "small", "").unwrap());
    }
    assert!(c.get("0", NOW, 1000).is_none());
    assert!(c.get("1", NOW, 1000).is_some());
    let body = "x".repeat(1024 * 1024);
    assert!(entry("oversized", &(body.clone() + "y"), "").is_none());
    for key in ["a", "b", "c", "d", "e", "f", "g", "h"] {
        c.put(entry(key, &body, "").unwrap());
    }
    assert!(c.get("a", NOW, 1000).is_none());
    assert!(c.get("b", NOW, 1000).is_some());
    c.invalidate("b");
    assert!(c.get("b", NOW, 1000).is_none());
}

#[test]
fn classic_scripts_recheck_origin_headers_wire_length_and_expiry() {
    let url = "https://cdn.test/widget.js?v=1";
    let origin = "https://example.test";
    let headers = format!("HTTP/1.1 200 OK\r\nDate: {DATE}\r\nContent-Type: text/javascript; charset=utf-8\r\nAccess-Control-Allow-Origin: {origin}\r\nCache-Control: public, max-age=10, immutable, no-transform\r\nContent-Length: 21\r\nContent-Encoding: gzip\r\nVary: Accept-Encoding\r\n");
    let entry = |h: &str, len| Entry::classic(url, origin, b"1", h, len, NOW, 1000, 40);
    let mut c = Cache::new();
    c.put(entry(&headers, 21).unwrap());
    assert!(c.get(url, NOW, 1000).is_none());
    assert!(c.get_classic(url, "", NOW, 1000).is_none());
    assert!(c.get_classic(url, "https://other.test", NOW, 1000).is_none());
    assert!(c.get_classic("https://cdn.test/widget.js?v=2", origin, NOW, 1000).is_none());
    let (text, raw) = c.get_classic(url, origin, NOW + 8, 9999).unwrap();
    assert_eq!(text.as_ref(), "1");
    assert_eq!(raw.as_ref(), headers);
    assert!(c.get_classic(url, origin, NOW + 9, 10000).is_none());
    for valid in [
        headers.replace("Content-Length: 21", "Transfer-Encoding: chunked"),
        headers.replace("no-transform", "s-maxage=5, stale-while-revalidate=60, must-revalidate"),
        headers.replace("Vary: Accept-Encoding", "Vary: Origin, Accept-Encoding"),
    ] {
        assert!(entry(&valid, 21).is_some(), "{valid}");
    }
    let day = entry(&headers.replace("max-age=10", "max-age=31536000"), 21).unwrap();
    let mut long = Cache::new();
    long.put(day);
    assert!(long.get_classic(url, origin, NOW + 3600, 3_601_000).is_some());
    assert!(long.get_classic(url, origin, NOW + 86400, 86_401_000).is_none());
    let miss = c.epoch();
    c.invalidate(url);
    c.put_if_current(miss, entry(&headers, 21).unwrap());
    assert!(c.get_classic(url, origin, NOW, 1000).is_none());
    assert!(entry(&headers, 1).is_none());
    for invalid in [
        headers.replace("text/javascript", "text/html"),
        headers.replace(origin, "https://other.test"),
        headers.replace("max-age=10", "no-store"),
        headers.replace("max-age=10", "private"),
        headers.replace("max-age=10, ", ""),
        headers.replace("gzip", "unknown"),
        headers.replace("Content-Length: 21\r\n", ""),
        format!("{headers}Transfer-Encoding: chunked\r\n"),
        format!("{headers}Set-Cookie: x=1\r\n"),
        format!("{headers}Content-Type: text/javascript\r\n"),
        format!("{headers}Access-Control-Allow-Origin: *\r\n"),
        format!("{headers}Content-Encoding: deflate\r\n"),
    ] {
        assert!(entry(&invalid, 21).is_none(), "{invalid}");
    }
}

#[test]
fn large_scripts_from_elsewhere_survive_unrelated_changes() {
    let url = "https://cdn.test/app.js";
    let body = vec![b'x'; 10 * 1024 * 1024];
    let headers = format!("HTTP/1.1 200 OK\r\nDate: {DATE}\r\nContent-Type: text/javascript\r\nCache-Control: max-age=60\r\nContent-Length: 21\r\n");
    let entry = |origin: &str| Entry::classic(url, origin, &body, &headers, 21, NOW, 1000, 40);
    // Without a CORS permission the page may run the script, not read it.
    assert!(entry("https://example.test").is_none());
    let mut c = Cache::classic();
    let miss = c.epoch();
    c.invalidate("https://example.test/log");
    c.put_if_current(miss, entry("no-cors").unwrap());
    assert!(c.get_classic(url, "https://example.test", NOW, 1000).is_none());
    assert!(c.get_classic(url, "no-cors", NOW, 1000).is_some());
    // An address that is no longer remembered counts as changed.
    let mut c = Cache::classic();
    let miss = c.epoch();
    c.invalidate(url);
    for n in 0..64 {
        c.invalidate(&n.to_string());
    }
    c.put_if_current(miss, entry("no-cors").unwrap());
    assert!(c.get_classic(url, "no-cors", NOW, 1000).is_none());
    c.put_if_current(c.epoch(), entry("no-cors").unwrap());
    assert!(c.get_classic(url, "no-cors", NOW, 1000).is_some());
}

#[test]
fn fetched_icons_are_kept_for_the_origin_that_asked() {
    let url = "https://fonts.test/icon.svg";
    let headers = format!("HTTP/1.1 200 OK\r\nDate: {DATE}\r\nContent-Type: image/svg+xml\r\nAccess-Control-Allow-Origin: *\r\nCache-Control: public, max-age=60\r\nContent-Length: 21\r\n");
    let entry = |body: &[u8], headers: &str| Entry::fetched(url, "https://example.test", body, headers, 21, NOW, 1000, 40);
    let mut c = Cache::new();
    c.put(entry(b"<svg/>", &headers).unwrap());
    assert_eq!(c.get_classic(url, "https://example.test", NOW, 1000).unwrap().0.as_ref(), "<svg/>");
    assert!(c.get_classic(url, "https://other.test", NOW, 1000).is_none());
    assert!(entry(&[0xff, 0xfe], &headers).is_none());
    assert!(entry(b"{}", &headers.replace("public, max-age=60", "no-store")).is_none());
    assert!(entry(b"{}", &headers.replace("Cache-Control: public, max-age=60\r\n", "")).is_none());
    assert!(entry(b"{}", &format!("{headers}Vary: Cookie\r\n")).is_none());
}
