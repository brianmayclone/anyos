//! rustc --edition 2021 --test tests/browser/start_sites.rs
//! Which tiles the start page of Surf shows.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../apps/surf/src/start_page/sites.rs"]
mod sites;
use sites::*;

const DAY: u64 = 24 * 60 * 60;
const NOW: u64 = 1_800_000_000;

fn url(name: &str) -> String {
    format!("https://{name}.example/")
}

/// Sites with 1, 2, 3 … visits, the last one is visited most.
fn visited(names: &str) -> Sites {
    let mut sites = Sites::default();
    for (i, name) in names.chars().enumerate() {
        for _ in 0..=i {
            sites.visit(&url(&name.to_string()), &name.to_string(), NOW);
        }
    }
    sites
}

fn order(sites: &Sites) -> String {
    sites.tiles(NOW).iter().map(|site| site.title.as_str()).collect()
}

#[test]
fn only_public_starts_get_a_picture() {
    for url in ["https://a.de", "https://a.de/", "https://a.de/de/", "https://a.de/en-us", "http://A.de:81/pt_BR/"] {
        assert!(is_front(url), "{url}");
    }
    for url in ["https://a.de/inbox", "https://a.de/?user=1", "https://a.de/de/#me", "https://a.de?q", "https://a.de/de/me",
        "https://a.de/a-b", "https://me@a.de/", "file:///"] {
        assert!(!is_front(url), "{url}");
    }
}

#[test]
fn only_the_front_of_a_web_address_is_kept() {
    assert_eq!(front("HTTPS://News.Example/a/b?token=1#x").as_deref(), Some("https://news.example/"));
    assert_eq!(front("http://10.0.0.1:8080?x").as_deref(), Some("http://10.0.0.1:8080/"));
    for other in ["file:///Users/a/b.html", "about:blank", "data:text/html,x", "https://", "https://a:b@c.example/", ""] {
        assert_eq!(front(other), None, "{other}");
    }
}

#[test]
fn frequent_and_recent_sites_come_first() {
    let mut sites = visited("abc");
    assert_eq!(order(&sites), "cba");
    // Three visits long ago count less than two of today.
    let later = NOW + 90 * DAY;
    sites.visit(&url("d"), "d", later);
    sites.visit(&url("d"), "d", later);
    assert_eq!(sites.tiles(later)[0].title, "d");
}

#[test]
fn a_moved_tile_keeps_its_place() {
    let mut sites = visited("abcde");
    sites.place(&url("a"), 1, NOW);
    assert_eq!(order(&sites), "eadcb");
    for _ in 0..20 {
        sites.visit(&url("b"), "b", NOW);
    }
    assert_eq!(order(&sites), "baedc");
    // Another tile takes that place, the pinned one makes way.
    sites.place(&url("c"), 1, NOW);
    assert_eq!(order(&sites), "bcaed");
    sites.pin(&url("a"), false, NOW);
    assert_eq!(order(&sites), "bceda");
    sites.place(&url("b"), 99, NOW);
    assert_eq!(sites.tiles(NOW).last().unwrap().title, "b");
}

#[test]
fn a_removed_site_returns_only_when_it_is_added() {
    let mut sites = visited("abc");
    sites.pin(&url("b"), true, NOW);
    sites.remove(&url("b"));
    sites.visit(&url("b"), "b", NOW);
    let mut sites = Sites::from_text(&sites.to_text());
    sites.visit(&url("b"), "b", NOW);
    assert_eq!(order(&sites), "ca");
    // Not even many new sites bring it back.
    for i in 0..500 {
        sites.visit(&url(&format!("x{i}")), "x", NOW);
    }
    sites.visit(&url("b"), "b", NOW);
    assert!(!order(&sites).contains('b'));
    sites.add(&url("b"), "b", NOW);
    assert!(order(&sites).contains('b'));
}

#[test]
fn an_added_site_is_shown_even_on_a_full_page() {
    let mut sites = visited("abcdefghijklmnop");
    assert_eq!(sites.tiles(NOW).len(), TILES);
    sites.add("https://new.example/path", "Z", NOW);
    assert_eq!(sites.tiles(NOW).last().unwrap().url, "https://new.example/path");
    assert_eq!(sites.tiles(NOW).len(), TILES);
}

#[test]
fn a_chosen_name_stays() {
    let mut sites = visited("a");
    sites.rename(&url("a"), "  My\tsite\n");
    sites.visit(&url("a"), "Other", NOW);
    assert_eq!(order(&sites), "My site");
    // Without a name the page decides again.
    sites.rename(&url("a"), " ");
    sites.visit(&url("a"), "Other", NOW);
    assert_eq!(order(&sites), "Other");
}

#[test]
fn everything_survives_a_restart_and_damage() {
    let mut sites = visited("abcd");
    sites.place(&url("a"), 0, NOW);
    sites.rename(&url("c"), "|c|");
    let text = sites.to_text();
    let again = Sites::from_text(&text);
    assert_eq!(again.tiles(NOW), sites.tiles(NOW));
    let damaged = text.replacen("https://b", "\tb", 1) + "\nhttps://half\t0\t0";
    assert_eq!(Sites::from_text(&damaged).tiles(NOW).len(), 3);
    assert!(Sites::from_text("something else").tiles(NOW).is_empty());
}

#[test]
fn deleting_the_history_leaves_only_what_the_user_arranged() {
    let mut sites = visited("abc");
    sites.pin(&url("a"), true, NOW);
    sites.remove(&url("b"));
    sites.forget_visits();
    assert_eq!(order(&sites), "a");
    assert!(sites.take_changed() && !sites.take_changed());
    assert!(!sites.to_text().contains("https://c"));
}
