//! Text is presented in display order except for Arabic words. Feed those to
//! the OpenType shaper in logical order, including their marks and joiners.
use super::*;
use alloc::string::String;
use unicode_segmentation::UnicodeSegmentation;
use crate::arabic::arabic_letter;
use rustybuzz::{script, BufferFlags, Direction, Face, GlyphBuffer, ShapePlan, UnicodeBuffer};

/// Plain spans stay intact, including emoji and non-Arabic joiners.
fn spans(mut text: &str) -> impl Iterator<Item = (&str, bool)> {
    core::iter::from_fn(move || {
        if text.is_empty() {
            return None;
        }
        let mut start = None;
        for (i, ch) in text.char_indices() {
            if !arabic_letter(ch) {
                start = None;
                continue;
            }
            let at = *start.get_or_insert(i);
            if matches!(ch, '\u{200c}' | '\u{200d}') {
                continue;
            }
            let end = if at == 0 {
                text[i..].find(|c| !arabic_letter(c)).map_or(text.len(), |j| i + j)
            } else {
                at
            };
            let (part, rest) = text.split_at(end);
            text = rest;
            return Some((part, at == 0));
        }
        Some((core::mem::take(&mut text), false))
    })
}

/// Borrow the font bytes only during shaping. The reusable plan belongs to
/// this exact face and is discarded when the face is unloaded.
fn shape(font: &mut LoadedFont, word: &str) -> Option<GlyphBuffer> {
    let face = Face::from_slice(&font.ttf.data, 0)?;
    let direction = Direction::RightToLeft;
    let script = script::ARABIC;
    let plan = font.arabic_plan.get_or_insert_with(|| {
        Box::new(ShapePlan::new(&face, direction, Some(script), None, &[]))
    });
    let mut buffer = UnicodeBuffer::new();
    buffer.set_direction(direction);
    buffer.set_script(script);
    buffer.set_flags(BufferFlags::REMOVE_DEFAULT_IGNORABLES);
    buffer.push_str(word);
    let glyphs = rustybuzz::shape_with_plan(&face, plan, buffer);
    let count = u32::from(font.ttf.num_glyphs);
    if glyphs.glyph_infos().iter().any(|g| g.glyph_id == 0 || g.glyph_id >= count) {
        return None;
    }
    Some(glyphs)
}

fn arabic(mgr: &mut FontManager, id: u16, size: u16, word: &str) -> Option<(u16, i64, GlyphBuffer)> {
    let first = word.chars().find(|c| c.is_alphabetic())?;
    let (_, face) = mgr.resolve(id, first, false);
    // Keep a word together if a downloaded face covers only part of it.
    for candidate in [Some(face), (face != SYSTEM_FONT_SYMBOLS).then_some(SYSTEM_FONT_SYMBOLS)]
        .into_iter().flatten()
    {
        if let Some(font) = mgr.get_font_mut(candidate) {
            if let Some(glyphs) = shape(font, word) {
                return Some((candidate, font.pen_scale(size), glyphs));
            }
        }
    }
    None
}

/// A font can lack a single letter of an otherwise supported word. In
/// that case use ordinary per-character fallback in *visual* order, keeping
/// marks and joiners attached to their base.
fn fallback_text(word: &str) -> String {
    word.graphemes(true).rev().collect()
}

