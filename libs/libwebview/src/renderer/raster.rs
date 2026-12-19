use alloc::vec;
use alloc::vec::Vec;

use super::raster_utils::{
    alpha_blend, blit_image_scaled, cos_approx, darken_color, fill_dashed_buf,
    fit_contain_size, fit_cover_size,
    interpolate_gradient_color, lighten_color, resolve_object_position_offset, sin_approx,
};
use super::{DrawCmd, DrawKind, ImageCache, MaskLayer, RoundedClip};
use crate::style::{BackgroundImageVal, BackgroundRepeatVal, BackgroundSizeVal};

mod spans;

fn draw_ahem_string_buf(
    buf: *mut u32,
    stride: u32,
    buf_h: u32,
    x: i32,
    y: i32,
    color: u32,
    font_size: u16,
    text: &str,
) {
    let cell = font_size.max(1) as i32;
    let mut cursor_x = x;
    for ch in text.chars() {
        if !ch.is_whitespace() {
            fill_rect_buf(buf, stride, buf_h, cursor_x, y, cell, cell, color);
        }
        cursor_x += cell;
    }
}

fn blend_src_over(dst: u32, src: u32) -> u32 {
    let sa = (src >> 24) & 0xFF;
    if sa == 0 {
        return dst;
    }
    if sa == 255 {
        return src;
    }
    let da = (dst >> 24) & 0xFF;
    let inv = 255 - sa;
    let out_a = sa + da * inv / 255;
    let sr = (src >> 16) & 0xFF;
    let sg = (src >> 8) & 0xFF;
    let sb = src & 0xFF;
    let dr = (dst >> 16) & 0xFF;
    let dg = (dst >> 8) & 0xFF;
    let db = dst & 0xFF;
    let out_r = (sr * sa + dr * inv) / 255;
    let out_g = (sg * sa + dg * inv) / 255;
    let out_b = (sb * sa + db * inv) / 255;
    (out_a << 24) | (out_r << 16) | (out_g << 8) | out_b
}

fn lerp_u32(a: u32, b: u32, t: u32) -> u32 {
    (a * (255 - t) + b * t + 127) / 255
}

fn lerp_argb_premul(a: u32, b: u32, t: u32) -> u32 {
    let aa = (a >> 24) & 0xFF;
    let ba = (b >> 24) & 0xFF;
    let ar = (a >> 16) & 0xFF;
    let ag = (a >> 8) & 0xFF;
    let ab = a & 0xFF;
    let br = (b >> 16) & 0xFF;
    let bg = (b >> 8) & 0xFF;
    let bb = b & 0xFF;

    let out_a = lerp_u32(aa, ba, t);
    if out_a == 0 {
        return 0;
    }

    let ar_pm = ar * aa;
    let ag_pm = ag * aa;
    let ab_pm = ab * aa;
    let br_pm = br * ba;
    let bg_pm = bg * ba;
    let bb_pm = bb * ba;

    let r_pm = lerp_u32(ar_pm, br_pm, t);
    let g_pm = lerp_u32(ag_pm, bg_pm, t);
    let b_pm = lerp_u32(ab_pm, bb_pm, t);
    let r = ((r_pm + out_a / 2) / out_a).min(255);
    let g = ((g_pm + out_a / 2) / out_a).min(255);
    let b = ((b_pm + out_a / 2) / out_a).min(255);
    (out_a << 24) | (r << 16) | (g << 8) | b
}

// Libfont emits straight ARGB. Isolated layers in the renderer use
// premultiplied components, including anti-aliased glyph edges.
fn premultiply_glyphs(cmd: &DrawCmd, pixels: &mut [u32]) {
    if let DrawKind::Text { scale_x_percent: 100, font_id, .. } = &cmd.kind {
        if crate::is_ahem_font_id(*font_id) { return; }
        for pixel in pixels {
            let alpha = *pixel >> 24;
            if alpha < 255 {
                *pixel = (alpha << 24) | (apply_alpha_to_argb(*pixel, alpha) & 0x00ff_ffff);
            }
        }
    }
}

fn draw_scaled_text_buf(
    buf: *mut u32,
    stride: u32,
    buf_h: u32,
    x: i32,
    y: i32,
    color: u32,
    font_id: u32,
    font_size: u16,
    scale_x_percent: i32,
    synthetic_bold: bool,
    text: &str,
) {
    let scale = scale_x_percent.clamp(10, 400);
    let (measured_w, measured_h) = libfont_client::measure(font_id, font_size, text);
    let src_w = (measured_w as i32 + 4).max(1) as u32;
    let src_h = (measured_h.max(font_size as u32) + 4).max(1);
    let mut tmp = vec![0u32; (src_w as usize).saturating_mul(src_h as usize)];
    libfont_client::draw_string_buf(
        tmp.as_mut_ptr(),
        src_w,
        src_h,
        0,
        0,
        color,
        font_id,
        font_size,
        text,
    );
    if synthetic_bold {
        for offset in 1..=synthetic_bold_passes(font_size) {
            libfont_client::draw_string_buf(
                tmp.as_mut_ptr(),
                src_w,
                src_h,
                offset,
                0,
                color,
                font_id,
                font_size,
                text,
            );
        }
    }

    let dst_w = ((src_w as i32 * scale + 50) / 100).max(1);
    let stride_usize = stride as usize;
    let buf_h_i32 = buf_h as i32;
    for dy in 0..(src_h as i32) {
        let out_y = y + dy;
        if out_y < 0 || out_y >= buf_h_i32 {
            continue;
        }
        for dx in 0..dst_w {
            let out_x = x + dx;
            if out_x < 0 || out_x >= stride as i32 {
                continue;
            }
            let src_center = ((dx * 100 + 50) / scale).saturating_sub(1);
            let sx0 = src_center.clamp(0, src_w as i32 - 1) as usize;
            let sx1 = (sx0 + 1).min(src_w as usize - 1);
            let frac = ((dx * 100 + 50) % scale) * 255 / scale;
            let row = dy as usize * src_w as usize;
            let src = lerp_argb_premul(tmp[row + sx0], tmp[row + sx1], frac as u32);
            if (src >> 24) == 0 {
                continue;
            }
            let dst_idx = out_y as usize * stride_usize + out_x as usize;
            unsafe {
                let dst = *buf.add(dst_idx);
                *buf.add(dst_idx) = blend_src_over(dst, src);
            }
        }
    }
}

fn synthetic_bold_passes(font_size: u16) -> i32 {
    match font_size {
        0..=23 => 1,
        24..=55 => 2,
        _ => 3,
    }
}

/// Separable box filter with a sliding window. Each output pixel costs
/// constant work, including for large CSS radii. Read only the current tile.
pub(super) fn blur_backdrop(
    images: &ImageCache,
    cmd: &DrawCmd,
    buf: *mut u32,
    stride: u32,
    height: u32,
    tile_y: i32,
    clip: (i32, i32, i32, i32),
    radius: i32,
    radii: [i32; 4],
) {
    let (x, y, w, h) = clip;
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = x.saturating_add(w).min(stride as i32);
    let y1 = y.saturating_add(h).min(height as i32);
    if buf.is_null() || x1 <= x0 || y1 <= y0 || radius < 1 { return; }
    let top = (y0 - radius).max(0);
    let bottom = y1.saturating_add(radius).min(height as i32);
    let width = (x1 - x0) as usize;
    let mut tmp = vec![0u32; width * (bottom - top) as usize];
    // Four 16-bit lanes hold sums of up to 129 samples without overflow.
    let unpack = |p: u32| {
        (p & 0x00ff00ff) as u64 | (((p >> 8) & 0x00ff00ff) as u64) << 32
    };
    let average = |s: u64, n: i32| {
        let c = |shift: u32| (((s >> shift) as u32 & 65535) + n as u32 / 2) / n as u32;
        c(0) | c(32) << 8 | c(16) << 16 | c(48) << 24
    };
    // The full horizontal pass completes before the output is modified.
    let pixels = unsafe { core::slice::from_raw_parts_mut(buf, stride as usize * height as usize) };
    for row in top..bottom {
        let base = row as usize * stride as usize;
        let src = |col: i32| unpack(pixels[base + col as usize]);
        let mut lo = (x0 - radius).max(0);
        let mut hi = lo;
        let mut sum = 0u64;
        for col in x0..x1 {
            while hi <= col + radius && hi < stride as i32 {
                sum += src(hi);
                hi += 1;
            }
            if lo < col - radius {
                sum -= src(lo);
                lo += 1;
            }
            tmp[(row - top) as usize * width + (col - x0) as usize] = average(sum, hi - lo);
        }
    }
    for col in x0..x1 {
        let src = |row: i32| unpack(tmp[(row - top) as usize * width + (col - x0) as usize]);
        let mut lo = top;
        let mut hi = top;
        let mut sum = 0u64;
        for row in y0..y1 {
            while hi <= row + radius && hi < bottom {
                sum += src(hi);
                hi += 1;
            }
            if lo < row - radius {
                sum -= src(lo);
                lo += 1;
            }
            let doc_y = row + tile_y;
            if !rounded_clips_contain(col, doc_y, &cmd.rounded_clips) { continue; }
            let coverage = rounded_rect_coverage(col, doc_y, cmd.x, cmd.y, cmd.w, cmd.h, radii);
            let weight = combined_mask_alpha(images, col, doc_y, &cmd.masks)
                * cmd.opacity as u32 * coverage / (255 * 4);
            let pixel = &mut pixels[row as usize * stride as usize + col as usize];
            let blurred = average(sum, hi - lo);
            *pixel = if weight == 255 { blurred } else { lerp_argb_premul(*pixel, blurred, weight) };
        }
    }
}

