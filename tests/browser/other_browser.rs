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

#[test]
fn a_sign_in_with_google_is_known_by_its_address() {
    for url in ["https://accounts.google.com/o/oauth2/v2/auth?client_id=1", "https://a.example/login/app-google-auth?x=1",
        "https://a.example/auth/google", "https://a.example/users/auth/google_oauth2", "https://auth.a.example/google/start",
        "https://a.example/authorize?client_id=1&connection=google-oauth2", "https://a.example/oauth/start?Provider=Google"]
    {
        assert!(signs_in(url), "{url}");
    }
    for url in ["https://a.example/login", "https://a.example/auth/github", "https://a.example/news/google", "https://www.google.com/login",
        "https://a.example/blog/how-to-login-with-google", "https://a.example/login?next=/google", "https://a.example/search?q=google+login",
        "https://a.example/login#google", "https://google.a.example/login", "https://a.example/author/googled", ""]
    {
        assert!(!signs_in(url), "{url}");
    }
}

#[test]
fn a_page_stays_the_same_with_another_query() {
    assert!(same_page("https://a.example/x?state=1", "https://A.example/x#y") && same_page("https://a.example", "https://a.example/?q"));
    assert!(!same_page("https://a.example/x", "https://a.example/y") && !same_page("https://a.example/x", "https://b.example/x"));
}
