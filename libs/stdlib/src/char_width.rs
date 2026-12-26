//! Columns that a character takes in a fixed-width font.

/// Determine the display width of a Unicode character.
/// Returns 2 for CJK wide characters, 0 for combining/zero-width, 1 otherwise.
pub fn char_width(c: char) -> u8 {
    let cp = c as u32;
    // Zero-width and combining characters
    if is_combining(c) || cp == 0x200B || cp == 0x200C || cp == 0x200D || cp == 0xFEFF {
        return 0;
    }
    // CJK wide character ranges
    if (cp >= 0x1100 && cp <= 0x115F)   // Hangul Jamo
        || cp == 0x2329 || cp == 0x232A  // Angle brackets
        || (cp >= 0x2E80 && cp <= 0x303E) // CJK Radicals, Kangxi, Ideographic Description, CJK Symbols
        || (cp >= 0x3040 && cp <= 0x33BF) // Hiragana, Katakana, Bopomofo, Hangul Compat Jamo, Kanbun, CJK Strokes
        || (cp >= 0x3400 && cp <= 0x4DBF) // CJK Unified Ext A
        || (cp >= 0x4E00 && cp <= 0xA4CF) // CJK Unified, Yi Syllables/Radicals
        || (cp >= 0xA960 && cp <= 0xA97C) // Hangul Jamo Extended-A
        || (cp >= 0xAC00 && cp <= 0xD7A3) // Hangul Syllables
        || (cp >= 0xF900 && cp <= 0xFAFF) // CJK Compatibility Ideographs
        || (cp >= 0xFE10 && cp <= 0xFE6F) // Vertical forms, CJK Compat Forms, Small Form Variants
        || (cp >= 0xFF01 && cp <= 0xFF60) // Fullwidth Forms
        || (cp >= 0xFFE0 && cp <= 0xFFE6) // Fullwidth Signs
        || is_wide_symbol(c)
        || (cp >= 0x20000 && cp <= 0x2FA1F) // CJK Unified Ext B-F, Compat Supplement
        || (cp >= 0x30000 && cp <= 0x323AF)
    // CJK Unified Ext G-I
    {
        return 2;
    }
    1
}

/// Emoji with East_Asian_Width=Wide (UAX #11). Symbols that are text by default,
/// such as U+2714 or U+1F5A5, take one column.
fn is_wide_symbol(c: char) -> bool {
    matches!(c,
        '\u{231a}'..='\u{231b}' | '\u{23e9}'..='\u{23ec}' | '\u{23f0}' | '\u{23f3}'
        | '\u{25fd}'..='\u{25fe}' | '\u{2614}'..='\u{2615}' | '\u{2648}'..='\u{2653}' | '\u{267f}'
        | '\u{2693}' | '\u{26a1}' | '\u{26aa}'..='\u{26ab}' | '\u{26bd}'..='\u{26be}'
        | '\u{26c4}'..='\u{26c5}' | '\u{26ce}' | '\u{26d4}' | '\u{26ea}' | '\u{26f2}'..='\u{26f3}'
        | '\u{26f5}' | '\u{26fa}' | '\u{26fd}' | '\u{2705}' | '\u{270a}'..='\u{270b}' | '\u{2728}'
        | '\u{274c}' | '\u{274e}' | '\u{2753}'..='\u{2755}' | '\u{2757}' | '\u{2795}'..='\u{2797}'
        | '\u{27b0}' | '\u{27bf}' | '\u{2b1b}'..='\u{2b1c}' | '\u{2b50}' | '\u{2b55}'
        | '\u{1f004}' | '\u{1f0cf}' | '\u{1f18e}' | '\u{1f191}'..='\u{1f19a}' | '\u{1f200}'..='\u{1f265}'
        | '\u{1f300}'..='\u{1f320}' | '\u{1f32d}'..='\u{1f335}' | '\u{1f337}'..='\u{1f37c}'
        | '\u{1f37e}'..='\u{1f393}' | '\u{1f3a0}'..='\u{1f3ca}' | '\u{1f3cf}'..='\u{1f3d3}'
        | '\u{1f3e0}'..='\u{1f3f0}' | '\u{1f3f4}' | '\u{1f3f8}'..='\u{1f43e}' | '\u{1f440}'
        | '\u{1f442}'..='\u{1f4fc}' | '\u{1f4ff}'..='\u{1f53d}' | '\u{1f54b}'..='\u{1f54e}'
        | '\u{1f550}'..='\u{1f567}' | '\u{1f57a}' | '\u{1f595}'..='\u{1f596}' | '\u{1f5a4}'
        | '\u{1f5fb}'..='\u{1f64f}' | '\u{1f680}'..='\u{1f6c5}' | '\u{1f6cc}' | '\u{1f6d0}'..='\u{1f6d2}'
        | '\u{1f6d5}'..='\u{1f6d8}' | '\u{1f6dc}'..='\u{1f6df}' | '\u{1f6eb}'..='\u{1f6ec}'
        | '\u{1f6f4}'..='\u{1f6fc}' | '\u{1f7e0}'..='\u{1f7eb}' | '\u{1f7f0}' | '\u{1f90c}'..='\u{1f93a}'
        | '\u{1f93c}'..='\u{1f945}' | '\u{1f947}'..='\u{1f9ff}' | '\u{1fa70}'..='\u{1fa7c}'
        | '\u{1fa80}'..='\u{1fa8a}' | '\u{1fa8e}'..='\u{1fac6}' | '\u{1fac8}' | '\u{1facd}'..='\u{1fadc}'
        | '\u{1fadf}'..='\u{1faea}' | '\u{1faef}'..='\u{1faf8}'
    )
}

