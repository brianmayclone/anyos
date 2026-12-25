//! `line-height: normal` follows the first font of the element.
//! https://www.w3.org/TR/css-inline-3/#line-height-property

use super::font_size::FontSize;
use alloc::sync::Arc;
use alloc::vec::Vec;

use super::{ComputedStyle, FontStyleVal, PseudoStyles};

/// Stands for `normal` among the factors in hundredths.
pub(crate) const NORMAL: i32 = -1;

struct Known {
    family: Option<Arc<str>>,
    weight: u16,
    italic: bool,
    size: FontSize,
    height: i32,
}

/// The heights of one pass. Pages use few fonts on many elements.
#[derive(Default)]
pub(super) struct NormalLines(Vec<Known>);

impl NormalLines {
    /// Compute the line height of a style that names a factor or `normal`.
    pub(super) fn settle(&mut self, style: &mut ComputedStyle) {
        match style.line_height_factor {
            Some(NORMAL) => style.line_height = self.height(style),
            Some(factor) => style.line_height = scaled(style.font_size, factor),
            None => {}
        }
    }

    fn height(&mut self, style: &ComputedStyle) -> i32 {
        let (weight, italic, size) = (style.font_weight.0, style.font_style == FontStyleVal::Italic, style.font_size);
        let same_family = |known: &Known| match (&known.family, &style.font_family) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
            (a, b) => a.is_none() && b.is_none(),
        };
        if let Some(known) = self.0.iter().find(|known| {
            known.size == size && known.weight == weight && known.italic == italic && same_family(known)
        }) {
            return known.height;
        }
        let font = style.font_family.as_deref()
            .and_then(|family| crate::lookup_web_font_variant(family, weight, italic))
            .unwrap_or(0);
        let height = crate::layout::font_metrics(size, font, style.font_weight.is_bold(), italic).0;
        self.0.push(Known { family: style.font_family.clone(), weight, italic, size, height });
        height
    }

    /// Other fonts have arrived since these styles were computed.
    pub(super) fn refresh(&mut self, styles: &mut [ComputedStyle], pseudo: &mut PseudoStyles) {
        for style in styles.iter_mut().filter(|style| style.line_height_factor == Some(NORMAL)) {
            self.settle(style);
        }
        let made = pseudo.before.iter_mut().chain(&mut pseudo.after).flatten()
            .chain(pseudo.parts.values_mut())
            .chain(pseudo.letters.styles.values_mut().map(|(_, style)| style));
        for style in made.filter(|style| style.line_height_factor == Some(NORMAL)) {
            self.settle(Arc::make_mut(style));
        }
    }
}

/// Hundredths of the font size.
pub(super) fn scaled(font_size: FontSize, factor: i32) -> i32 {
    ((font_size.in_hundredths() as i64 * factor as i64 + 5000) / 10_000).clamp(0, i32::MAX as i64) as i32
}
