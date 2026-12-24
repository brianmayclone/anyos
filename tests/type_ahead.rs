//! Host test: rustc --test --edition=2021 tests/type_ahead.rs
extern crate alloc;
#[path = "../libs/libanyui/src/type_ahead.rs"]
mod type_ahead;
use type_ahead::TypeAhead;

const ROWS: [&str; 7] = ["Belgrad", "Berlin", "Brüssel", "New Salem", "New York", "Zagreb", "Zürich"];

fn typed(text: &str, start: u32, gap: u32) -> Vec<Option<u32>> {
    let (mut keys, mut current, mut now) = (TypeAhead::default(), start, 5000);
    text.chars().map(|c| {
        now += gap;
        let found = keys.find(c, now, current, ROWS.iter().enumerate().map(|(i, r)| (i as u32, *r)));
        current = found.unwrap_or(current);
        found
    }).collect()
}

#[test]
fn a_word_narrows_the_choice() {
    assert_eq!(typed("ber", 5, 100), [Some(0), Some(0), Some(1)]);
    assert_eq!(typed("new y", 0, 100).last(), Some(&Some(4)));
    assert_eq!(typed("ZÜ", 0, 100), [Some(5), Some(6)]);
    assert_eq!(typed("bx", 0, 100), [Some(1), None]);
}

#[test]
fn the_same_letter_goes_on() {
    assert_eq!(typed("bbbb", 5, 100), [Some(0), Some(1), Some(2), Some(0)]);
    // After a pause every letter is a new word.
    assert_eq!(typed("bz", 5, 2000), [Some(0), Some(5)]);
}
