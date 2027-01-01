//! Shadows of text (CSS Text Decoration 3, section 4). The text is drawn into
//! a mask, which is blurred by three box filters and then coloured. Together
//! they are close to a Gaussian with half the blur radius as its deviation.
use alloc::vec;
use alloc::vec::Vec;

use crate::renderer::DrawKind;

type Rect = (i32, i32, i32, i32);

#[derive(Clone)]
pub(in crate::renderer) struct TextShadow {
    pub color: u32,
    pub blur: i32,
    /// How far the command reaches beyond the text on every side.
    pub margin: i32,
    /// What casts the shadow, in an opaque colour.
    pub text: DrawKind,
}

/// More would only cost time, nothing is left to see of the text.
const MOST_BLUR: i32 = 200;

impl TextShadow {
    pub fn new(color: u32, blur: i32, font_size: crate::style::FontSize, text: DrawKind) -> Self {
        let blur = blur.clamp(0, MOST_BLUR);
        Self { color, blur, margin: super::shadow::reach(blur) + font_size.px() / 4 + 1, text }
    }
}

pub(super) fn paint(
    buf: *mut u32, stride: u32, buf_h: u32, (x, y, w, h): Rect, clip: Rect, shadow: &TextShadow,
) {
    let (x0, y0) = (x.max(clip.0).max(0), y.max(clip.1).max(0));
    let x1 = x.saturating_add(w).min(clip.0.saturating_add(clip.2)).min(stride as i32);
    let y1 = y.saturating_add(h).min(clip.1.saturating_add(clip.3)).min(buf_h as i32);
    if x0 >= x1 || y0 >= y1 || buf.is_null() || shadow.color >> 24 == 0 {
        return;
    }
    // What lies further away has no influence on the visible part.
    let reach = super::shadow::reach(shadow.blur) + 1;
    let (left, top) = (x0 - reach, y0 - reach);
    let (width, height) = ((x1 - x0 + 2 * reach) as usize, (y1 - y0 + 2 * reach) as usize);
    let mut drawn = vec![0u32; width * height];
    super::paint_text(
        &shadow.text, drawn.as_mut_ptr(), width as u32, height as u32, x + shadow.margin - left, y + shadow.margin - top,
    );
    if drawn.iter().all(|&pixel| pixel >> 24 == 0) {
        return;
    }
    let mut mask: Vec<u32> = drawn.iter().map(|&pixel| (pixel >> 24) << 8).collect();
    if shadow.blur > 0 {
        blur_mask(&mut mask, width, height, shadow.blur);
    }
    let opacity = shadow.color >> 24;
    for row in y0..y1 {
        let from = (row - top) as usize * width + reach as usize;
        for (column, &covered) in (x0..x1).zip(&mask[from..]) {
            let alpha = (covered * opacity / 255 + 128) >> 8;
            if alpha > 0 {
                let pixel = alpha.min(255) << 24 | shadow.color & 0x00FF_FFFF;
                unsafe { super::blend_pixel(buf.add(row as usize * stride as usize + column as usize), pixel) };
            }
        }
    }
}

fn blur_mask(mask: &mut [u32], width: usize, height: usize, blur: i32) {
    // Three boxes of this width have the wanted deviation, in 1/256 pixels.
    let size = (((blur as u64 * blur as u64) + 1) << 16).isqrt();
    let mut line = vec![0; width.max(height)];
    for row in mask.chunks_exact_mut(width) {
        if row.iter().any(|&value| value != 0) {
            (0..3).for_each(|_| box_filter(row, &mut line, 1, width, size));
        }
    }
    for column in 0..width {
        (0..3).for_each(|_| box_filter(&mut mask[column..], &mut line, width, height, size));
    }
}

/// The mean over `size` / 256 values around each one, `step` apart.
fn box_filter(values: &mut [u32], line: &mut [u32], step: usize, count: usize, size: u64) {
    for (index, value) in line[..count].iter_mut().enumerate() {
        *value = values[index * step];
    }
    let half = (size - 256) / 2;
    let (whole, part) = ((half / 256) as usize, half % 256);
    let at = |index: usize| line[..count].get(index).copied().unwrap_or(0) as u64;
    let mut sum: u64 = (0..=whole).map(at).sum();
    for index in 0..count {
        let before = if index > whole { at(index - whole - 1) } else { 0 };
        let after = at(index + whole + 1);
        values[index * step] = ((sum * 256 + (before + after) * part) / size) as u32;
        sum = sum + after - if index >= whole { at(index - whole) } else { 0 };
    }
}

#[test]
fn a_blur_keeps_the_sum_and_spreads_evenly() {
    let (width, height) = (61, 61);
    let mut mask = vec![0u32; width * height];
    mask[30 * width + 30] = 255 << 8;
    let whole = u64::from(mask[30 * width + 30]);
    blur_mask(&mut mask, width, height, 6);
    let sum: u64 = mask.iter().map(|&value| u64::from(value)).sum();
    assert!(sum <= whole && sum * 100 > whole * 90, "{sum} of {whole}");
    let at = |x: usize, y: usize| mask[y * width + x];
    assert_eq!((at(27, 30), at(30, 27)), (at(33, 30), at(30, 33)));
    // The deviation is half the blur radius.
    let spread: u64 = (0..width * height).map(|i| u64::from(mask[i]) * (i % width).abs_diff(30).pow(2) as u64).sum();
    let variance = spread * 10 / sum;
    assert!((85..=99).contains(&variance), "{variance}");
}
