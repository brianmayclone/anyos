//! The command in the question for root: rustc --test --edition=2021 tests/authorization_text.rs
extern crate alloc;
extern crate self as anyos_std;
#[path = "../system/compositor/compositor/src/desktop/authorization/visible_text.rs"]
mod visible_text;
#[path = "../system/compositor/compositor/src/desktop/authorization/purpose.rs"]
mod purpose;

/// The texts in English
pub mod i18n {
    pub fn either(english: &'static str, _: &'static str) -> &'static str {
        english
    }
}
use visible_text::*;

#[test]
fn nothing_is_hidden() {
    assert_eq!(visible("/System/bin/ls -l \"Müller & Söhne\""), "/System/bin/ls -l \"Müller & Söhne\"");
    assert_eq!(visible("a\nb\tc\u{1b}[8m"), "a<U+000A>b<U+0009>c<U+001B>[8m");
    for hidden in ['\u{202e}', '\u{200b}', '\u{2066}', '\u{feff}', '\u{a0}', '\u{3000}', '\u{2028}', '\u{e0041}', '\u{3164}'] {
        assert!(visible(&hidden.to_string()).starts_with("<U+"), "{:x}", hidden as u32);
    }
}

#[test]
fn every_character_is_on_a_line() {
    let fits = |line: &str| line.chars().count() <= 10;
    let text = format!("/System/bin/ls{}; rm -r /", " ".repeat(500));
    let lines = wrap(&text, fits);
    assert_eq!(lines.concat(), text);
    assert!(lines.len() > 50 && lines.iter().all(|line| fits(line)));
    assert_eq!(wrap("a\nb", fits), ["a", "b"]);
    // Even without room there is progress.
    assert_eq!(wrap("abc", |_| false).concat(), "abc");
}
