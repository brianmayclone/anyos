//! 2D drawing primitives — rectangles, rounded rects, circles.

use crate::compositor::{alpha_blend, corners::arc};

/// Fill a solid or alpha-blended rectangle.
/// Uses pre-clamped bounds and bulk slice::fill() for opaque fills.
pub(crate) fn fill_rect(
    pixels: &mut [u32],
    stride: u32,
    buf_h: u32,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    color: u32,
) {
    let a = (color >> 24) & 0xFF;
    if a == 0 {
        return;
    }
    // Pre-clamp bounds — eliminates per-pixel branch checks
    let x0 = x.max(0) as u32;
    let y0 = y.max(0) as u32;
    let x1 = (x.saturating_add_unsigned(w).max(0) as u32).min(stride);
    let y1 = (y.saturating_add_unsigned(h).max(0) as u32).min(buf_h);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let cw = (x1 - x0) as usize;
    let plen = pixels.len();
    if a >= 255 {
        // Opaque: LLVM vectorizes slice::fill to rep stosd / SSE stores
        for row in y0..y1 {
            let off = (row * stride + x0) as usize;
            if off + cw <= plen {
                pixels[off..off + cw].fill(color);
            }
        }
    } else {
        for row in y0..y1 {
            let off = (row * stride + x0) as usize;
            for col in 0..cw {
                let i = off + col;
                if i < plen {
                    pixels[i] = alpha_blend(color, pixels[i]);
                }
            }
        }
    }
}

/// Fill a rounded rectangle (all four corners rounded).
pub(crate) fn fill_rounded_rect(
    pixels: &mut [u32],
    stride: u32,
    buf_h: u32,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    r: u32,
    color: u32,
) {
    if r == 0 || w < r * 2 || h < r * 2 {
        fill_rect(pixels, stride, buf_h, x, y, w, h, color);
        return;
    }
    // Center body
    if h > r * 2 {
        fill_rect(pixels, stride, buf_h, x, y + r as i32, w, h - r * 2, color);
    }
    // Top and bottom bands
    if w > r * 2 {
        fill_rect(pixels, stride, buf_h, x + r as i32, y, w - r * 2, r, color);
        fill_rect(
            pixels,
            stride,
            buf_h,
            x + r as i32,
            y + h as i32 - r as i32,
            w - r * 2,
            r,
            color,
        );
    }
    for dy in 0..r as i32 {
        let (start, solid) = arc::span(dy, r as i32);
        for py in [y + dy, y + h as i32 - 1 - dy] {
            for dx in start..solid {
                let n = arc::samples(dx, dy, r as i32);
                let a = ((color >> 24) * n + 32) / 64;
                let edge = (color & 0x00ff_ffff) | (a << 24);
                fill_rect(pixels, stride, buf_h, x + dx, py, 1, 1, edge);
                fill_rect(pixels, stride, buf_h, x + w as i32 - 1 - dx, py, 1, 1, edge);
            }
            let run = r - solid as u32;
            fill_rect(pixels, stride, buf_h, x + solid, py, run, 1, color);
            fill_rect(pixels, stride, buf_h, x + (w - r) as i32, py, run, 1, color);
        }
    }
}

/// Draw a 1px outline of a rounded rectangle.
pub(crate) fn draw_rounded_rect_outline(
    pixels: &mut [u32],
    stride: u32,
    buf_h: u32,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    r: u32,
    color: u32,
) {
    if w < 2 || h < 2 {
        return;
    }
    let r = r.min(w / 2).min(h / 2);

    let mut set_px = |px: i32, py: i32| {
        if px >= 0 && py >= 0 && (px as u32) < stride && (py as u32) < buf_h {
            let idx = (py as u32 * stride + px as u32) as usize;
            if idx < pixels.len() {
                pixels[idx] = color;
            }
        }
    };

    // Top edge (between rounded corners)
    for dx in r as i32..(w - r) as i32 {
        set_px(x + dx, y);
    }
    // Bottom edge
    for dx in r as i32..(w - r) as i32 {
        set_px(x + dx, y + h as i32 - 1);
    }
    // Left edge
    for dy in r as i32..(h - r) as i32 {
        set_px(x, y + dy);
    }
    // Right edge
    for dy in r as i32..(h - r) as i32 {
        set_px(x + w as i32 - 1, y + dy);
    }

    // Corner arcs
    let r2x4 = (2 * r as i32) * (2 * r as i32);
    for dy in 0..r {
        let cy = 2 * dy as i32 + 1 - 2 * r as i32;
        let cy2 = cy * cy;
        let mut fill_start = r;
        for dx in 0..r {
            let cx = 2 * dx as i32 + 1 - 2 * r as i32;
            if cx * cx + cy2 <= r2x4 {
                fill_start = dx;
                break;
            }
        }
        let fs = fill_start as i32;
        // Top-left
        set_px(x + fs, y + dy as i32);
        // Top-right
        set_px(x + w as i32 - 1 - fs, y + dy as i32);
        // Bottom-left
        set_px(x + fs, y + h as i32 - 1 - dy as i32);
        // Bottom-right
        set_px(x + w as i32 - 1 - fs, y + h as i32 - 1 - dy as i32);
    }
}

