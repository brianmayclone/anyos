//! Restrict lazy CJK font loads to ranges represented by Droid Sans Fallback.
//! The cmap still decides whether the particular character exists.
pub(crate) fn may_cover(ch: char) -> bool {
    matches!(ch as u32,
        0x1100..=0x11ff | // Hangul jamo
        0x3000..=0x33ff | // Punctuation, kana, bopomofo and enclosed letters
        0x3400..=0x4dbf | 0x4e00..=0x9fff | // Han and Extension A
        0xac00 | 0xd7a2..=0xd7a3 | // Only these three precomposed Hangul syllables
        0xf900..=0xfaff | // Compatibility ideographs
        0xfe10..=0xfe1f | 0xfe30..=0xfe6f | 0xff00..=0xffef // Presentation forms
    )
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;
    use crate::font_manager::{draw_string_buf, measure_string};

    #[test]
    fn unrelated_scripts_do_not_probe_the_cjk_face() {
        assert!("AaΩ".chars().all(|c| !may_cover(c)));
        assert!("בजش☰😀".chars().all(|c| !may_cover(c)));
        assert!("日本語中文、あア。ㄊＡ".chars().all(may_cover));
    }

    #[test]
    #[ignore = "requires the staged DroidSansFallbackFull.ttf or ANYOS_CJK_FONT_FILE"]
    fn language_labels_use_distinct_full_width_outlines() {
        for face in [0, 1, 4, 7] {
            for size in [13, 16, 24] {
                let height = measure_string("A", face, size).1;
                for label in ["日本語", "中文", "あア"] {
                    let width = label.chars().count() as u32 * size as u32;
                    assert_eq!(measure_string(label, face, size), (width, height));
                }
                let mut outlines = Vec::new();
                for ch in "日本語中文あア".chars() {
                    let mut pixels = vec![0u32; size as usize * height as usize];
                    draw_string_buf(pixels.as_mut_ptr(), size as u32, height, 0, 0,
                                    u32::MAX, face, size, &ch.to_string());
                    assert!(pixels.iter().any(|&p| p != 0), "blank {ch}");
                    assert!(!outlines.contains(&pixels), "duplicate outline {ch}");
                    outlines.push(pixels);
                }
            }
        }
    }
}
