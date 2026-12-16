//! rustc --edition 2021 --test tests/browser/script_cache.rs -o /tmp/script-cache && /tmp/script-cache
#[path = "../../apps/surf/src/http/script_cache.rs"]
mod script_cache;
use script_cache::{Cache, Entry};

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
    for n in 0..65 {
        c.put(entry(&n.to_string(), "small", "").unwrap());
    }
    assert!(c.get("0", NOW, 1000).is_none());
    assert!(c.get("1", NOW, 1000).is_some());
    let body = "x".repeat(1024 * 1024);
    assert!(entry("oversized", &(body.clone() + "y"), "").is_none());
    for key in ["a", "b", "c", "d"] {
        c.put(entry(key, &body, "").unwrap());
    }
    assert!(c.get("a", NOW, 1000).is_none());
    assert!(c.get("b", NOW, 1000).is_some());
    c.invalidate("b");
    assert!(c.get("b", NOW, 1000).is_none());
}
