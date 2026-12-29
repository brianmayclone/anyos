//! rustc --edition 2021 --test tests/browser/other_browser.rs
//! When Surf offers another browser and which address that one gets.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../apps/surf/src/other_browser/rules.rs"]
mod rules;
use rules::*;

#[test]
fn only_a_refusal_of_google_counts() {
    let google = "accounts.google.com";
    assert!(refused(google, "/gsi/client", 403) && refused("Accounts.Google.com", "/gsi/client?hl=de", 403));
    assert!(refused(google, "/v3/signin/rejected?rrk=46", 200));
    assert!(!refused(google, "/gsi/client", 200) && !refused(google, "/gsi/client", 500));
    assert!(!refused(google, "/v3/signin/identifier?continue=/rejected", 200) && !refused(google, "/other", 403));
    assert!(!refused("accounts.google.com.example", "/gsi/client", 403) && !refused("example.org", "/a/rejected", 200));
}

#[test]
fn a_server_is_scheme_name_and_port() {
    assert!(same_site("https://a.example/x", "https://A.example?y"));
    for other in ["http://a.example/", "https://a.example:8443/", "https://b.a.example/", ""] {
        assert!(!same_site("https://a.example/", other));
    }
    assert!(!same_site("", ""));
}

#[test]
fn an_address_stays_one_harmless_word() {
    assert_eq!(handed_over("https://a.example/x?a=1&b=%20#c").as_deref(), Some("https://a.example/x?a=1&b=%20#c"));
    assert_eq!(handed_over("https://a.example/ü \"--new'\n").as_deref(), Some("https://a.example/%C3%BC%20%22--new%27%0A"));
    for url in ["file:///System/etc/passwd", "javascript:alert(1)", "https://", "https://me:word@a.example/",
        "https://a b.example/", "", "--version"]
    {
        assert_eq!(handed_over(url), None, "{url}");
    }
    assert_eq!(handed_over(&format!("https://a.example/{}", "x".repeat(3000))), None);
}

#[test]
fn the_server_of_an_address() {
    for (url, name) in [("https://accounts.google.com/v3/signin?a=b", "accounts.google.com"), ("http://a.example:8080", "a.example"),
        ("https://accounts.google.com@a.example/", "a.example"), ("http://[::1]:80/", "[::1]"), ("about:blank", "")]
    {
        assert_eq!(server(url), name);
    }
}
