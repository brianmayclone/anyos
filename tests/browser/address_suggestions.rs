//! rustc --edition 2021 --test tests/browser/address_suggestions.rs
//! What the list below the address bar of Surf offers and asks for.
extern crate alloc;
#[path = "../../apps/surf/src/suggestions/rows.rs"]
mod rows;
use rows::*;

fn page(kind: Kind, text: &str, url: &str) -> Row {
    Row { kind, text: text.into(), url: url.into() }
}

fn offered(typed: &str, searches: &[&str]) -> Vec<String> {
    let pages = [
        page(Kind::Bookmark, "Rezepte für Kuchen", "https://backen.example/kuchen"),
        page(Kind::Visited, "Nachrichten", "https://www.news.example/"),
        page(Kind::Visited, "Kuchen", "http://backen.example/kuchen/"),
        page(Kind::Visited, "Neues Haus", "https://haus.example/"),
    ];
    let searches: Vec<String> = searches.iter().map(|words| words.to_string()).collect();
    rows(typed, pages.into_iter(), &searches).into_iter()
        .map(|row| if row.url.is_empty() { row.text } else { short(&row.url).to_string() }).collect()
}

#[test]
fn pages_come_before_searches() {
    // The address begins with it, then a word of the title.
    assert_eq!(offered("ne", &["netto", "NE", "neu"]), ["news.example", "haus.example", "netto", "neu"]);
    assert_eq!(offered("www.news", &[]), ["news.example"]);
    assert_eq!(offered("kuchen rez", &[]), ["backen.example/kuchen"]);
    // Two bookmarks of one page are one, a middle of a word needs three letters.
    assert_eq!(offered("uchen", &[]), ["backen.example/kuchen"]);
    assert!(offered("uc", &[]).is_empty() && offered("  ", &["a"]).is_empty());
    let many: Vec<String> = (0..20).map(|n| format!("wort {n}")).collect();
    assert_eq!(offered("wort", &many.iter().map(String::as_str).collect::<Vec<_>>()).len(), 9);
}

#[test]
fn only_words_reach_the_engine() {
    for text in ["wetter", "wetter köln", "was ist 3.5 mm klinke?", "c++ buch", "WG-Zimmer", "iPhone 17", "St. Gallen"] {
        assert!(may_ask(text, false), "{text}");
    }
    for text in ["a", "192.168", "10", "example.", "localhost:80", "max@example.org", "C:\\Users", "docs/plan", "~/x", ".ssh",
        "Hunter2!", "Geheim123", "pass Xy7$kkw", "DE89370400440532013000", "0170 12345678", &"x".repeat(31), &"wort ".repeat(20)] {
        assert!(!may_ask(text, false), "{text}");
    }
    assert!(!may_ask("example", true));
}