fn rasterize_draw_cmd_basic(
    images: &ImageCache,
    cmd: &DrawCmd,
    buf: *mut u32,
    stride: u32,
    buf_h: u32,
    draw_x: i32,
    draw_y: i32,
    clip: (i32, i32, i32, i32),
) {
    match &cmd.kind {
        DrawKind::BackdropBlur { .. } => return, // handled before scratch allocation
        DrawKind::Rect { color } => {
            fill_rect_buf(buf, stride, buf_h, clip.0, clip.1, clip.2, clip.3, *color);
        }
        DrawKind::RoundedRect { .. } | DrawKind::RoundedBorder { .. } => {
            // The clip can cut through a corner. Keep its radius anchored
            // to the source box, as on the opacity and mask paths.
            spans::paint_solid(
                buf, stride, buf_h, (draw_x, draw_y, cmd.src_w, cmd.src_h), clip, &cmd.kind, None,
            );
        }
        DrawKind::Triangle { color, p0, p1, p2 } => {
            fill_triangle_buf(buf, stride, buf_h, draw_x, draw_y, *color, *p0, *p1, *p2);
        }
        DrawKind::DashedLine {
            color,
            dash_len,
            gap_len,
            vertical,
        } => {
            fill_dashed_buf(
                buf, stride, buf_h, clip.0, clip.1, clip.2, clip.3, *color, *dash_len, *gap_len,
                *vertical,
            );
        }
        DrawKind::LinearGradient { angle_deg, stops } => {
            fill_linear_gradient_buf(
                buf, stride, buf_h, [draw_x, draw_y, cmd.src_w, cmd.src_h], clip, *angle_deg, stops,
            );
        }
        DrawKind::RadialGradient {
            center_x,
            center_y,
            radii_pct,
            stops,
        } => {
            fill_radial_gradient_buf(
                buf,
                stride,
                buf_h,
                [draw_x, draw_y, cmd.src_w, cmd.src_h],
                clip,
                *center_x,
                *center_y,
                *radii_pct,
                stops,
            );
        }
        DrawKind::ConicGradient {
            from_deg,
            center_x,
            center_y,
            stops,
        } => {
            fill_conic_gradient_buf(
                buf, stride, buf_h, clip.0, clip.1, clip.2, clip.3, *from_deg, *center_x,
                *center_y, stops,
            );
        }
        DrawKind::Text {
            color,
            font_id,
            font_size,
            scale_x_percent,
            synthetic_bold,
            text,
        } => {
            #[cfg(feature = "host")]
            if std::env::var_os("SURF_DEBUG_PAINT_TEXT").is_some()
                && draw_y >= -200
                && draw_y < buf_h as i32
                && !text.trim().is_empty()
            {
                eprintln!(
                    "[libwebview] paint text x={} y={} w={} h={} color=0x{:08x} font={} size={} text={:?}",
                    draw_x,
                    draw_y,
                    cmd.src_w,
                    cmd.src_h,
                    color,
                    font_id,
                    font_size,
                    text
                );
            }
            if crate::is_ahem_font_id(*font_id) {
                draw_ahem_string_buf(
                    buf, stride, buf_h, draw_x, draw_y, *color, *font_size, text,
                );
            } else if *scale_x_percent != 100 {
                draw_scaled_text_buf(
                    buf,
                    stride,
                    buf_h,
                    draw_x,
                    draw_y,
                    *color,
                    *font_id,
                    *font_size,
                    *scale_x_percent,
                    *synthetic_bold,
                    text,
                );
            } else {
                libfont_client::draw_string_buf(
                    buf, stride, buf_h, draw_x, draw_y, *color, *font_id, *font_size, text,
                );
                if *synthetic_bold {
                    for offset in 1..=synthetic_bold_passes(*font_size) {
                        libfont_client::draw_string_buf(
                            buf,
                            stride,
                            buf_h,
                            draw_x + offset,
                            draw_y,
                            *color,
                            *font_id,
                            *font_size,
                            text,
                        );
                    }
                }
            }
        }
        DrawKind::Image {
            src,
            radii,
            object_fit,
            object_position_x,
            object_position_x_is_percent,
            object_position_y,
            object_position_y_is_percent,
        } => {
            if let Some(entry) = images.get_ref(src) {
                if !entry.has_pixels() {
                    return;
                }
                blit_image_scaled(
                    buf,
                    stride,
                    buf_h,
                    draw_x,
                    draw_y,
                    cmd.src_w,
                    cmd.src_h,
                    clip,
                    *radii,
                    entry,
                    *object_fit,
                    *object_position_x,
                    *object_position_x_is_percent,
                    *object_position_y,
                    *object_position_y_is_percent,
                );
            } else if src.starts_with("__video_controls_") {
                let size = cmd.src_w.min(cmd.src_h).min(56);
                let x = draw_x + (cmd.src_w - size) / 2;
                let y = draw_y + (cmd.src_h - size) / 2;
                if size >= 12 && x < clip.0 + clip.2 && y < clip.1 + clip.3
                    && x + size > clip.0 && y + size > clip.1 {
                    let icon = play_button(size);
                    blit_image_buf_clipped(buf, stride, buf_h, x, y, size, size, clip, [0; 4], &icon);
                }
            }
        }
    }
}

/// Supersample the circle and triangle together so the play control stays
/// legible over both light and dark page backgrounds.
fn play_button(size: i32) -> super::ImageEntry {
    let mut pixels = Vec::with_capacity((size * size) as usize);
    for y in 0..size {
        for x in 0..size {
            let mut disc = 0u32;
            let mut triangle = 0u32;
            for dy in [1, 3, 5, 7] {
                for dx in [1, 3, 5, 7] {
                    let u = 8 * x + dx - 4 * size;
                    let v = 8 * y + dy - 4 * size;
                    disc += (u * u + v * v <= 16 * size * size) as u32;
                    triangle += (u >= -size && 3 * u + 5 * v.abs() <= 6 * size) as u32;
                }
            }
            let a = (196 * disc + 59 * triangle) / 16;
            let c = 24 + 231 * triangle / 16;
            pixels.push((a << 24) | (c * 0x010101));
        }
    }
    super::ImageEntry::prepare("".into(), pixels, size as u32, size as u32).unwrap()
}

