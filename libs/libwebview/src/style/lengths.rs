use super::font_size::FontSize;
use crate::css::{CssValue, Unit};

use crate::css::deferred::percent_of;
use super::ComputedStyle;

thread_slot!(static VIEWPORT: (i32, i32));

pub(super) fn set_viewport_size(width: i32, height: i32) {
    VIEWPORT.replace(Some((width, height)));
}

pub(crate) fn viewport() -> (i32, i32) {
    VIEWPORT.with_borrow(|size| size.unwrap_or((800, 600)))
}

/// What units refer to besides the font size. Zero stands for unknown.
#[derive(Clone, Copy, Default)]
pub(crate) struct FontBasis {
    /// Line heights of the element being styled and of the root.
    pub(crate) line: i32,
    pub(crate) root_line: i32,
    /// Width of the digit 0 in 1/256 of a pixel.
    pub(crate) zero: i32,
}

thread_slot!(static CONTAINER: (i32, i32));

/// The size of the container around the element being styled, for `cqw` and
/// the like. Without a width there is none.
pub(super) fn set_container(size: (i32, i32)) {
    CONTAINER.replace(Some(size));
}

pub(crate) fn container() -> Option<(i32, i32)> {
    CONTAINER.with_borrow(|size| size.filter(|size| *size != (0, 0)))
}

thread_slot!(static FONT: FontBasis);
thread_slot!(static MEASURED: bool);

/// A length was about to refer to the font itself.
pub(super) fn note_measured() {
    MEASURED.replace(Some(true));
}

/// Whether that happened since the last question.
pub(super) fn take_measured() -> bool {
    MEASURED.replace(None).is_some()
}

pub(super) fn set_font_basis(basis: FontBasis) {
    FONT.replace(Some(basis));
}

pub(crate) fn font_basis() -> FontBasis {
    FONT.with_borrow(|basis| basis.unwrap_or_default())
}

/// Length in whole pixels, to the nearest one. Authors write sixteenths of
/// a rem for exact pixels, which two decimals only come close to.
pub(super) fn resolve_length(val: &CssValue, font_size: FontSize, root_fs: FontSize) -> Option<i32> {
    let (viewport_width, viewport_height) = viewport();
    let (value, times, per) = match val {
        CssValue::Length(v, unit) => match unit {
            Unit::Px => (*v, 1, 100),
            Unit::Em => (*v, font_size.in_hundredths(), 10_000),
            Unit::Rem => (*v, root_fs.in_hundredths(), 10_000),
            Unit::In => (*v, 96, 100),
            Unit::Cm => (*v, 9600, 25400),
            Unit::Mm => (*v, 960, 25400),
            Unit::Pt => (*v, 96, 7200),
            Unit::Pc => (*v, 16, 100),
            Unit::Q => (*v, 96, 10160),
            Unit::Vw => (*v, viewport_width, 10000),
            Unit::Vh => (*v, viewport_height, 10000),
            Unit::Vmin => (*v, viewport_width.min(viewport_height), 10000),
            Unit::Vmax => (*v, viewport_width.max(viewport_height), 10000),
            Unit::Percent | Unit::Fr => return None,
        },
        CssValue::Number(v) | CssValue::Calc(v, _) => (*v, 1, 100),
        _ => return None,
    };
    let scaled = i64::from(value) * i64::from(times);
    let half = if scaled < 0 { -per / 2 } else { per / 2 };
    Some(((scaled + half) / per) as i32)
}

/// Borders are never wider than written, but always visible
/// (CSS Values 4, section 6.2: snapping as a border width).
pub(super) fn resolve_line_width(val: &CssValue, font_size: FontSize, root_fs: FontSize) -> Option<i32> {
    // Allow for the two decimals of the stored value.
    let fine = resolve_fine_length(val, font_size, root_fs)?;
    Some(match fine {
        ..=0 => 0,
        1..100 => 1,
        _ => (fine + 8) / 100,
    })
}

/// A length in font sizes, in hundredths of a pixel like the result.
fn share(factor: i32, size: FontSize) -> i32 {
    let scaled = i64::from(factor) * i64::from(size.in_hundredths());
    ((scaled + 50 * scaled.signum()) / 100) as i32
}