/// Fill rounded rect with only the top corners rounded.
pub(crate) fn fill_rounded_rect_top(
    pixels: &mut [u32],
    stride: u32,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    r: u32,
    color: u32,
) {
    if r == 0 || w < r * 2 {
        let buf_h = h;
        fill_rect(pixels, stride, buf_h + y as u32, x, y, w, h, color);
        return;
    }
    let buf_h = stride; // assume square-ish
                        // Body below rounded top
    if h > r {
        fill_rect(pixels, stride, buf_h, x, y + r as i32, w, h - r, color);
    }
    // Top band
    if w > r * 2 {
        fill_rect(pixels, stride, buf_h, x + r as i32, y, w - r * 2, r, color);
    }
    // Top corners only
    let r2x4 = (2 * r as i32) * (2 * r as i32);
    for dy in 0..r {
        let cy = 2 * dy as i32 + 1 - 2 * r as i32;
        let cy2 = cy * cy;
        let mut fill_start = r;
        for dx in 0..r {
            let cx = 2 * dx as i32 + 1 - 2 * r as i32;
            if cx * cx + cy2 <= r2x4 {
                fill_start = dx;
                break;
            }
        }
        let fill_width = r - fill_start;
        if fill_width > 0 {
            let fs = fill_start as i32;
            fill_rect(
                pixels,
                stride,
                buf_h,
                x + fs,
                y + dy as i32,
                fill_width,
                1,
                color,
            );
            fill_rect(
                pixels,
                stride,
                buf_h,
                x + (w - r) as i32,
                y + dy as i32,
                fill_width,
                1,
                color,
            );
        }
    }
}

/// Linearly interpolate between two ARGB colors.
/// `t` ranges from 0 (returns c0) to `total` (returns c1).
fn lerp_color(c0: u32, c1: u32, t: u32, total: u32) -> u32 {
    if total == 0 {
        return c0;
    }
    let mix = |v0: u32, v1: u32| -> u32 {
        (v0 as i32 + ((v1 as i32 - v0 as i32) * t as i32 / total as i32)) as u32 & 0xFF
    };
    let a = mix((c0 >> 24) & 0xFF, (c1 >> 24) & 0xFF);
    let r = mix((c0 >> 16) & 0xFF, (c1 >> 16) & 0xFF);
    let g = mix((c0 >> 8) & 0xFF, (c1 >> 8) & 0xFF);
    let b = mix(c0 & 0xFF, c1 & 0xFF);
    (a << 24) | (r << 16) | (g << 8) | b
}

/// The title spans the whole window. Write straight alpha, including the
/// transparent outside of the corners when the focus gradient changes.
pub(crate) fn paint_title_gradient(
    pixels: &mut [u32],
    stride: u32,
    height: u32,
    top_color: u32,
    bottom_color: u32,
) {
    if stride == 0 { return; }
    let r = crate::compositor::corners::radius().min(height);
    let denom = height.saturating_sub(1).max(1);
    for (y, row) in pixels.chunks_exact_mut(stride as usize).take(height as usize).enumerate() {
        let color = lerp_color(top_color, bottom_color, y as u32, denom);
        crate::compositor::corners::title_row(row, y as u32, r, color);
    }
}

/// Pixel-aligned title button. Paint each destination once, including
/// the poles. The bounding square exactly matches the click target.
pub(crate) fn fill_disc(
    pixels: &mut [u32],
    stride: u32,
    buf_h: u32,
    left: i32,
    top: i32,
    diameter: u32,
    color: u32,
) {
    let d = diameter as i32;
    for y in 0..d {
        let py = top + y;
        if py < 0 || py >= buf_h as i32 { continue; }
        for x in 0..d {
            let px = left + x;
            if px < 0 || px >= stride as i32 { continue; }
            let n = arc::disc_samples(x, y, d);
            let a = ((color >> 24) * n + 32) / 64;
            if a == 0 { continue; }
            if let Some(dst) = pixels.get_mut((py as u32 * stride + px as u32) as usize) {
                *dst = alpha_blend((a << 24) | (color & 0x00ff_ffff), *dst);
            }
        }
    }
}