pub(super) fn rasterize_draw_cmd(
    images: &ImageCache,
    cmd: &DrawCmd,
    buf: *mut u32,
    stride: u32,
    buf_h: u32,
    tile_x_start: i32,
    tile_y_start: i32,
    draw_y: i32,
    clip: (i32, i32, i32, i32),
) {
    let Some(rotation) = cmd.rotation else {
        // Masked commands paint into a cropped scratch buffer. Its origin
        // differs on both axes, including for glyphs and scaled images.
        let draw_x = cmd.src_x.saturating_sub(tile_x_start);
        rasterize_draw_cmd_basic(images, cmd, buf, stride, buf_h, draw_x, draw_y, clip);
        return;
    };

    let sw = cmd.src_w.max(0);
    let sh = cmd.src_h.max(0);
    if sw == 0 || sh == 0 {
        return;
    }

    let (cx, cy, cw, ch) = clip;
    if cw <= 0 || ch <= 0 || buf.is_null() {
        return;
    }

    let x0 = cx.max(0);
    let y0 = cy.max(0);
    let x1 = cx.saturating_add(cw).min(stride as i32);
    let y1 = cy.saturating_add(ch).min(buf_h as i32);
    if x0 >= x1 || y0 >= y1 { return; }
    // A solid transformed rectangle (e.g. a rotating indicator) only
    // needs one premultiplied texel, even if its pivot is far off screen.
    let mut scratch = Vec::new();
    let solid = if let DrawKind::Rect { color } = cmd.kind {
        Some(blend_src_over(0, color))
    } else {
        // The basic painter uses the source dimensions and explicit origin.
        // Borrow the command instead of cloning text, URLs and gradient stops.
        let len = (sw as usize).saturating_mul(sh as usize);
        if scratch.try_reserve_exact(len).is_err() {
            return;
        }
        scratch.resize(len, 0u32);
        rasterize_draw_cmd_basic(
            images, cmd, scratch.as_mut_ptr(), sw as u32, sh as u32, 0, 0, (0, 0, sw, sh),
        );
        premultiply_glyphs(cmd, &mut scratch);
        None
    };

    // One inverse map per sample, regardless of transform depth.
    let inverse = rotation.inverse();
    let cpu = |dest: *mut u32, pitch: u32| unsafe {
        for row in 0..(y1-y0) {
            for col in 0..(x1-x0) {
                let (sx, sy) = inverse.map(
                    (tile_x_start + x0 + col) as f32 + 0.5,
                    (tile_y_start + y0 + row) as f32 + 0.5,
                );
                let src_x = floor_f32(sx).saturating_sub(cmd.src_x);
                let src_y = floor_f32(sy).saturating_sub(cmd.src_y);
                if src_x < 0 || src_y < 0 || src_x >= sw || src_y >= sh { continue; }
                let src = solid.unwrap_or_else(|| scratch[src_y as usize * sw as usize + src_x as usize]);
                if src >> 24 != 0 {
                    let pixel = dest.add(row as usize * pitch as usize + col as usize);
                    *pixel = src_over(src, *pixel);
                }
            }
        }
    };
    #[cfg(target_os = "none")]
    if (x1-x0) as i64 * (y1-y0) as i64 >= 65536 {
        let quad = [[0.,0.], [1.,0.], [0.,1.], [1.,1.]].map(|[u,v]| {
            let (px, py) = rotation.map(
                cmd.src_x as f32 + u * sw as f32,
                cmd.src_y as f32 + v * sh as f32,
            );
            let x = (px - (tile_x_start + x0) as f32) / (x1-x0) as f32;
            let y = (py - (tile_y_start + y0) as f32) / (y1-y0) as f32;
            [2. * x - 1., 1. - 2. * y, u, v]
        });
        let dest = unsafe { core::slice::from_raw_parts_mut(buf, stride as usize * buf_h as usize) };
        let (pixels, size) = if solid.is_some() {
            (solid.as_slice(), [1, 1])
        } else {
            (scratch.as_slice(), [sw as u32, sh as u32])
        };
        let brush = super::gpu::Brush::Transform { pixels, size, quad };
        if super::gpu::paint(dest, stride as usize, [x0, y0, x1, y1], brush, cpu) { return; }
    }
    cpu(unsafe { buf.add(y0 as usize * stride as usize + x0 as usize) }, stride);

}

pub(super) fn rasterize_masked_cmd(
    images: &ImageCache,
    cmd: &DrawCmd,
    buf: *mut u32,
    stride: u32,
    buf_h: u32,
    draw_y: i32,
    tile_y_start: i32,
    clip: (i32, i32, i32, i32),
) {
    // A solid primitive under uniform opacity needs neither a scratch
    // surface nor a second traversal. Spatial masks and transformed shapes
    // still require the generic compositing path.
    if cmd.rotation.is_none() && cmd.masks.is_empty() && cmd.rounded_clips.is_empty()
        && spans::paint_solid(
            buf, stride, buf_h, (cmd.x, draw_y, cmd.w, cmd.h), clip, &cmd.kind, Some(cmd.opacity),
        )
    {
        return;
    }
    let (cx, cy, cw, ch) = clip;
    if cw <= 0 || ch <= 0 || stride == 0 || buf_h == 0 {
        return;
    }

    let buf_w = (stride.min(i32::MAX as u32)) as i32;
    let buf_h_i32 = (buf_h.min(i32::MAX as u32)) as i32;
    let clipped_x0 = cx.max(0);
    let clipped_y0 = cy.max(0);
    let clipped_x1 = cx.saturating_add(cw).min(buf_w);
    let clipped_y1 = cy.saturating_add(ch).min(buf_h_i32);
    if clipped_x0 >= clipped_x1 || clipped_y0 >= clipped_y1 {
        return;
    }

    let clipped_w = clipped_x1 - clipped_x0;
    let clipped_h = clipped_y1 - clipped_y0;
    let mut scratch = vec![0u32; (clipped_w as usize).saturating_mul(clipped_h as usize)];
    rasterize_draw_cmd(
        images,
        cmd,
        scratch.as_mut_ptr(),
        clipped_w as u32,
        clipped_h as u32,
        clipped_x0,
        tile_y_start + clipped_y0,
        draw_y - clipped_y0,
        (cmd.x - clipped_x0, draw_y - clipped_y0, cmd.w, cmd.h),
    );
    if cmd.rotation.is_none() {
        premultiply_glyphs(cmd, &mut scratch);
    }
    composite_masked_scratch(
        images,
        buf,
        stride,
        buf_h,
        clipped_x0,
        clipped_y0,
        clipped_w,
        clipped_h,
        tile_y_start,
        &scratch,
        &cmd.masks,
        &cmd.rounded_clips,
        cmd.opacity as u32,
    );
}

fn composite_masked_scratch(
    images: &ImageCache,
    dst: *mut u32,
    stride: u32,
    buf_h: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    tile_y_start: i32,
    scratch: &[u32],
    masks: &[MaskLayer],
    rounded_clips: &[RoundedClip],
    opacity: u32,
) {
    if dst.is_null() || stride == 0 || buf_h == 0 || w <= 0 || h <= 0 {
        return;
    }
    let buf_w = (stride.min(i32::MAX as u32)) as i32;
    let buf_h_i32 = (buf_h.min(i32::MAX as u32)) as i32;
    let col_start = if x < 0 { -x } else { 0 };
    let col_end = w.min(buf_w.saturating_sub(x));
    let row_start = if y < 0 { -y } else { 0 };
    let row_end = h.min(buf_h_i32.saturating_sub(y));
    if col_start >= col_end || row_start >= row_end {
        return;
    }
    unsafe {
        for row in row_start..row_end {
            let dst_row = y + row;
            let base = row as usize * w as usize;
            let dst_offset = dst_row as usize * stride as usize;
            for col in col_start..col_end {
                let src = scratch[base + col as usize];
                let src_a = (src >> 24) & 0xFF;
                if src_a == 0 {
                    continue;
                }
                let doc_x = x + col;
                let doc_y = tile_y_start + dst_row;
                let mut coverage = 4;
                for clip in rounded_clips {
                    let (x, y, w, h) = clip.rect;
                    let (px, py) = clip.local_pixel(doc_x, doc_y);
                    coverage = coverage.min(rounded_rect_coverage(px, py, x, y, w, h, clip.radii));
                    if coverage == 0 { break; }
                }
                if coverage == 0 { continue; }
                let mask_a = combined_mask_alpha(images, doc_x, doc_y, masks) * coverage / 4;
                if mask_a == 0 {
                    continue;
                }
                let combined_a = mask_a * opacity / 255;
                let masked = apply_alpha_to_argb(src, combined_a);
                if (masked >> 24) & 0xFF == 0 {
                    continue;
                }
                let idx = dst_offset + (x + col) as usize;
                let prev = *dst.add(idx);
                *dst.add(idx) = src_over(masked, prev);
            }
        }
    }
}

fn combined_mask_alpha(images: &ImageCache, doc_x: i32, doc_y: i32, masks: &[MaskLayer]) -> u32 {
    let mut alpha = 255u32;
    for mask in masks {
        let (clip_x, clip_y, clip_w, clip_h) = mask.clip_rect;
        if doc_x < clip_x || doc_y < clip_y || doc_x >= clip_x + clip_w || doc_y >= clip_y + clip_h
        {
            return 0;
        }
        alpha = alpha * sample_mask_alpha(images, mask, doc_x, doc_y) / 255;
        if alpha == 0 {
            return 0;
        }
    }
    alpha
}

fn rounded_clips_contain(doc_x: i32, doc_y: i32, clips: &[RoundedClip]) -> bool {
    for clip in clips {
        if !rounded_clip_contains(*clip, doc_x, doc_y) {
            return false;
        }
    }
    true
}

