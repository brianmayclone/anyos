//! Numbers with units in the fields of an inspector.
extern crate alloc;
#[path = "../libs/libanyui_client/src/inspector/amount.rs"]
mod amount;
use amount::{shown, typed, Range};

#[test]
fn numbers_are_shown_as_people_write_them() {
    assert_eq!(shown(1200, "pt", ','), "12\u{a0}pt");
    assert_eq!(shown(1250, "pt", ','), "12,5\u{a0}pt");
    assert_eq!(shown(125, "cm", '.'), "1.25\u{a0}cm");
    assert_eq!(shown(105, "", '.'), "1.05");
    assert_eq!(shown(-50, "cm", ','), "\u{2212}0,5\u{a0}cm");
}

#[test]
fn typed_numbers() {
    for (text, value) in [
        ("12", 1200), (" 12,5 pt", 1250), ("1.25cm", 125), ("0,05", 5), ("-3", -300), ("\u{2212}0,5\u{a0}cm", -50), ("1,239", 123), (",5", 50),
        ("150%", 15000), ("99999999999999", i32::MAX), ("+2", 200), ("1 250", 125000), ("1\u{202f}250,5 pt", 125050),
    ] {
        assert_eq!(typed(text), Some(value), "{text}");
    }
    for text in ["", "abc", "pt 12", "1,2,3", "1,5 2", "-", ","] {
        assert_eq!(typed(text), None, "{text}");
    }
    for value in [-12345, -5, 0, 7, 50, 100, 99999] {
        assert_eq!(typed(&shown(value, "pt", ',')), Some(value));
    }
}

#[test]
fn buttons_go_to_round_values() {
    let range = Range { least: 100, most: 2000, step: 100 };
    assert_eq!((range.next(1150, true), range.next(1150, false)), (1200, 1100));
    assert_eq!((range.next(1200, true), range.next(1200, false)), (1300, 1100));
    assert_eq!((range.next(2000, true), range.next(100, false)), (2000, 100));
    let signed = Range { least: -500, most: 500, step: 50 };
    assert_eq!((signed.next(-75, true), signed.next(-75, false)), (-50, -100));
}
