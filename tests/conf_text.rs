//! rustc --edition 2021 --test tests/conf_text.rs
extern crate alloc;
#[path = "../libs/libconf/src/text.rs"]
mod text;
use text::{escape_value, unescape_value};

#[test]
fn every_value_survives_the_line_protocol() {
    for value in ["", "%empty", "%", "%2", "%zz", "100 %", "a b;c|d%e\r\n", "Küche", "/Users/anna/Straße 1.jpg", "日本 🖥"] {
        let sent = escape_value(value);
        assert!(!sent.contains([' ', ';', '|', '\n', '\r']), "{sent}");
        assert!(!sent.is_empty());
        assert_eq!(unescape_value(&sent), value);
    }
}

#[test]
fn damaged_input_is_not_a_panic() {
    for value in ["%", "%C", "%C3", "%FF%FE", "ü%"] {
        unescape_value(value);
    }
}
