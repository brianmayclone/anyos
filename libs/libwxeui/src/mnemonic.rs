//! Windows access-key markers. Offsets refer to UTF-8 bytes in the display
//! string. Keep the source separately for GetWindowText and accessibility.
extern crate alloc;
use alloc::{string::String, vec::Vec};

/// STATIC formatting is independent of whether '&' introduces an access key.
#[derive(Clone, Copy, Default)]
pub struct CaptionStyle {
    pub literal: bool,
    pub wrap: bool,
}

impl CaptionStyle {
    pub fn from_static(style: u32) -> Self {
        // SS_LEFT, SS_CENTER and SS_RIGHT wrap, except for single-line
        // SS_CENTERIMAGE or ellipsis styles. SS_SIMPLE and SS_LEFTNOWORDWRAP
        // are separate control types.
        Self {
            literal: style & 0x80 != 0, // SS_NOPREFIX
            wrap: (style & 0x1f) <= 2 && style & (0x200 | 0xc000) == 0,
        }
    }
}

/// Keep the requested size unless the fallback font clips a multiline
/// caption. Native Label advances by size + 2, then draws the last line
/// at its measured height. Avoid shrinking controls sized for one line.
pub fn fit_label(
    requested: u16,
    height: u32,
    wrap: impl Fn(u16) -> String,
    line_height: impl Fn(u16) -> u32,
) -> (u16, String) {
    const MIN_SIZE: u16 = 10;
    let extent = |text: &str, size: u16| {
        let breaks = text.bytes().filter(|&b| b == b'\n').count() as u32;
        breaks.saturating_mul(u32::from(size) + 2).saturating_add(line_height(size))
    };
    let original = wrap(requested);
    if requested <= MIN_SIZE || !original.contains('\n') || extent(&original, requested) <= height
        || extent("\n", MIN_SIZE) > height
    {
        return (requested, original);
    }
    let mut best = (requested, original);
    let (mut low, mut high) = (MIN_SIZE, requested);
    while low < high {
        let size = low + (high - low) / 2;
        let text = wrap(size);
        if extent(&text, size) <= height {
            best = (size, text);
            low = size + 1;
        } else {
            high = size;
        }
    }
    best
}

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
    fn static_wrap_independent_of_access_keys() {
        for alignment in 0..=2 {
            let plain = CaptionStyle::from_static(alignment | 0x80);
            assert!(plain.wrap);
            assert_eq!(parse("One & Two && Three", plain.literal), ("One & Two && Three".into(), Vec::new()));
            let keyed = CaptionStyle::from_static(alignment);
            assert!(keyed.wrap);
            assert_eq!(parse("One &Two", keyed.literal), ("One Two".into(), alloc::vec![4]));
        }
        for style in [3, 11, 12, 14, 0x200, 0x4000, 0x8000, 0xc000] {
            assert!(!CaptionStyle::from_static(style | 0x80).wrap);
        }
    }
    #[test]
    fn multiline_fits_native_advance_and_measured_last_line() {
        let wrap = |size| String::from(if size < 17 { "one two" } else { "one\ntwo" });
        let metric = |size| u32::from(size) + 3;
        assert_eq!(fit_label(27, 45, wrap, metric), (20, "one\ntwo".into()));
        assert_eq!(fit_label(27, 37, wrap, metric), (16, "one two".into()));
        assert_eq!(fit_label(27, 59, wrap, metric).0, 27);
        assert_eq!(fit_label(27, 20, wrap, metric).0, 27);
        assert_eq!(fit_label(27, 25, |_| "short".into(), metric).0, 27);
        assert_eq!(fit_label(27, 25, |_| "a\nb\nc".into(), metric).0, 27);
    }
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
