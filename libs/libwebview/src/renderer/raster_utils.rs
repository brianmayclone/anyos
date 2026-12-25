use super::raster::{blit_fitted_image, blit_image_buf_clipped, fill_rect_buf};
use super::*;

pub(super) fn resolve_axis_origin(start: i32, size: i32, value: i32, is_percent: bool) -> i32 {
    if is_percent {
        start + (size as i64 * value as i64 / 10000) as i32
    } else {
        start + value
    }
}

pub(super) fn resolve_object_position_offset(free_space: i32, value: i32, is_percent: bool) -> i32 {
    if is_percent {
        (free_space as i64 * value as i64 / 10000) as i32
    } else {
        value
    }
}

pub(super) fn fit_contain_size(dw: i32, dh: i32, src_w: u32, src_h: u32) -> (i32, i32) {
    let sw = src_w as i64;
    let sh = src_h as i64;
    let dw64 = dw as i64;
    let dh64 = dh as i64;
    if sw * dh64 > sh * dw64 {
        (dw, (sh * dw64 / sw).max(1) as i32)
    } else {
        ((sw * dh64 / sh).max(1) as i32, dh)
    }
}

pub(super) fn fit_cover_size(dw: i32, dh: i32, src_w: u32, src_h: u32) -> (i32, i32) {
    let sw = src_w as i64;
    let sh = src_h as i64;
    let dw64 = dw as i64;
    let dh64 = dh as i64;
    if sw * dh64 < sh * dw64 {
        (dw, (sh * dw64 / sw).max(1) as i32)
    } else {
        ((sw * dh64 / sh).max(1) as i32, dh)
    }
}

/// Blit image with object-fit semantics.
pub(super) fn blit_image_scaled(
    buf: *mut u32,
    stride: u32,
    buf_h: u32,
    dx: i32,
    dy: i32,
    dw: i32,
    dh: i32,
    clip: (i32, i32, i32, i32),
    radii: [i32; 4],
    image: &ImageEntry,
    intrinsic_scale: [i32; 2],
    fit: crate::style::ObjectFit,
    pos_x: i32,
    pos_x_is_percent: bool,
    pos_y: i32,
    pos_y_is_percent: bool,
) {
    use crate::style::ObjectFit;
    let (src_w, src_h) = (image.width, image.height);
    if dw <= 0 || dh <= 0 || image.pixels.is_empty() || src_w == 0 || src_h == 0 {
        return;
    }
    // background-size:auto and object-fit:none both use the default
    // sizing algorithm. Without intrinsic dimensions it contains the
    // natural aspect ratio in the available area.
    let fit = if image.extent == Extent::Free {
        ObjectFit::Fill
    } else if image.extent == Extent::Ratio && matches!(fit, ObjectFit::None | ObjectFit::ScaleDown) {
        ObjectFit::Contain
    } else {
        fit
    };
    match fit {
        ObjectFit::Fill => {
            blit_image_buf_clipped(
                buf, stride, buf_h, dx, dy, dw, dh, clip, radii, image,
            );
        }
        ObjectFit::Contain | ObjectFit::ScaleDown => {
            let (fw, fh) = fit_contain_size(dw, dh, src_w, src_h);
            let (fw, fh) = if matches!(fit, ObjectFit::ScaleDown)
                && src_w as i32 <= dw
                && src_h as i32 <= dh
            {
                (src_w as i32, src_h as i32)
            } else {
                (fw, fh)
            };
            let ox = dx + resolve_object_position_offset(dw - fw, pos_x, pos_x_is_percent);
            let oy = dy + resolve_object_position_offset(dh - fh, pos_y, pos_y_is_percent);
            blit_fitted_image(
                buf, stride, buf_h, ox, oy, fw, fh, clip, (dx, dy, dw, dh), radii, image,
            );
        }
        ObjectFit::Cover => {
            let (fw, fh) = fit_cover_size(dw, dh, src_w, src_h);
            let ox = dx + resolve_object_position_offset(dw - fw, pos_x, pos_x_is_percent);
            let oy = dy + resolve_object_position_offset(dh - fh, pos_y, pos_y_is_percent);
            blit_fitted_image(
                buf, stride, buf_h, ox, oy, fw, fh, clip, (dx, dy, dw, dh), radii, image,
            );
        }
        ObjectFit::None => {
            // The source bitmap remains at its intrinsic resolution.
            // Apply the same transform as the sprite's viewport and offset.
            let dimension = |n: u32, scale: i32| {
                (n as i64 * scale as i64 / 1000).clamp(1, i32::MAX as i64) as i32
            };
            let nw = dimension(src_w, intrinsic_scale[0]);
            let nh = dimension(src_h, intrinsic_scale[1]);
            let ox = dx + resolve_object_position_offset(dw - nw, pos_x, pos_x_is_percent);
            let oy = dy + resolve_object_position_offset(dh - nh, pos_y, pos_y_is_percent);
            blit_fitted_image(
                buf, stride, buf_h, ox, oy, nw, nh, clip, (dx, dy, dw, dh), radii, image,
            );
        }
    }
}