/// Advance the same pen for width and ink. A painter may return the cached
/// advance of an ordinary glyph. For shaped text the shaper always wins.
pub(super) fn walk<const PAINT: bool>(
    mgr: &mut FontManager,
    id: u16,
    size: u16,
    scale: i64,
    logical_arabic: bool,
    mut text: &str,
    mut paint: impl FnMut(&mut FontManager, u16, u16, i32, i32) -> Option<i32>,
) -> (i32, u32) {
    let mut pen = 0i32;
    let mut max_pen = 0i32;
    let mut lines = 1u32;
    let mut last = None;
    let mut top = 0i32;
    let height = mgr.get_font(id).map_or_else(|| whole_size(size), |ttf| line_height_internal(ttf, size));
    let plain = if !logical_arabic || text.is_ascii() { Some((core::mem::take(&mut text), false)) } else { None };
    for (part, joining) in plain.into_iter().chain(spans(text)) {
        if joining {
            if let Some((face, factor, shaped)) = arabic(mgr, id, size, part) {
                let pixels = |n: i32| scale_units(i64::from(n), factor);
                for (info, pos) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
                    let x = pen.saturating_add(pixels(pos.x_offset));
                    let y = top.saturating_sub(round_pen(pixels(pos.y_offset)));
                    paint(mgr, face, info.glyph_id as u16, x, y);
                    pen = pen.saturating_add(pixels(pos.x_advance));
                }
                last = None;
                continue;
            }
        }
        let fallback = joining.then(|| fallback_text(part));
        let mut chars = drawable_chars(fallback.as_deref().unwrap_or(part));
        while let Some((mut ch, emoji)) = chars.next() {
            if ch == '\n' {
                max_pen = max_pen.max(pen);
                pen = 0;
                last = None;
                lines += 1;
                top = top.saturating_add(height as i32);
                continue;
            }
            if ch == '\t' {
                pen = pen.saturating_add(mgr.tab_advance(id, size));
                last = None;
                continue;
            }
            // Width queries dominate layout. Keep the primary face borrowed
            // for lookup, ligature, kern and advance while no pixels are needed.
            if !PAINT && !emoji {
                if let Some(FontSlot::Loaded(font)) = mgr.fonts.get_mut(id as usize) {
                    let mut gid = font.char_to_glyph_cached(ch as u32);
                    if gid != 0 {
                        if let Some(joined) = font.ligature(gid, &mut chars) {
                            (ch, gid) = (LIGATURE, joined);
                        }
                        if let Some((left, left_gid, face)) = last {
                            if face == id {
                                pen = pen.saturating_add(font.kern((left, left_gid), (ch, gid), scale));
                            }
                        }
                        pen = pen.saturating_add(font.advance(gid, size, scale));
                        last = Some((ch, gid, id));
                        continue;
                    }
                }
            }
            let (mut gid, face) = mgr.resolve(id, ch, emoji);
            if !emoji && face == id && gid != 0 {
                if let Some(joined) = mgr.get_font_mut(face).and_then(|f| f.ligature(gid, &mut chars)) {
                    (ch, gid) = (LIGATURE, joined);
                }
            }
            pen = pen.saturating_add(mgr.kern(last, ch, gid, face, size));
            last = Some((ch, gid, face));
            let advance = paint(mgr, face, gid, pen, top).unwrap_or_else(|| {
                mgr.get_font_mut(face).map_or(0, |f| {
                    f.advance(gid, size, if face == id { scale } else { f.pen_scale(size) })
                })
            });
            pen = pen.saturating_add(advance);
        }
    }
    (max_pen.max(pen), lines.saturating_mul(height))
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;

    #[test]
    fn words_preserve_joiners_and_leave_numbers_alone() {
        let spans: Vec<_> = spans("abc ب\u{200c}ب١٢،لا 42").collect();
        assert_eq!(spans, [
            ("abc ", false), ("ب\u{200c}ب", true), ("١٢،", false), ("لا", true), (" 42", false),
        ]);
    }

    #[test]
    fn fallback_preserves_anchors_and_marks() {
        assert_eq!(fallback_text("سَ\u{0887}م"), "م\u{0887}سَ");
        assert_eq!(fallback_text("ب\u{200c}ت"), "تب\u{200c}");
    }

    #[test]
    fn arabic_widths_match_harfbuzz_on_dejavu_sans() {
        // The font uses 2048 units per em, so 16 px gives two pen units per font unit.
        for (text, units) in [
            ("ببب", 3199), ("لا", 1168), ("سلام", 4206), ("سَلَام", 4206),
            ("العربية", 5597), ("ب\u{200c}ب", 3856),
        ] {
            for id in [SYSTEM_FONT_ID, SYSTEM_FONT_SYMBOLS] {
                assert_eq!(measure_pen(text, id, 16).0, 2 * units, "{text} font {id}");
            }
        }
    }

    #[test]
    fn old_visual_clients_keep_their_unjoined_ink_and_metrics() {
        let face = u32::from(SYSTEM_FONT_SYMBOLS);
        let sample = |id, text: &str| {
            let mut width = 0;
            let mut height = 0;
            let mut buf = vec![0; 128 * 48];
            crate::font_measure_fine(id, 16, text.as_ptr(), text.len() as u32, &mut width, &mut height);
            crate::font_draw_string_buf(buf.as_mut_ptr(), 128, 48, 0, 0, u32::MAX, id, 16,
                text.as_ptr(), text.len() as u32);
            (width, buf)
        };
        let old = sample(face, "بب");
        let new = sample(face | (1 << 16), "بب");
        assert_eq!(old.0, 7712);
        assert!(old == sample(face, "\u{fe8f}\u{fe8f}"));
        assert!(new == sample(face, "\u{fe90}\u{fe91}"));
        assert!(old != new);
    }

    #[test]
    fn arabic_ink_uses_the_visual_glyphs() {
        let render = |text| {
            let mut pixels = vec![0; 256 * 48];
            draw_string_buf(pixels.as_mut_ptr(), 256, 48, 0, 0, u32::MAX, SYSTEM_FONT_SYMBOLS, 24, text);
            pixels
        };
        // Isolated lam-alef, then beh in visual final / medial / initial order.
        for (word, forms) in [("لا", "\u{fefb}"), ("ببب", "\u{fe90}\u{fe92}\u{fe91}")] {
            let pixels = render(word);
            assert!(pixels.iter().any(|&v| v != 0));
            assert!(pixels == render(forms), "{word}");
        }
        assert!(render("بب") != render("ب\u{200c}ب"));
        assert!(render("سَلَام") != render("سلام"));
    }
}