impl RoundedClip {
    #[inline]
    fn local_pixel(&self, x: i32, y: i32) -> (i32, i32) {
        if let Some(inverse) = self.inverse {
            let (u, v) = inverse.map(x as f32 + 0.5, y as f32 + 0.5);
            (floor_f32(u), floor_f32(v))
        } else {
            (x, y)
        }
    }
}

pub(super) fn rounded_clip_contains(clip: RoundedClip, doc_x: i32, doc_y: i32) -> bool {
    let (doc_x, doc_y) = clip.local_pixel(doc_x, doc_y);
    let (x, y, w, h) = clip.rect;
    if w <= 0 || h <= 0 || doc_x < x || doc_y < y || doc_x >= x + w || doc_y >= y + h {
        return false;
    }

    let local_x = doc_x - x;
    let local_y = doc_y - y;
    let max_r = (w.min(h) / 2).max(0);
    let tl = clip.radii[0].clamp(0, max_r);
    let tr = clip.radii[1].clamp(0, max_r);
    let br = clip.radii[2].clamp(0, max_r);
    let bl = clip.radii[3].clamp(0, max_r);

    if tl > 0 && local_x < tl && local_y < tl {
        return inside_corner(local_x, local_y, tl, tl, tl);
    }
    if tr > 0 && local_x >= w - tr && local_y < tr {
        return inside_corner(local_x, local_y, w - tr - 1, tr, tr);
    }
    if br > 0 && local_x >= w - br && local_y >= h - br {
        return inside_corner(local_x, local_y, w - br - 1, h - br - 1, br);
    }
    if bl > 0 && local_x < bl && local_y >= h - bl {
        return inside_corner(local_x, local_y, bl, h - bl - 1, bl);
    }
    true
}

fn inside_corner(px: i32, py: i32, cx: i32, cy: i32, r: i32) -> bool {
    let dx = px - cx;
    let dy = py - cy;
    dx as i64 * dx as i64 + dy as i64 * dy as i64 <= r as i64 * r as i64
}

fn sample_mask_alpha(images: &ImageCache, mask: &MaskLayer, doc_x: i32, doc_y: i32) -> u32 {
    match &mask.image {
        BackgroundImageVal::None => 255,
        BackgroundImageVal::Url(src) => {
            let Some(entry) = images.get_ref(src) else {
                return 0;
            };
            if !entry.has_pixels() {
                return 0;
            }
            let (mx, my, mw, mh) = resolve_mask_image_rect(mask, Some((entry.width, entry.height)));
            if mw <= 0 || mh <= 0 {
                return 0;
            }
            let rel_x = doc_x - mx;
            let rel_y = doc_y - my;
            if !mask_repeats_at(mask.repeat, rel_x, rel_y, mw, mh) {
                return 0;
            }
            let tiled_x = wrap_repeat(rel_x, mw);
            let tiled_y = wrap_repeat(rel_y, mh);
            let sx = ((tiled_x as i64) * entry.width as i64 / mw as i64) as usize;
            let sy = ((tiled_y as i64) * entry.height as i64 / mh as i64) as usize;
            if sx >= entry.width as usize || sy >= entry.height as usize {
                return 0;
            }
            let idx = sy * entry.width as usize + sx;
            if idx >= entry.pixels.len() {
                return 0;
            }
            (entry.pixels[idx] >> 24) & 0xFF
        }
        BackgroundImageVal::LinearGradient { angle_deg, stops } => {
            let (mx, my, mw, mh) = resolve_mask_image_rect(mask, None);
            if mw <= 0 || mh <= 0 {
                return 0;
            }
            let rel_x = doc_x - mx;
            let rel_y = doc_y - my;
            if !mask_repeats_at(mask.repeat, rel_x, rel_y, mw, mh) {
                return 0;
            }
            let tiled_x = wrap_repeat(rel_x, mw);
            let tiled_y = wrap_repeat(rel_y, mh);
            let t = gradient_position(angle_deg, tiled_x, tiled_y, mw, mh);
            (interpolate_gradient_color(stops, t) >> 24) & 0xFF
        }
        BackgroundImageVal::RadialGradient {
            center_x,
            center_y,
            radii_pct,
            stops,
        } => {
            let (mx, my, mw, mh) = resolve_mask_image_rect(mask, None);
            if mw <= 0 || mh <= 0 {
                return 0;
            }
            let rel_x = doc_x - mx;
            let rel_y = doc_y - my;
            if !mask_repeats_at(mask.repeat, rel_x, rel_y, mw, mh) {
                return 0;
            }
            let tiled_x = wrap_repeat(rel_x, mw);
            let tiled_y = wrap_repeat(rel_y, mh);
            let t = radial_gradient_position(
                *center_x, *center_y, *radii_pct, tiled_x, tiled_y, mw, mh,
            );
            (interpolate_gradient_color(stops, t) >> 24) & 0xFF
        }
        BackgroundImageVal::ConicGradient {
            from_deg,
            center_x,
            center_y,
            stops,
        } => {
            let (mx, my, mw, mh) = resolve_mask_image_rect(mask, None);
            if mw <= 0 || mh <= 0 {
                return 0;
            }
            let rel_x = doc_x - mx;
            let rel_y = doc_y - my;
            if !mask_repeats_at(mask.repeat, rel_x, rel_y, mw, mh) {
                return 0;
            }
            let tiled_x = wrap_repeat(rel_x, mw);
            let tiled_y = wrap_repeat(rel_y, mh);
            let cx = ((mw as i64 * *center_x as i64) / 10000) as i32;
            let cy = ((mh as i64 * *center_y as i64) / 10000) as i32;
            let t = conic_gradient_position(*from_deg, tiled_x - cx, tiled_y - cy);
            (interpolate_gradient_color(stops, t) >> 24) & 0xFF
        }
    }
}

fn resolve_mask_image_rect(
    mask: &MaskLayer,
    intrinsic: Option<(u32, u32)>,
) -> (i32, i32, i32, i32) {
    let (ox, oy, ow, oh) = mask.origin_rect;
    let (mw, mh) = match mask.size {
        BackgroundSizeVal::Auto => intrinsic
            .map(|(w, h)| (w as i32, h as i32))
            .unwrap_or((ow.max(1), oh.max(1))),
        BackgroundSizeVal::Cover => intrinsic
            .map(|(w, h)| fit_cover_size(ow.max(1), oh.max(1), w, h))
            .unwrap_or((ow.max(1), oh.max(1))),
        BackgroundSizeVal::Contain => intrinsic
            .map(|(w, h)| fit_contain_size(ow.max(1), oh.max(1), w, h))
            .unwrap_or((ow.max(1), oh.max(1))),
        BackgroundSizeVal::Explicit(w, h) => {
            let (intr_w, intr_h) = intrinsic
                .map(|(iw, ih)| (iw as i32, ih as i32))
                .unwrap_or((ow.max(1), oh.max(1)));
            let rw = if w < 0 {
                if h >= 0 && intr_h > 0 {
                    ((h as i64 * intr_w as i64) / intr_h as i64) as i32
                } else {
                    intr_w
                }
            } else {
                w
            };
            let rh = if h < 0 {
                if w >= 0 && intr_w > 0 {
                    ((w as i64 * intr_h as i64) / intr_w as i64) as i32
                } else {
                    intr_h
                }
            } else {
                h
            };
            (rw.max(1), rh.max(1))
        }
    };
    let free_x = (ow - mw).max(0);
    let free_y = (oh - mh).max(0);
    let px =
        ox + resolve_object_position_offset(free_x, mask.position_x, mask.position_x_is_percent);
    let py =
        oy + resolve_object_position_offset(free_y, mask.position_y, mask.position_y_is_percent);
    (px, py, mw, mh)
}

fn mask_repeats_at(repeat: BackgroundRepeatVal, rel_x: i32, rel_y: i32, w: i32, h: i32) -> bool {
    let repeat_x = matches!(
        repeat,
        BackgroundRepeatVal::Repeat | BackgroundRepeatVal::RepeatX
    );
    let repeat_y = matches!(
        repeat,
        BackgroundRepeatVal::Repeat | BackgroundRepeatVal::RepeatY
    );
    (repeat_x || (rel_x >= 0 && rel_x < w)) && (repeat_y || (rel_y >= 0 && rel_y < h))
}

fn wrap_repeat(pos: i32, len: i32) -> i32 {
    if len <= 0 {
        return 0;
    }
    let mut out = pos % len;
    if out < 0 {
        out += len;
    }
    out
}