#[test]
fn automatic_image_size_distinguishes_svg_coordinates_from_pixel_dimensions() {
    let mut entry = ImageEntry::prepare("icon".into(), alloc::vec![0xff123456; 50*50], 50, 50).unwrap();
    let mut target = [0u32; 32*64];
    for (extent, first_y, end_y) in [(Extent::Fixed, 7, 57), (Extent::Ratio, 16, 48)] {
        target.fill(0);
        entry.extent = extent;
        blit_image_scaled(target.as_mut_ptr(), 32, 64, 0, 0, 32, 64, (0, 0, 32, 64),
            [0; 4], &entry, [1000; 2], crate::style::ObjectFit::None, 5000, true, 5000, true);
        for (index, &pixel) in target.iter().enumerate() {
            assert_eq!(pixel, if (first_y..end_y).contains(&(index / 32)) { 0xff123456 } else { 0 });
        }
    }
}

// ---------------------------------------------------------------------------
// Gradient and shadow helpers
// ---------------------------------------------------------------------------

/// Interpolate a color along a gradient at position `t` (0..10000).
pub(crate) fn interpolate_gradient_color(stops: &[crate::style::GradientStop], t: i32) -> u32 {
    if stops.is_empty() {
        return 0xFF000000;
    }
    if stops.len() == 1 {
        return stops[0].color;
    }

    // Where colors change at once, the later one begins.
    let t = t.clamp(0, 10000);
    let next = stops.partition_point(|stop| stop.position <= t);
    if next == 0 || next == stops.len() {
        return stops[next.saturating_sub(1)].color;
    }
    let (before, after) = (&stops[next - 1], &stops[next]);
    let range = (after.position - before.position) as i64;
    let share = ((t - before.position) as i64 * 255 / range).clamp(0, 255) as u32;
    lerp_color(before.color, after.color, share)
}

/// Linear interpolation between two ARGB colors. `frac` is 0..255.
fn lerp_color(c0: u32, c1: u32, frac: u32) -> u32 {
    let frac = frac.min(255);
    let inv = 255 - frac;
    let (a0, a1) = (c0 >> 24, c1 >> 24);
    let a = (a0 * inv + a1 * frac) / 255;
    if a0 != a1 {
        // Colors are weighted by their opacity (CSS Images 3, section 3.4.2).
        let total = a0 * inv + a1 * frac;
        if total == 0 {
            return 0;
        }
        let part = |shift: u32| (((c0 >> shift) & 0xFF) * a0 * inv + ((c1 >> shift) & 0xFF) * a1 * frac) / total;
        return (a << 24) | (part(16) << 16) | (part(8) << 8) | part(0);
    }
    let r = (((c0 >> 16) & 0xFF) * inv + ((c1 >> 16) & 0xFF) * frac) / 255;
    let g = (((c0 >> 8) & 0xFF) * inv + ((c1 >> 8) & 0xFF) * frac) / 255;
    let b = ((c0 & 0xFF) * inv + (c1 & 0xFF) * frac) / 255;
    (a << 24) | (r << 16) | (g << 8) | b
}