/// Check if a character is a Unicode combining character (zero-width).
pub fn is_combining(c: char) -> bool {
    let cp = c as u32;
    (cp >= 0x0300 && cp <= 0x036F)   // Combining Diacritical Marks
    || (cp >= 0x0483 && cp <= 0x0489) // Cyrillic combining
    || (cp >= 0x0591 && cp <= 0x05BD) // Hebrew combining
    || (cp >= 0x05BF && cp <= 0x05BF)
    || (cp >= 0x05C1 && cp <= 0x05C2)
    || (cp >= 0x05C4 && cp <= 0x05C5)
    || (cp >= 0x05C7 && cp <= 0x05C7)
    || (cp >= 0x0610 && cp <= 0x061A) // Arabic combining
    || (cp >= 0x064B && cp <= 0x065F)
    || cp == 0x0670
    || (cp >= 0x06D6 && cp <= 0x06DC)
    || (cp >= 0x06DF && cp <= 0x06E4)
    || (cp >= 0x06E7 && cp <= 0x06E8)
    || (cp >= 0x06EA && cp <= 0x06ED)
    || (cp >= 0x0730 && cp <= 0x074A) // Syriac combining
    || (cp >= 0x07A6 && cp <= 0x07B0) // Thaana combining
    || (cp >= 0x0900 && cp <= 0x0903) // Devanagari combining
    || (cp >= 0x093A && cp <= 0x094F)
    || (cp >= 0x0951 && cp <= 0x0957)
    || (cp >= 0x0962 && cp <= 0x0963)
    || (cp >= 0x0E31 && cp <= 0x0E31) // Thai combining
    || (cp >= 0x0E34 && cp <= 0x0E3A)
    || (cp >= 0x0E47 && cp <= 0x0E4E)
    || (cp >= 0x1AB0 && cp <= 0x1AFF) // Combining Diacritical Marks Extended
    || (cp >= 0x1DC0 && cp <= 0x1DFF) // Combining Diacritical Marks Supplement
    || (cp >= 0x20D0 && cp <= 0x20FF) // Combining Diacritical Marks for Symbols
    || (cp >= 0xFE00 && cp <= 0xFE0F) // Variation Selectors
    || (cp >= 0xFE20 && cp <= 0xFE2F) // Combining Half Marks
    || (cp >= 0xE0100 && cp <= 0xE01EF) // Variation Selectors Supplement
}

#[cfg(test)]
mod tests {
    use super::char_width;

    #[test]
    fn only_emoji_by_default_are_wide() {
        for c in "✅⭐❌😀🚀🥇🪄漢한".chars() {
            assert_eq!(char_width(c), 2, "{c}");
        }
        for c in "a→✔❤☀🖥🛠🕹│█é".chars() {
            assert_eq!(char_width(c), 1, "{c}");
        }
        assert_eq!((char_width('\u{fe0f}'), char_width('\u{301}'), char_width('\u{200d}')), (0, 0, 0));
    }
}