fn gradient_position(angle_deg: &i32, x: i32, y: i32, w: i32, h: i32) -> i32 {
    let angle = (*angle_deg as f32).to_radians();
    let dir_x = cos_approx(angle);
    let dir_y = -sin_approx(angle);
    let nx = if w > 1 {
        x as f32 / (w - 1) as f32
    } else {
        0.0
    };
    let ny = if h > 1 {
        y as f32 / (h - 1) as f32
    } else {
        0.0
    };
    let proj = (nx - 0.5) * dir_x + (ny - 0.5) * dir_y;
    (((proj + 0.70710677) / 1.41421354) * 10000.0) as i32
}

fn apply_alpha_to_argb(color: u32, alpha: u32) -> u32 {
    // Scratch pixels are premultiplied. Both opacity and masks attenuate
    // all four channels before the source-over operation.
    let scale = |c: u32| ((c & 255) * alpha + 127) / 255;
    (scale(color >> 24) << 24) | (scale(color >> 16) << 16)
        | (scale(color >> 8) << 8) | scale(color)
}

fn src_over(src: u32, dst: u32) -> u32 {
    let sa = (src >> 24) & 0xFF;
    if sa == 0 {
        return dst;
    }
    if sa >= 255 {
        return src;
    }
    let da = (dst >> 24) & 0xFF;
    let inv_sa = 255 - sa;
    let out_a = sa + (da * inv_sa) / 255;
    let sr = (src >> 16) & 0xFF;
    let sg = (src >> 8) & 0xFF;
    let sb = src & 0xFF;
    let dr = (dst >> 16) & 0xFF;
    let dg = (dst >> 8) & 0xFF;
    let db = dst & 0xFF;
    let out_r = sr + (dr * inv_sa) / 255;
    let out_g = sg + (dg * inv_sa) / 255;
    let out_b = sb + (db * inv_sa) / 255;
    (out_a << 24) | (out_r.min(255) << 16) | (out_g.min(255) << 8) | out_b.min(255)
}

#[inline]
pub(super) fn floor_f32(v: f32) -> i32 {
    let i = v as i32;
    if v < i as f32 {
        i.saturating_sub(1)
    } else {
        i
    }
}

#[inline]
pub(super) fn ceil_f32(v: f32) -> i32 {
    let i = v as i32;
    if v > i as f32 {
        i.saturating_add(1)
    } else {
        i
    }
}

// ═══════════════════════════════════════════════════════════════════════════

/// Fill a rectangle directly in the ARGB pixel buffer with clipping.
/// Parse a CSS color hex value (#RGB, #RRGGBB) into ARGB u32.
/// Parse "YYYY-MM-DD" into (year, month, day).
pub(super) fn parse_date_value(s: &str) -> Option<(u32, u32, u32)> {
    let b = s.as_bytes();
    // Expect at least YYYY-MM-DD (10 chars).
    if b.len() < 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let year = parse_uint(&b[0..4])?;
    let month = parse_uint(&b[5..7])?;
    let day = parse_uint(&b[8..10])?;
    Some((year, month, day))
}

/// Parse "HH:MM" into (hour, minute).
pub(super) fn parse_time_value(s: &str) -> Option<(u32, u32)> {
    let b = s.as_bytes();
    if b.len() < 5 || b[2] != b':' {
        return None;
    }
    let hour = parse_uint(&b[0..2])?;
    let minute = parse_uint(&b[3..5])?;
    Some((hour, minute))
}

fn parse_uint(b: &[u8]) -> Option<u32> {
    let mut n: u32 = 0;
    for &c in b {
        if c < b'0' || c > b'9' {
            return None;
        }
        n = n * 10 + (c - b'0') as u32;
    }
    Some(n)
}

pub fn parse_color_value(s: &str) -> u32 {
    let s = s.trim();
    let hex = if s.starts_with('#') { &s[1..] } else { s };
    let (r, g, b) = match hex.len() {
        3 => {
            let r = hex_nibble(hex.as_bytes()[0]) * 17;
            let g = hex_nibble(hex.as_bytes()[1]) * 17;
            let b = hex_nibble(hex.as_bytes()[2]) * 17;
            (r, g, b)
        }
        6 => {
            let r = hex_nibble(hex.as_bytes()[0]) * 16 + hex_nibble(hex.as_bytes()[1]);
            let g = hex_nibble(hex.as_bytes()[2]) * 16 + hex_nibble(hex.as_bytes()[3]);
            let b = hex_nibble(hex.as_bytes()[4]) * 16 + hex_nibble(hex.as_bytes()[5]);
            (r, g, b)
        }
        _ => (0, 0, 0),
    };
    0xFF000000 | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

fn hex_nibble(c: u8) -> u32 {
    match c {
        b'0'..=b'9' => (c - b'0') as u32,
        b'a'..=b'f' => (c - b'a' + 10) as u32,
        b'A'..=b'F' => (c - b'A' + 10) as u32,
        _ => 0,
    }
}

pub(super) fn fill_rect_buf(
    buf: *mut u32,
    stride: u32,
    buf_h: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    color: u32,
) {
    if w <= 0 || h <= 0 || buf.is_null() {
        return;
    }
    let s = stride as i32;
    let bh = buf_h as i32;

    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + w).min(s);
    let y1 = (y + h).min(bh);
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let cw = (x1 - x0) as usize;
    let alpha = (color >> 24) & 0xFF;
    unsafe {
        for row in y0..y1 {
            let offset = row as usize * stride as usize + x0 as usize;
            let ptr = buf.add(offset);
            if alpha >= 255 {
                // Fast path: 4-pixel unrolled opaque fill.
                let mut i = 0usize;
                let cw4 = cw & !3;
                while i < cw4 {
                    *ptr.add(i) = color;
                    *ptr.add(i + 1) = color;
                    *ptr.add(i + 2) = color;
                    *ptr.add(i + 3) = color;
                    i += 4;
                }
                while i < cw {
                    *ptr.add(i) = color;
                    i += 1;
                }
            } else if alpha > 0 {
                let inv_a = 255 - alpha;
                let sr = (color >> 16) & 0xFF;
                let sg = (color >> 8) & 0xFF;
                let sb = color & 0xFF;
                for i in 0..cw {
                    let dst = *ptr.add(i);
                    let dr = (dst >> 16) & 0xFF;
                    let dg = (dst >> 8) & 0xFF;
                    let db = dst & 0xFF;
                    let r = (sr * alpha + dr * inv_a) / 255;
                    let g = (sg * alpha + dg * inv_a) / 255;
                    let b = (sb * alpha + db * inv_a) / 255;
                    *ptr.add(i) = ((alpha + (dst >> 24) * inv_a / 255) << 24) | (r << 16) | (g << 8) | b;
                }
            }
        }
    }
}

