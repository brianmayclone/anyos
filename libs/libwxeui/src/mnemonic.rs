//! Windows access-key markers. Offsets refer to UTF-8 bytes in the display
//! string. Keep the source separately for GetWindowText and accessibility.
extern crate alloc;
use alloc::{string::String, vec::Vec};

pub fn parse(source: &str, literal: bool) -> (String, Vec<usize>) {
    if literal || !source.contains('&') {
        return (String::from(source), Vec::new());
    }
    let mut display = String::with_capacity(source.len());
    let mut marks = Vec::new();
    let mut chars = source.chars();
    while let Some(c) = chars.next() {
        if c != '&' {
            display.push(c);
            continue;
        }
        let Some(next) = chars.next() else { break };
        if !matches!(next, '&' | '\r' | '\n' | '\t') {
            marks.push(display.len());
        }
        display.push(next);
    }
    (display, marks)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn escaped_pairs_and_unicode_offsets() {
        let (s, marks) = parse("Ä&&&Öffnen &文 &X&", false);
        assert_eq!(s, "Ä&Öffnen 文 X");
        assert_eq!(marks, [3, 11, 15]);
        for i in marks {
            assert!(s.is_char_boundary(i));
        }
    }
    #[test]
    fn literal_and_line_boundaries() {
        assert_eq!(parse("&OK &&", true), ("&OK &&".into(), Vec::new()));
        assert_eq!(parse("&&&&&\n&\t", false), ("&&\n\t".into(), Vec::new()));
    }
}
