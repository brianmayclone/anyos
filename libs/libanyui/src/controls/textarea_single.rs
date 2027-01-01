//! A text area with a single line: centred vertically, never scrolled
//! vertically, moved sideways to keep the cursor visible.
use alloc::vec::Vec;

/// Bits of the control state. `SINGLE` turns the others on.
pub const SINGLE: u32 = 4;
pub const CENTER: u32 = 1;
pub const RIGHT: u32 = 2;
pub const PASSWORD: u32 = 8;
pub const UPPER: u32 = 16;
pub const LOWER: u32 = 32;
pub const DIGITS: u32 = 64;

/// What a masked character looks like.
const MASK: &str = "\u{2022}";

pub fn is(state: u32) -> bool {
    state & SINGLE != 0
}

pub fn masked(state: u32) -> bool {
    is(state) && state & PASSWORD != 0
}

pub fn chars(text: &[u8]) -> usize {
    text.iter().filter(|b| **b & 0xc0 != 0x80).count()
}

/// The text as shown for these bytes.
pub fn mask(text: &[u8]) -> Vec<u8> {
    MASK.repeat(chars(text)).into_bytes()
}

/// Input as the field accepts it: one line, in the case that it asks for.
/// `None` when nothing is left.
pub fn accept(state: u32, input: &[u8]) -> Option<Vec<u8>> {
    let line = input.split(|b| matches!(b, b'\n' | b'\r')).next().unwrap_or(&[]);
    let text = core::str::from_utf8(line).ok()?;
    let text = if state & DIGITS != 0 {
        text.chars().filter(char::is_ascii_digit).collect()
    } else if state & UPPER != 0 {
        text.to_uppercase()
    } else if state & LOWER != 0 {
        text.to_lowercase()
    } else {
        alloc::string::String::from(text)
    };
    (!text.is_empty()).then(|| text.into_bytes())
}

/// Longest start of `text` with at most `max` characters.
pub fn shorten(text: &[u8], max: usize) -> &[u8] {
    if text.len() <= max {
        return text;
    }
    // accept() already validated UTF-8. Stop at the first character that
    // does not fit, even when the clipboard contains a much longer line.
    let end = text.iter().enumerate()
        .filter(|(_, byte)| **byte & 0xc0 != 0x80)
        .nth(max)
        .map_or(text.len(), |(index, _)| index);
    &text[..end]
}

/// Sideways shift that shows a cursor at `cursor` pixels.
pub fn shift(old: i32, cursor: i32, text: i32, view: i32) -> i32 {
    let view = view.max(1);
    let shift = if cursor < old {
        cursor
    } else if cursor > old + view {
        cursor - view
    } else {
        old
    };
    shift.clamp(0, (text - view).max(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_becomes_one_line_in_the_wanted_case() {
        assert_eq!(accept(SINGLE | UPPER, "ab\u{e4}1\ncd".as_bytes()).unwrap(), "AB\u{c4}1".as_bytes());
        assert_eq!(accept(SINGLE | DIGITS, b"a1b2").unwrap(), b"12");
        assert_eq!(accept(SINGLE, b"\nabc"), None);
        assert_eq!(shorten("a\u{e4}bc".as_bytes(), 2), "a\u{e4}".as_bytes());
        assert_eq!(mask("a\u{e4}".as_bytes()), "\u{2022}\u{2022}".as_bytes());
    }

    #[test]
    fn paste_limit_counts_characters_after_conversion() {
        let line = accept(SINGLE | UPPER, "ßé界🚲x\nignored".as_bytes()).unwrap();
        for (limit, expected) in ["", "S", "SS", "SSÉ", "SSÉ界", "SSÉ界🚲", "SSÉ界🚲X"].iter().enumerate() {
            assert_eq!(shorten(&line, limit), expected.as_bytes());
        }
        assert_eq!(shorten(&line, usize::MAX), line);
        assert_eq!(shorten(&[], 0), b"");
    }

    #[test]
    fn a_long_suffix_does_not_change_the_prefix() {
        let line = "abcd".repeat(256 * 1024);
        assert_eq!(shorten(line.as_bytes(), 5), b"abcda");
    }

    #[test]
    fn cursor_stays_visible() {
        assert_eq!(shift(0, 50, 60, 100), 0);
        assert_eq!(shift(0, 150, 200, 100), 50);
        assert_eq!(shift(50, 20, 200, 100), 20);
        assert_eq!(shift(80, 60, 60, 100), 0);
    }
}