/// Like `resolve_length`, in hundredths of a pixel.
pub(super) fn resolve_fine_length(val: &CssValue, font_size: FontSize, root_fs: FontSize) -> Option<i32> {
    match val {
        CssValue::Length(v, Unit::Px) | CssValue::Calc(v, _) => Some(*v),
        CssValue::Length(v, Unit::Em) => Some(share(*v, font_size)),
        CssValue::Length(v, Unit::Rem) => Some(share(*v, root_fs)),
        _ => resolve_length(val, font_size, root_fs).map(|px| px * 100),
    }
}

fn resolve_margin_calc(calc: (i32, i32), containing_width: i32) -> i32 {
    calc.0 / 100 + percent_of(containing_width, calc.1)
}

pub fn resolve_inset(
    value: Option<i32>,
    calc: Option<(i32, i32)>,
    containing_size: i32,
    has_definite_size: bool,
) -> Option<i32> {
    if let Some((px, pct)) = calc {
        if pct != 0 && !has_definite_size {
            return None;
        }
        return Some(px / 100 + percent_of(containing_size, pct));
    }
    value
}

impl ComputedStyle {
    /// Whether its height or place depends on the height of its parent.
    pub(crate) fn uses_parent_height(&self) -> bool {
        self.height_pct.is_some() || self.mixed.height_calc.is_some() || self.moves_by_parent_height()
    }

    /// Whether it is moved by a share of the height of its parent.
    pub(crate) fn moves_by_parent_height(&self) -> bool {
        let share = |calc: Option<(i32, i32)>| calc.is_some_and(|(_, percent)| percent != 0);
        self.position == super::Position::Relative && (share(self.mixed.top_calc) || share(self.mixed.bottom_calc))
    }
}

pub fn resolve_margins(style: &ComputedStyle, containing_width: i32) -> (i32, i32, i32, i32) {
    let mt = style
        .mixed.margin_top_calc
        .map(|calc| resolve_margin_calc(calc, containing_width))
        .unwrap_or(style.margin_top);
    let mr = style
        .mixed.margin_right_calc
        .map(|calc| resolve_margin_calc(calc, containing_width))
        .unwrap_or(style.margin_right);
    let mb = style
        .mixed.margin_bottom_calc
        .map(|calc| resolve_margin_calc(calc, containing_width))
        .unwrap_or(style.margin_bottom);
    let ml = style
        .mixed.margin_left_calc
        .map(|calc| resolve_margin_calc(calc, containing_width))
        .unwrap_or(style.margin_left);
    (mt, mr, mb, ml)
}

/// A translation as whole pixels and hundredths of a percent.
pub(super) fn parse_transform_translate_component(s: &str, font_size: FontSize) -> (i32, i32) {
    let mut value = crate::css::parse_value(&crate::css::Property::Width, s);
    if let CssValue::ViewportMath(text) = &value {
        let basis = crate::css::MathBasis { viewport: viewport(), font_size, root_font_size: FontSize::MEDIUM };
        value = crate::css::resolve_math(text, basis);
    }
    let percent = match value {
        CssValue::Percentage(pct) | CssValue::Calc(_, pct) => pct,
        _ => 0,
    };
    (resolve_length(&value, font_size, FontSize::MEDIUM).unwrap_or(0), percent)
}

pub(super) fn parse_simple_float(s: &str) -> i32 {
    let s = s.trim();
    let neg = s.starts_with('-');
    let s = if neg { &s[1..] } else { s };
    let mut int_part = 0i32;
    let mut frac = 0i32;
    let mut in_frac = false;
    let mut frac_mul = 10;
    for &b in s.as_bytes() {
        if b == b'.' {
            in_frac = true;
        } else if b.is_ascii_digit() {
            if in_frac {
                if frac_mul <= 100 {
                    frac += (b - b'0') as i32 * (100 / frac_mul);
                    frac_mul *= 10;
                }
            } else {
                int_part = int_part * 10 + (b - b'0') as i32;
            }
        }
    }
    if neg {
        -int_part
    } else {
        int_part
    }
}