/// Paint only the clipped portion, projecting in the original CSS box.
/// A gradient contributes one command even on pages with very tall panels.
fn fill_linear_gradient_buf(
    buf: *mut u32,
    stride: u32,
    buf_h: u32,
    [x, y, w, h]: [i32; 4],
    (cx, cy, cw, ch): (i32, i32, i32, i32),
    angle: i32,
    stops: &[crate::style::GradientStop],
) {
    if buf.is_null() || w <= 0 || h <= 0 || stops.len() < 2 {
        return;
    }
    let x0 = cx.max(x).max(0);
    let y0 = cy.max(y).max(0);
    let x1 = cx
        .saturating_add(cw)
        .min(x.saturating_add(w))
        .min(stride as i32);
    let y1 = cy
        .saturating_add(ch)
        .min(y.saturating_add(h))
        .min(buf_h as i32);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let angle = angle.rem_euclid(360);
    let opaque = stops.iter().all(|s| s.color >> 24 == 255);
    let width = (x1 - x0) as usize;
    if angle % 90 == 0 {
        // Preserve the established integer rounding at sharp stops.
        let sample = |pos: i32, len: i32| {
            let t = ((pos as i64 * 10000 + len as i64 / 2) / len as i64) as i32;
            let t = if angle == 270 || angle == 0 {
                10000 - t
            } else {
                t
            };
            interpolate_gradient_color(stops, t)
        };
        if angle == 0 || angle == 180 {
            for py in y0..y1 {
                fill_rect_buf(
                    buf,
                    stride,
                    buf_h,
                    x0,
                    py,
                    width as i32,
                    1,
                    sample(py - y, h),
                );
            }
        } else {
            let line: Vec<_> = (x0..x1).map(|px| sample(px - x, w)).collect();
            for py in y0..y1 {
                let row = unsafe { buf.add(py as usize * stride as usize + x0 as usize) };
                if opaque {
                    unsafe {
                        core::ptr::copy_nonoverlapping(line.as_ptr(), row, width);
                    }
                } else {
                    for (i, &color) in line.iter().enumerate() {
                        unsafe {
                            blend_pixel(row.add(i), color);
                        }
                    }
                }
            }
        }
        return;
    }
    // CSS zero degrees points up. Project both axes onto the gradient
    // direction with the two extreme corners at the first and last stops.
    let radians = (angle as f32 - 90.0).to_radians();
    let dx = cos_approx(radians);
    let dy = sin_approx(radians);
    let length = (dx.abs() * w as f32 + dy.abs() * h as f32).max(1.0);
    let (du, dv) = (dx / length, dy / length);
    let u = |px: i32, py: i32| {
        0.5 + ((px - x) as f32 - w as f32 * 0.5) * du + ((py - y) as f32 - h as f32 * 0.5) * dv
    };
    // Small fills and narrow transitions retain exact stop positions.
    // Large smooth gradients use the same nearest-sampled ramp on both paths.
    const SAMPLES: usize = 4096;
    let use_ramp = width * (y1 - y0) as usize >= 16384
        && stops
            .windows(2)
            .all(|p| p[1].position.saturating_sub(p[0].position) >= 128);
    let ramp: Vec<u32> = if use_ramp {
        (0..SAMPLES)
            .map(|i| interpolate_gradient_color(stops, ((2 * i + 1) * 5000 / SAMPLES) as i32))
            .collect()
    } else {
        Vec::new()
    };
    let cpu = |dst: *mut u32, pitch: u32| {
        for py in y0..y1 {
            let row = unsafe { dst.add((py - y0) as usize * pitch as usize) };
            let start = u(x0, py) + (du + dv) * 0.5;
            for i in 0..width {
                let pos = start + i as f32 * du;
                let color = if use_ramp {
                    ramp[((pos * SAMPLES as f32) as usize).min(SAMPLES - 1)]
                } else {
                    interpolate_gradient_color(stops, (pos * 10000.0) as i32)
                };
                unsafe {
                    blend_pixel(row.add(i), color);
                }
            }
        }
    };
    #[cfg(target_os = "none")]
    if use_ramp && width * (y1 - y0) as usize >= 65536 {
        let dest =
            unsafe { core::slice::from_raw_parts_mut(buf, stride as usize * buf_h as usize) };
        let brush = super::gpu::Brush::Linear {
            ramp: &ramp,
            uv: [u(x0, y0), u(x1, y0), u(x0, y1), u(x1, y1)],
            opaque,
        };
        if super::gpu::paint(dest, stride as usize, [x0, y0, x1, y1], brush, cpu) {
            return;
        }
    }
    cpu(
        unsafe { buf.add(y0 as usize * stride as usize + x0 as usize) },
        stride,
    );
}

fn ellipse_component_sq(delta: i64, radius: i64) -> i64 {
    let normalized = delta.abs().min(radius) * 10000 / radius;
    normalized * normalized
}

fn ellipse_position(x_sq: i64, y_sq: i64) -> i32 {
    isqrt_i64(x_sq + y_sq).min(10000) as i32
}

fn fill_radial_gradient_buf(
    buf: *mut u32,
    stride: u32,
    buf_h: u32,
    [x, y, w, h]: [i32; 4],
    (clip_x, clip_y, clip_w, clip_h): (i32, i32, i32, i32),
    center_x: i32,
    center_y: i32,
    radii_pct: Option<[i32; 2]>,
    stops: &[crate::style::GradientStop],
) {
    if w <= 0 || h <= 0 || buf.is_null() || stops.len() < 2 {
        return;
    }
    // Project in the original CSS image rectangle even when painting a
    // clipped layer or one tile of a much larger element.
    let x0 = x.max(clip_x).max(0);
    let y0 = y.max(clip_y).max(0);
    let x1 = x
        .saturating_add(w)
        .min(clip_x.saturating_add(clip_w))
        .min(stride as i32);
    let y1 = y
        .saturating_add(h)
        .min(clip_y.saturating_add(clip_h))
        .min(buf_h as i32);
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let cx = x + ((w as i64 * center_x as i64) / 10000) as i32;
    let cy = y + ((h as i64 * center_y as i64) / 10000) as i32;
    if let Some([rx, ry]) = radii_pct {
        let rx = (w as i64 * rx as i64 / 10000).max(1);
        let ry = (h as i64 * ry as i64 / 10000).max(1);
        // The ramp covers every possible fixed-point position, including
        // hard stops. Only build it when many pixels will reuse each entry.
        let large = (x1 - x0) as i64 * (y1 - y0) as i64 >= 65536;
        let ramp: Vec<u32> = if large {
            (0..=10000)
                .map(|t| interpolate_gradient_color(stops, t))
                .collect()
        } else {
            Vec::new()
        };
        let columns: Vec<i64> = (x0..x1)
            .map(|px| ellipse_component_sq(px as i64 - cx as i64, rx))
            .collect();
        for py in y0..y1 {
            let row = unsafe { buf.add(py as usize * stride as usize + x0 as usize) };
            let y_sq = ellipse_component_sq(py as i64 - cy as i64, ry);
            for (i, &x_sq) in columns.iter().enumerate() {
                let t = ellipse_position(x_sq, y_sq);
                let color = if large {
                    ramp[t as usize]
                } else {
                    interpolate_gradient_color(stops, t)
                };
                unsafe { blend_pixel(row.add(i), color) };
            }
        }
        return;
    }
    let corners = [
        ((x - cx) as i64, (y - cy) as i64),
        ((x + w - cx) as i64, (y - cy) as i64),
        ((x - cx) as i64, (y + h - cy) as i64),
        ((x + w - cx) as i64, (y + h - cy) as i64),
    ];
    let mut radius_sq = 1i64;
    for (dx, dy) in corners {
        radius_sq = radius_sq.max(dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy)));
    }
    let radius = isqrt_i64(radius_sq).max(1);

    let cpu = |dest: *mut u32, pitch: u32| unsafe {
        for py in y0..y1 {
            let dy = (py - cy) as i64;
            let row = dest.add((py-y0) as usize * pitch as usize);
            for px in x0..x1 {
                let dx = (px - cx) as i64;
                let dist = isqrt_i64(dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy)));
                let t = ((dist.saturating_mul(10000)) / radius).min(10000) as i32;
                let color = interpolate_gradient_color(stops, t);
                blend_pixel(row.add((px-x0) as usize), color);
            }
        }
    };
    #[cfg(target_os = "none")]
    if (x1-x0) as i64 * (y1-y0) as i64 >= 65536 {
        let dest = unsafe { core::slice::from_raw_parts_mut(buf, stride as usize * buf_h as usize) };
        let brush = super::gpu::Brush::Radial {
            center: [cx-x0, cy-y0], radius: radius as usize, stops
        };
        if super::gpu::paint(dest, stride as usize, [x0, y0, x1, y1], brush, cpu) { return; }
    }
    cpu(unsafe { buf.add(y0 as usize * stride as usize + x0 as usize) }, stride);

}

fn fill_conic_gradient_buf(
    buf: *mut u32,
    stride: u32,
    buf_h: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    from_deg: i32,
    center_x: i32,
    center_y: i32,
    stops: &[crate::style::GradientStop],
) {
    if w <= 0 || h <= 0 || buf.is_null() || stops.len() < 2 {
        return;
    }
    let s = stride as i32;
    let bh = buf_h as i32;
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + w).min(s);
    let y1 = (y + h).min(bh);
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let cx = x + ((w as i64 * center_x as i64) / 10000) as i32;
    let cy = y + ((h as i64 * center_y as i64) / 10000) as i32;
    unsafe {
        for py in y0..y1 {
            let row = buf.add(py as usize * stride as usize);
            for px in x0..x1 {
                let t = conic_gradient_position(from_deg, px - cx, py - cy);
                let color = interpolate_gradient_color(stops, t);
                blend_pixel(row.add(px as usize), color);
            }
        }
    }
}