/// Apply an alpha value (0..255) to an existing color.
pub(super) fn alpha_blend(color: u32, alpha: u32) -> u32 {
    let existing_a = (color >> 24) & 0xFF;
    let new_a = (existing_a * alpha / 255).min(255);
    (new_a << 24) | (color & 0x00FFFFFF)
}

/// Darken a color by a percentage (0..100).
pub(super) fn darken_color(color: u32, amount: u32) -> u32 {
    let a = (color >> 24) & 0xFF;
    let r = ((color >> 16) & 0xFF) * (100 - amount) / 100;
    let g = ((color >> 8) & 0xFF) * (100 - amount) / 100;
    let b = (color & 0xFF) * (100 - amount) / 100;
    (a << 24) | (r << 16) | (g << 8) | b
}

/// Lighten a color by a percentage (0..100).
pub(super) fn lighten_color(color: u32, amount: u32) -> u32 {
    let a = (color >> 24) & 0xFF;
    let r = (((color >> 16) & 0xFF) + (255 - ((color >> 16) & 0xFF)) * amount / 100).min(255);
    let g = (((color >> 8) & 0xFF) + (255 - ((color >> 8) & 0xFF)) * amount / 100).min(255);
    let b = ((color & 0xFF) + (255 - (color & 0xFF)) * amount / 100).min(255);
    (a << 24) | (r << 16) | (g << 8) | b
}

// ---------------------------------------------------------------------------
// Dashed / dotted border rendering
// ---------------------------------------------------------------------------

/// Fill a dashed/dotted line pattern within the given rect.
pub(super) fn fill_dashed_buf(
    buf: *mut u32,
    stride: u32,
    buf_h: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    color: u32,
    dash_len: i32,
    gap_len: i32,
    vertical: bool,
) {
    if w <= 0 || h <= 0 || buf.is_null() || dash_len <= 0 {
        return;
    }
    let cycle = dash_len + gap_len;
    if cycle <= 0 {
        return;
    }

    if vertical {
        // Vertical dashed line: iterate along height, fill dash segments.
        let mut pos = 0;
        while pos < h {
            let seg_len = dash_len.min(h - pos);
            if seg_len > 0 {
                fill_rect_buf(buf, stride, buf_h, x, y + pos, w, seg_len, color);
            }
            pos += cycle;
        }
    } else {
        // Horizontal dashed line: iterate along width, fill dash segments.
        let mut pos = 0;
        while pos < w {
            let seg_len = dash_len.min(w - pos);
            if seg_len > 0 {
                fill_rect_buf(buf, stride, buf_h, x + pos, y, seg_len, h, color);
            }
            pos += cycle;
        }
    }
}

// ---------------------------------------------------------------------------
// Trig approximations (no_std)
// ---------------------------------------------------------------------------

/// Sine approximation using Bhaskara I's formula. Input in radians.
pub(crate) fn sin_approx(x: f32) -> f32 {
    // Normalize to [0, 2*PI)
    let pi = core::f32::consts::PI;
    let two_pi = 2.0 * pi;
    let mut a = x % two_pi;
    if a < 0.0 {
        a += two_pi;
    }

    let sign = if a > pi {
        a -= pi;
        -1.0
    } else {
        1.0
    };

    // Bhaskara I approximation for [0, PI]:
    // sin(x) ≈ 16x(PI-x) / (5*PI^2 - 4x(PI-x))
    let num = 16.0 * a * (pi - a);
    let den = 5.0 * pi * pi - 4.0 * a * (pi - a);
    if den.abs() < 0.001 {
        return 0.0;
    }
    sign * num / den
}

/// Cosine approximation: cos(x) = sin(x + PI/2).
pub(crate) fn cos_approx(x: f32) -> f32 {
    sin_approx(x + core::f32::consts::FRAC_PI_2)
}
