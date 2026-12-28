//! How wide text is, and how it is shown.

use super::*;

pub(crate) fn resolve_font_id(custom_font_id: u32, bold: bool, italic: bool) -> u32 {
    if crate::is_synthetic_condensed_font_id(custom_font_id) {
        if bold {
            1
        } else if italic {
            3
        } else {
            0
        }
    } else if custom_font_id != 0 {
        custom_font_id
    } else if bold {
        1
    } else if italic {
        3
    } else {
        0
    }
}

pub(crate) fn measure_text(
    text: &str,
    font_size: FontSize,
    custom_font_id: u32,
    bold: bool,
    italic: bool,
) -> (i32, i32) {
    let (width, height) = measure_text_fine(text, font_size, custom_font_id, bold, italic);
    (whole_pixels(width), height)
}

/// Widths of text add up in 1/256 of a pixel and are rounded once.
pub(crate) const FINE: i32 = 256;

pub(crate) fn whole_pixels(fine: i32) -> i32 {
    (fine + FINE / 2).div_euclid(FINE)
}

/// Like `measure_text`, with the width in 1/256 of a pixel.
pub(crate) fn measure_text_fine(
    text: &str,
    font_size: FontSize,
    custom_font_id: u32,
    bold: bool,
    italic: bool,
) -> (i32, i32) {
    let font_id = resolve_font_id(custom_font_id, bold, italic);
    if crate::is_ahem_font_id(font_id) {
        let glyph_count = text.chars().count() as i32;
        let size = font_size.px();
        return (glyph_count * size * FINE, size);
    }
    if font_size.is_zero() {
        return (0, 0);
    }
    let (mut w, h) = libfont_client::measure_fine(font_id, font_size.face(), text);
    let scale = crate::synthetic_font_width_scale_percent(custom_font_id);
    if scale != 100 {
        // Fallback for CSS families such as "Arial Narrow",
        // "sans-serif-condensed" or "Gotham XNarrow" while WOFF2 coverage is
        // still incomplete.  Real condensed faces are typically 70-85% of the
        // regular advance width; 76% keeps dense news navigation bars from
        // overflowing without making ordinary text microscopic.
        w = w * scale / 100;
    }
    (w, h as i32)
}

/// Size of the text in whole pixels, for everything but its letters.
pub(crate) fn font_size_px(style: &ComputedStyle) -> i32 {
    style.font_size.px()
}

pub(crate) fn is_bold(style: &ComputedStyle) -> bool {
    style.font_weight.is_bold()
}

pub(crate) fn is_italic(style: &ComputedStyle) -> bool {
    matches!(style.font_style, FontStyleVal::Italic)
}

/// What `letter-spacing` adds to the width of a text.
pub(crate) fn letter_spacing_extent(spacing: i32, text: &str) -> i32 {
    if spacing == 0 {
        return 0;
    }
    (spacing * text.chars().count() as i32 + 50).div_euclid(100)
}

/// Like `letter_spacing_extent`, in 1/256 of a pixel.
pub(crate) fn letter_spacing_fine(spacing: i32, text: &str) -> i32 {
    if spacing == 0 {
        return 0;
    }
    (spacing as i64 * text.chars().count() as i64 * FINE as i64 / 100) as i32
}

/// Height and distance from the top to the baseline of a text run.
pub(crate) fn font_metrics(font_size: FontSize, custom_font_id: u32, bold: bool, italic: bool) -> (i32, i32) {
    let font_id = resolve_font_id(custom_font_id, bold, italic);
    if font_size.is_zero() {
        return (0, 0);
    }
    let size = font_size.px();
    if crate::is_ahem_font_id(font_id) {
        return (size, (size * 4 + 2) / 5);
    }
    let height = libfont_client::line_height(font_id, font_size.face()) as i32;
    let ascent = libfont_client::ascent(font_id, font_size.face()).map_or(height * 4 / 5, |ascent| ascent as i32);
    (height, ascent)
}

pub(crate) fn measure_collapsed_text_width(
    text: &str,
    font_size: FontSize,
    custom_font_id: u32,
    bold: bool,
    italic: bool,
    letter_spacing: i32,
    word_spacing: i32,
) -> i32 {
    whole_pixels(collapsed_text_width_fine(text, font_size, custom_font_id, bold, italic, letter_spacing, word_spacing))
}

pub(crate) fn collapsed_text_width_fine(
    text: &str,
    font_size: FontSize,
    custom_font_id: u32,
    bold: bool,
    italic: bool,
    letter_spacing: i32,
    word_spacing: i32,
) -> i32 {
    let bytes = text.as_bytes();
    if bytes.is_empty() {
        return 0;
    }

    let mut i = 0;
    let len = bytes.len();
    let mut words = 0usize;
    let mut width = 0i32;

    while i < len {
        while i < len && is_ascii_ws(bytes[i]) {
            i += 1;
        }
        if i >= len {
            break;
        }

        let start = i;
        while i < len && !is_ascii_ws(bytes[i]) {
            i += 1;
        }

        if let Ok(word) = core::str::from_utf8(&bytes[start..i]) {
            let (ww, _) = measure_text_fine(word, font_size, custom_font_id, bold, italic);
            let letter_extra = letter_spacing_fine(letter_spacing, word);
            if words > 0 {
                let (sw, _) = measure_text_fine(" ", font_size, custom_font_id, bold, italic);
                width += sw + word_spacing * FINE + letter_spacing_fine(letter_spacing, " ");
            }
            width += ww + letter_extra;
            words += 1;
        }
    }

    width
}

pub(crate) fn trim_leading_ascii_ws(text: &str) -> &str {
    let bytes = text.as_bytes();
    let mut start = 0usize;
    while start < bytes.len() && is_ascii_ws(bytes[start]) {
        start += 1;
    }
    &text[start..]
}

/// Apply text-transform to a string.
/// The text as it is painted, which is what has to be measured.
pub(crate) fn shown_text<'a>(text: &'a str, style: &ComputedStyle) -> alloc::borrow::Cow<'a, str> {
    match style.text_transform {
        TextTransform::None => text.into(),
        transform => apply_text_transform(text, transform).into(),
    }
}

pub(crate) fn apply_text_transform(text: &str, transform: TextTransform) -> String {
    match transform {
        TextTransform::None => String::from(text),
        TextTransform::Uppercase => {
            let mut out = String::with_capacity(text.len());
            for ch in text.chars() {
                for c in ch.to_uppercase() {
                    out.push(c);
                }
            }
            out
        }
        TextTransform::Lowercase => {
            let mut out = String::with_capacity(text.len());
            for ch in text.chars() {
                for c in ch.to_lowercase() {
                    out.push(c);
                }
            }
            out
        }
        TextTransform::Capitalize => {
            let mut out = String::with_capacity(text.len());
            let mut prev_ws = true;
            for ch in text.chars() {
                if prev_ws && ch.is_alphabetic() {
                    for c in ch.to_uppercase() {
                        out.push(c);
                    }
                } else {
                    out.push(ch);
                }
                prev_ws = ch.is_whitespace();
            }
            out
        }
    }
}