fn isqrt_i64(n: i64) -> i64 {
    if n <= 0 {
        return 0;
    }
    // SSE2 is guaranteed by the x86-64 ABI. In this range the nearest
    // representable double cannot round across an integer boundary.
    #[cfg(target_arch = "x86_64")]
    if n < (1 << 48) {
        unsafe {
            use core::arch::x86_64::{_mm_cvtsd_f64, _mm_set_sd, _mm_sqrt_sd};
            let v = _mm_set_sd(n as f64);
            return _mm_cvtsd_f64(_mm_sqrt_sd(v, v)) as i64;
        }
    }
    let mut x = n;
    let mut y = 1 + (x - 1) / 2;
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

fn conic_gradient_position(from_deg: i32, rel_x: i32, rel_y: i32) -> i32 {
    // CSS conic gradients start at the top and rotate clockwise.  Avoid libm
    // atan2 here so the renderer stays portable in the freestanding anyOS
    // build; this piecewise approximation is smooth enough for UI glows.
    let mut deg = atan2_deg_approx(rel_x, -rel_y) - from_deg;
    deg %= 360;
    if deg < 0 {
        deg += 360;
    }
    ((deg as i64 * 10000) / 360) as i32
}

fn atan2_deg_approx(y: i32, x: i32) -> i32 {
    if x == 0 && y == 0 {
        return 0;
    }
    let ax = x.abs();
    let ay = y.abs();
    let base = if ax >= ay {
        if ax == 0 {
            0
        } else {
            (ay * 45) / ax
        }
    } else if ay == 0 {
        90
    } else {
        90 - (ax * 45) / ay
    };

    match (x >= 0, y >= 0) {
        (true, true) => base,
        (false, true) => 180 - base,
        (false, false) => 180 + base,
        (true, false) => 360 - base,
    }
}

fn radial_gradient_position(
    center_x: i32,
    center_y: i32,
    radii_pct: Option<[i32; 2]>,
    rel_x: i32,
    rel_y: i32,
    w: i32,
    h: i32,
) -> i32 {
    let cx = ((w as i64 * center_x as i64) / 10000) as i32;
    let cy = ((h as i64 * center_y as i64) / 10000) as i32;
    if let Some([rx, ry]) = radii_pct {
        return ellipse_position(
            ellipse_component_sq(
                rel_x as i64 - cx as i64,
                (w as i64 * rx as i64 / 10000).max(1),
            ),
            ellipse_component_sq(
                rel_y as i64 - cy as i64,
                (h as i64 * ry as i64 / 10000).max(1),
            ),
        );
    }
    let corners = [
        (-cx as i64, -cy as i64),
        ((w - cx) as i64, -cy as i64),
        (-cx as i64, (h - cy) as i64),
        ((w - cx) as i64, (h - cy) as i64),
    ];
    let mut radius_sq = 1i64;
    for (dx, dy) in corners {
        radius_sq = radius_sq.max(dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy)));
    }
    let radius = isqrt_i64(radius_sq).max(1);
    let dx = (rel_x - cx) as i64;
    let dy = (rel_y - cy) as i64;
    let dist = isqrt_i64(dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy)));
    ((dist.saturating_mul(10000)) / radius).min(10000) as i32
}

unsafe fn blend_pixel(ptr: *mut u32, color: u32) {
    let alpha = (color >> 24) & 0xFF;
    if alpha >= 255 {
        *ptr = color;
    } else if alpha > 0 {
        let inv_a = 255 - alpha;
        let dst = *ptr;
        let sr = (color >> 16) & 0xFF;
        let sg = (color >> 8) & 0xFF;
        let sb = color & 0xFF;
        let dr = (dst >> 16) & 0xFF;
        let dg = (dst >> 8) & 0xFF;
        let db = dst & 0xFF;
        let r = (sr * alpha + dr * inv_a) / 255;
        let g = (sg * alpha + dg * inv_a) / 255;
        let b = (sb * alpha + db * inv_a) / 255;
        *ptr = ((alpha + (dst >> 24) * inv_a / 255) << 24) | (r << 16) | (g << 8) | b;
    }
}

fn fill_triangle_buf(
    buf: *mut u32,
    stride: u32,
    buf_h: u32,
    x: i32,
    y: i32,
    color: u32,
    p0: (i32, i32),
    p1: (i32, i32),
    p2: (i32, i32),
) {
    if buf.is_null() {
        return;
    }
    let min_x = x + p0.0.min(p1.0).min(p2.0);
    let max_x = x + p0.0.max(p1.0).max(p2.0);
    let min_y = y + p0.1.min(p1.1).min(p2.1);
    let max_y = y + p0.1.max(p1.1).max(p2.1);
    if max_x <= min_x || max_y <= min_y {
        return;
    }

    let s = stride as i32;
    let bh = buf_h as i32;
    let x0 = min_x.max(0);
    let y0 = min_y.max(0);
    let x1 = max_x.min(s - 1);
    let y1 = max_y.min(bh - 1);
    if x0 > x1 || y0 > y1 {
        return;
    }

    let a = (x + p0.0, y + p0.1);
    let b = (x + p1.0, y + p1.1);
    let c = (x + p2.0, y + p2.1);
    let area = edge_fn(a, b, c);
    if area == 0 {
        return;
    }

    unsafe {
        for py in y0..=y1 {
            let row = py as usize * stride as usize;
            for px in x0..=x1 {
                let p = (px, py);
                let w0 = edge_fn(b, c, p);
                let w1 = edge_fn(c, a, p);
                let w2 = edge_fn(a, b, p);
                let inside = if area > 0 {
                    w0 >= 0 && w1 >= 0 && w2 >= 0
                } else {
                    w0 <= 0 && w1 <= 0 && w2 <= 0
                };
                if !inside {
                    continue;
                }
                let idx = row + px as usize;
                let alpha = (color >> 24) & 0xFF;
                if alpha >= 255 {
                    *buf.add(idx) = color;
                } else if alpha > 0 {
                    let dst = *buf.add(idx);
                    *buf.add(idx) = blend_src_over(dst, color);
                }
            }
        }
    }
}

#[inline]
fn edge_fn(a: (i32, i32), b: (i32, i32), p: (i32, i32)) -> i32 {
    (p.0 - a.0) * (b.1 - a.1) - (p.1 - a.1) * (b.0 - a.0)
}

/// Blit image pixels into the buffer with scaling and clipping.
fn blit_image_buf(
    buf: *mut u32,
    stride: u32,
    buf_h: u32,
    dx: i32,
    dy: i32,
    dw: i32,
    dh: i32,
    src: &[u32],
    src_w: u32,
    src_h: u32,
) {
    if dw <= 0 || dh <= 0 || src.is_empty() || src_w == 0 || src_h == 0 || buf.is_null() {
        return;
    }
    let s = stride as i32;
    let bh = buf_h as i32;

    let x0 = dx.max(0);
    let y0 = dy.max(0);
    let x1 = (dx + dw).min(s);
    let y1 = (dy + dh).min(bh);
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    unsafe {
        for row in y0..y1 {
            let sy = ((row - dy) as u64 * src_h as u64 / dh as u64) as usize;
            if sy >= src_h as usize {
                continue;
            }
            let dst_offset = row as usize * stride as usize;
            let src_row = sy * src_w as usize;
            for col in x0..x1 {
                let sx = ((col - dx) as u64 * src_w as u64 / dw as u64) as usize;
                if sx >= src_w as usize {
                    continue;
                }
                let src_idx = src_row + sx;
                if src_idx >= src.len() {
                    continue;
                }
                let pixel = src[src_idx];
                let alpha = (pixel >> 24) & 0xFF;
                let dst_idx = dst_offset + col as usize;
                if alpha >= 255 {
                    *buf.add(dst_idx) = pixel;
                } else if alpha > 0 {
                    let dst = *buf.add(dst_idx);
                    let inv_a = 255 - alpha;
                    let r = (((pixel >> 16) & 0xFF) * alpha + ((dst >> 16) & 0xFF) * inv_a) / 255;
                    let g = (((pixel >> 8) & 0xFF) * alpha + ((dst >> 8) & 0xFF) * inv_a) / 255;
                    let b = ((pixel & 0xFF) * alpha + (dst & 0xFF) * inv_a) / 255;
                    *buf.add(dst_idx) = ((alpha + (dst >> 24) * inv_a / 255) << 24) | (r << 16) | (g << 8) | b;
                }
            }
        }
    }
}

