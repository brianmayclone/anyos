//! Additional operands for the worker's LaunchCondition check.
//! Keep property comparisons out of the static ordering and feature passes.
use super::{condition, expr, identifier, Props};
use core::cmp::Ordering;

pub(super) fn evaluate(text: &str, props: &Props) -> Option<bool> {
    // A non-ASCII literal can decide an AND or OR before the general
    // evaluator reaches the other operand. Use PE text ordering throughout.
    if text.is_ascii() {
        if let Some(result) = condition(text, props) {
            return Some(result);
        }
    }
    if text.bytes().any(|b| b.is_ascii_control()) {
        return None;
    }
    expr(text, props, 0, true)
}

fn keyword(s: &str, words: &[&str]) -> bool {
    words.iter().any(|word| s.eq_ignore_ascii_case(word))
}

pub(super) fn property(s: &str) -> bool {
    identifier(s)
        && matches!(s.as_bytes()[0], b'A'..=b'Z' | b'a'..=b'z' | b'_')
        && !keyword(s, &["AND", "OR", "NOT", "XOR", "EQV", "IMP"])
}

// Both operands are strings, even if they look like numbers.
// Match the UTF-16 ordering and limited case fold of msi_condition.h.
pub(super) fn compare(left: &str, right: &str, insensitive: bool) -> Option<Ordering> {
    if left.encode_utf16().count() > 32767 || right.encode_utf16().count() > 32767 {
        return None;
    }
    let fold = |ch| {
        if insensitive && matches!(ch, 0x61..=0x7a | 0xe0..=0xf6 | 0xf8..=0xfe) {
            ch - 32
        } else {
            ch
        }
    };
    Some(
        left.encode_utf16()
            .map(fold)
            .cmp(right.encode_utf16().map(fold)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::borrow::Cow;

    #[test]
    fn launch_property_and_literal_use_the_same_text_order() {
        let mut props = Props::from([
            ("Label", Cow::Borrowed("ä")),
            ("CURRENT", Cow::Borrowed("#10")),
            ("MinVersion", Cow::Borrowed("#10")),
        ]);
        for (text, expected) in [
            (r#"Label ~<> "Ä" AND CURRENT = MinVersion"#, false),
            (r#"Label ~= "Ä" OR CURRENT <> MinVersion"#, true),
        ] {
            assert_eq!(condition(text, &props), None);
            assert_eq!(evaluate(text, &props), Some(expected));
        }
        assert_eq!(
            evaluate(r#"1XOR 0 OR Label ~= "Ä" OR CURRENT <> MinVersion"#, &props),
            None
        );
        props.insert("Label", Cow::Borrowed("𐀀"));
        assert_eq!(
            evaluate("Label < \"\u{e000}\" AND CURRENT = MinVersion", &props),
            Some(true)
        );
    }

    #[test]
    fn launch_property_comparison_uses_known_text() {
        let mut props = Props::from([
            ("Installed", Cow::Borrowed("")),
            ("CURRENT", Cow::Borrowed("#10")),
            ("MinVersion", Cow::Borrowed("#10")),
        ]);
        let guard = "Installed Or (CURRENT >= MinVersion)";
        assert_eq!(condition(guard, &props), None);
        for unknown in ["1XOR 0", "1 EQV 0", "1IMP 0", "Missing"] {
            let text = alloc::format!("{unknown} OR CURRENT = MinVersion");
            assert_eq!(evaluate(&text, &props), None);
        }
        props.insert("Label", Cow::Borrowed("A XOR B"));
        assert_eq!(
            evaluate(r#"Label = "A XOR B" AND CURRENT = MinVersion"#, &props),
            Some(true)
        );
        assert_eq!(evaluate(guard, &props), Some(true));
        props.insert("MinVersion", Cow::Borrowed("#11"));
        assert_eq!(evaluate(guard, &props), Some(false));
        props.insert("CURRENT", Cow::Borrowed("9"));
        props.insert("MinVersion", Cow::Borrowed("10"));
        assert_eq!(evaluate(guard, &props), Some(true));
        assert_eq!(evaluate("CURRENT >= 10", &props), Some(false));
        assert_eq!(evaluate("CURRENT = Missing", &props), None);
        assert_eq!(evaluate("CURRENT >= minversion", &props), None);
        assert_eq!(evaluate("1 XOR 0 AND CURRENT = MinVersion", &props), None);
        assert_eq!(compare("ä", "Ä", true), Some(Ordering::Equal));
        assert_eq!(compare("𐀀", "\u{e000}", false), Some(Ordering::Less));
    }
}