pub(super) fn blit_image_buf_clipped(
    buf: *mut u32,
    stride: u32,
    buf_h: u32,
    dx: i32,
    dy: i32,
    dw: i32,
    dh: i32,
    clip: (i32, i32, i32, i32),
    radii: [i32; 4],
    image: &super::ImageEntry,
) {
    let (src, src_w, src_h) = (&image.pixels, image.width, image.height);
    if dw <= 0 || dh <= 0 || src.is_empty() || src_w == 0 || src_h == 0 || buf.is_null() {
        return;
    }
    let s = stride as i32;
    let bh = buf_h as i32;
    let (clip_x, clip_y, clip_w, clip_h) = clip;
    let x0 = dx.max(clip_x).max(0);
    let y0 = dy.max(clip_y).max(0);
    let x1 = (dx + dw).min(clip_x + clip_w).min(s);
    let y1 = (dy + dh).min(clip_y + clip_h).min(bh);
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let radius = radii.iter().copied().max().unwrap_or(0)
        .clamp(0, dw.min(dh).saturating_add(1) / 2);
    let cpu = |dest: *mut u32, pitch: u32| unsafe {
        // The source columns are identical for every row of this tile.
        // Precompute the mapping once for scaled image draws.
        let columns = if dw == src_w as i32 {
            Vec::new()
        } else {
            (x0..x1).map(|col| ((col - dx) as u64 * src_w as u64 / dw as u64) as usize).collect()
        };
        for row in y0..y1 {
            let sy = ((row - dy) as u64 * src_h as u64 / dh as u64) as usize;
            let start = sy * src_w as usize;
            let Some(source) = src.get(start..start + src_w as usize) else { continue; };
            let output = core::slice::from_raw_parts_mut(
                dest.add((row - y0) as usize * pitch as usize), (x1-x0) as usize);
            // The center has full coverage, including all rows between
            // the corners. Only the two edge spans need subpixel tests.
            let (left, right) = if (row - dy).min(dh - 1 - (row - dy)) >= radius {
                (0, output.len())
            } else {
                let left = (dx + radius).clamp(x0, x1);
                let right = (dx + dw - radius).clamp(left, x1);
                ((left - x0) as usize, (right - x0) as usize)
            };
            let (start, remaining) = output.split_at_mut(left);
            let (middle, end) = remaining.split_at_mut(right - left);
            let origin = (x0 - dx) as usize;
            if image.opaque {
                if columns.is_empty() {
                    middle.copy_from_slice(&source[origin + left..origin + right]);
                } else {
                    for (dst, &x) in middle.iter_mut().zip(&columns[left..right]) {
                        *dst = source[x];
                    }
                }
            } else {
                for (offset, dst) in middle.iter_mut().enumerate() {
                    let i = left + offset;
                    let sx = if columns.is_empty() { origin + i } else { columns[i] };
                    blend_pixel(dst, source[sx]);
                }
            }
            for (base, edge) in [(0, start), (right, end)] {
                for (offset, dst) in edge.iter_mut().enumerate() {
                    let i = base + offset;
                    let coverage = rounded_rect_coverage(i as i32 + x0, row, dx, dy, dw, dh, radii);
                    if coverage == 0 { continue; }
                    let sx = if columns.is_empty() { origin + i } else { columns[i] };
                    let pixel = source[sx];
                    let alpha = (pixel >> 24) * coverage / 4;
                    blend_pixel(dst, (pixel & 0x00ff_ffff) | (alpha << 24));
                }
            }
        }
    };
    #[cfg(target_os = "none")]
    if radius == 0 && !image.opaque
        && (x1-x0) as i64 * (y1-y0) as i64 >= 65536
        && dw <= 4096 && dh <= 4096
    {
        let brush = super::gpu::Brush::Image {
            image,
            offset: [x0-dx, y0-dy],
            size: [dw,dh],
        };
        let dest = unsafe { core::slice::from_raw_parts_mut(buf, stride as usize * buf_h as usize) };
        if super::gpu::paint(dest, stride as usize, [x0, y0, x1, y1], brush, cpu) { return; }
    }
    cpu(unsafe { buf.add(y0 as usize * stride as usize + x0 as usize) }, stride);

}

fn rounded_rect_coverage(px: i32, py: i32, x: i32, y: i32, w: i32, h: i32, radii: [i32; 4]) -> u32 {
    let u = px.saturating_sub(x);
    let v = py.saturating_sub(y);
    if u < 0 || v < 0 || u >= w || v >= h {
        return 0;
    }
    let r = radii.iter().copied().max().unwrap_or(0).clamp(0, w.min(h).saturating_add(1) / 2);
    if u.min(w - 1 - u) >= r || v.min(h - 1 - v) >= r {
        return 4;
    }
    let samples = [(25, 25), (75, 25), (25, 75), (75, 75)];
    let mut inside = 0u32;
    for (sx, sy) in samples {
        if rounded_rect_sample_inside(px, py, sx, sy, x, y, w, h, radii) {
            inside += 1;
        }
    }
    inside
}

fn rounded_rect_sample_inside(
    px: i32,
    py: i32,
    sample_x: i32,
    sample_y: i32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    radii: [i32; 4],
) -> bool {
    if w <= 0 || h <= 0 {
        return false;
    }
    let max_r = (w.min(h).max(0) as i64 * 100) / 2;
    let lx = (px - x) as i64 * 100 + sample_x as i64;
    let ly = (py - y) as i64 * 100 + sample_y as i64;
    let ww = w as i64 * 100;
    let hh = h as i64 * 100;
    if lx < 0 || ly < 0 || lx >= ww || ly >= hh {
        return false;
    }

    let tl = (radii[0].max(0) as i64 * 100).min(max_r);
    let tr = (radii[1].max(0) as i64 * 100).min(max_r);
    let br = (radii[2].max(0) as i64 * 100).min(max_r);
    let bl = (radii[3].max(0) as i64 * 100).min(max_r);

    if tl > 0 && lx < tl && ly < tl {
        let dx = lx - tl;
        let dy = ly - tl;
        return dx * dx + dy * dy <= tl * tl;
    }
    if tr > 0 && lx >= ww - tr && ly < tr {
        let dx = lx - (ww - tr);
        let dy = ly - tr;
        return dx * dx + dy * dy <= tr * tr;
    }
    if br > 0 && lx >= ww - br && ly >= hh - br {
        let dx = lx - (ww - br);
        let dy = ly - (hh - br);
        return dx * dx + dy * dy <= br * br;
    }
    if bl > 0 && lx < bl && ly >= hh - bl {
        let dx = lx - bl;
        let dy = ly - (hh - bl);
        return dx * dx + dy * dy <= bl * bl;
    }
    true
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;

    #[test]
    fn integer_distance_rounds_down_at_perfect_squares() {
        for root in [1i64, 2, 31, 255, 1024, 4095, 16_777_215, 16_777_216, 3_037_000_499] {
            assert_eq!(isqrt_i64(root * root - 1), root - 1);
            assert_eq!(isqrt_i64(root * root), root);
            assert_eq!(isqrt_i64(root * root + 1), root);
        }
        assert_eq!(isqrt_i64(i64::MAX), 3_037_000_499);
    }

    #[test]
    fn scaled_image_crop_matches_nearest_reference_after_replacement() {
        let mut images = ImageCache::new();
        let mut prior_revision = 0;
        for alpha in [255u32, 132, 0, 255] {
            let source: Vec<u32> = (0..35).map(|i| (alpha << 24) | i * 0x020407).collect();
            images.add("asset".into(), source, 7, 5);
            let image = images.get_ref("asset").unwrap();
            assert_ne!(image.revision, prior_revision);
            assert_eq!(image.opaque, alpha == 255);
            prior_revision = image.revision;
            for width in [7, 14, 17] {
                let mut buf = vec![0xff5b0d27; 17 * 12];
                let mut expected = buf.clone();
                for y in 1usize..7 {
                    for x in 2usize..12.min(width - 1) {
                        let sx = (x + 1) * 7 / width;
                        let sy = (y + 3) * 5 / 12;
                        let dst = &mut expected[y * 17 + x];
                        *dst = blend_src_over(*dst, image.pixels[sy * 7 + sx]);
                    }
                }
                blit_image_buf_clipped(buf.as_mut_ptr(), 17, 12, -1, -3,
                    width as i32, 12, (2,1,10,6), [0; 4], image);
                assert_eq!(buf, expected);
            }
        }
    }

    #[test]
    fn masked_raster_clip_does_not_write_past_right_edge() {
        let images = ImageCache::new();
        let cmd = DrawCmd {
            x: 0,
            y: 0,
            w: 992,
            h: 1,
            src_x: 0,
            src_y: 0,
            src_w: 992,
            src_h: 1,
            kind: DrawKind::Rect { color: 0xFFFF0000 },
            clip: None,
            masks: Vec::new(),
            rounded_clips: Vec::new(),
            opacity: 128,
            rotation: None,
        };

        let mut buf = vec![0xFF000000; 992];
        for px in &mut buf[900..] {
            *px = 0x12345678;
        }

        rasterize_masked_cmd(
            &images,
            &cmd,
            buf.as_mut_ptr(),
            900,
            1,
            0,
            0,
            (0, 0, 992, 1),
        );

        assert_ne!(buf[899], 0xFF000000);
        assert!(buf[900..].iter().all(|&px| px == 0x12345678));
    }
}

#[cfg(all(test, feature = "host"))]
mod span_tests;
