use alloc::vec;
use alloc::vec::Vec;

use super::raster_utils::{
    alpha_blend, blit_image_scaled, cos_approx, darken_color, fill_dashed_buf,
    fit_contain_size, fit_cover_size,
    interpolate_gradient_color, lighten_color, resolve_object_position_offset, sin_approx,
};
use super::{DrawCmd, DrawKind, Extent, ImageCache, MaskLayer, RoundedClip};
use crate::style::{BackgroundImageVal, BackgroundRepeatVal, BackgroundSizeVal, FontSize, LayerLength, PlacedGradient, PlacedShape};

pub(super) mod backdrop;
pub(super) mod border_image;
pub(super) mod shadow;
pub(super) mod text_shadow;
mod turned;
mod spans;

fn draw_ahem_string_buf(
    buf: *mut u32,
    stride: u32,
    buf_h: u32,
    x: i32,
    y: i32,
    color: u32,
    font_size: FontSize,
    text: &str,
) {
    let cell = font_size.px().max(1);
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
    font_size: FontSize,
    scale_x_percent: i32,
    synthesis: crate::FontSynthesis,
    text: &str,
) {
    let scale = scale_x_percent.clamp(10, 400);
    let (measured_w, measured_h) = libfont_client::measure(font_id, font_size.face(), text);
    let src_h = (measured_h.max(font_size.px() as u32) + 4).max(1);
    let baseline = libfont_client::ascent(font_id, font_size.face()).unwrap_or(font_size.px() as u32) as i32;
    // Room for the glyph tops and descenders that lean out of the line.
    let lean = |rows: i32| if synthesis.italic { (rows.max(0) + SLANT - 1) / SLANT } else { 0 };
    let (lead, trail) = (lean(src_h as i32 - baseline), lean(baseline));
    let x = x - lead;
    let src_w = (measured_w as i32 + 4 + lead + trail).max(1) as u32;
    let mut tmp = vec![0u32; (src_w as usize).saturating_mul(src_h as usize)];
    libfont_client::draw_string_buf(
        tmp.as_mut_ptr(),
        src_w,
        src_h,
        lead,
        0,
        color,
        font_id,
        font_size.face(),
        text,
    );
    if synthesis.bold {
        for offset in 1..=synthetic_bold_passes(font_size) {
            libfont_client::draw_string_buf(
                tmp.as_mut_ptr(),
                src_w,
                src_h,
                lead + offset,
                0,
                color,
                font_id,
                font_size.face(),
                text,
            );
        }
    }

    if synthesis.italic {
        for (row, line) in tmp.chunks_exact_mut(src_w as usize).enumerate() {
            slant_row(line, (baseline - row as i32) * 256 / SLANT);
        }
    }

    let dst_w = ((src_w as i64 * scale as i64 + 50) / 100).clamp(1, i32::MAX as i64) as u32;
    // Match the source and destination pixel centres, including at the
    // left edge. Only sample visible columns of a clipped line.
    let first = x.saturating_neg().max(0) as u32;
    let end = (stride as i64 - x as i64).clamp(0, dst_w as i64) as u32;
    if first >= end { return; }
    let columns: Vec<_> = (first..end)
        .map(|column| sampling::Span::new(column, src_w, dst_w))
        .collect();
    for dy in 0..src_h {
        let out_y = y as i64 + dy as i64;
        if out_y < 0 || out_y >= buf_h as i64 { continue; }
        let start = out_y as usize * stride as usize + x.max(0) as usize;
        let row = sampling::Span::new(dy, src_h, src_h);
        for (i, &column) in columns.iter().enumerate() {
            let src = sampling::sample(&tmp, src_w, column, row);
            unsafe { blend_pixel(buf.add(start + i), src); }
        }
    }
}

/// Rows per pixel of slant of an artificial italic face.
const SLANT: i32 = 5;

/// Move a row of pixels right by `shift` / 256 pixels.
fn slant_row(row: &mut [u32], shift: i32) {
    if row.iter().all(|&pixel| pixel == 0) {
        return;
    }
    let source = row.to_vec();
    let whole = shift.div_euclid(256);
    let part = shift.rem_euclid(256) as u32;
    let at = |x: i32| usize::try_from(x).ok().and_then(|x| source.get(x)).copied().unwrap_or(0);
    for (x, pixel) in row.iter_mut().enumerate() {
        let (near, far) = (at(x as i32 - whole), at(x as i32 - whole - 1));
        let (near_a, far_a) = ((near >> 24) * (256 - part), (far >> 24) * part);
        let alpha = near_a + far_a;
        if alpha == 0 {
            *pixel = 0;
            continue;
        }
        let mix = |bits: u32| ((near >> bits & 255) * near_a + (far >> bits & 255) * far_a + alpha / 2) / alpha;
        *pixel = (alpha + 128) >> 8 << 24 | mix(16) << 16 | mix(8) << 8 | mix(0);
    }
}

fn synthetic_bold_passes(font_size: FontSize) -> i32 {
    match font_size.px() {
        0..=23 => 1,
        24..=55 => 2,
        _ => 3,
    }
}

/// Draw the text of a `DrawKind::Text` with its first line at `draw_y`.
fn paint_text(kind: &DrawKind, buf: *mut u32, stride: u32, buf_h: u32, draw_x: i32, draw_y: i32) {
    let DrawKind::Text { color, font_id, font_size, scale_x_percent, letter_spacing, synthesis, text } = kind else { return };
    #[cfg(feature = "host")]
    if libjs::debug_flag!("SURF_DEBUG_PAINT_TEXT")
        && draw_y >= -200
        && draw_y < buf_h as i32
        && !text.trim().is_empty()
    {
        eprintln!(
            "[libwebview] paint text x={} y={} color=0x{:08x} font={} size={} text={:?}",
            draw_x,
            draw_y,
            color,
            font_id,
            font_size.px(),
            text
        );
    }
    let mut draw = |x: i32, text: &str| {
        if crate::is_ahem_font_id(*font_id) {
            draw_ahem_string_buf(
                buf, stride, buf_h, x, draw_y, *color, *font_size, text,
            );
        } else if *scale_x_percent != 100 || synthesis.italic {
            draw_scaled_text_buf(
                buf,
                stride,
                buf_h,
                x,
                draw_y,
                *color,
                *font_id,
                *font_size,
                *scale_x_percent,
                *synthesis,
                text,
            );
        } else {
            libfont_client::draw_string_buf(
                buf, stride, buf_h, x, draw_y, *color, *font_id, font_size.face(), text,
            );
            if synthesis.bold {
                for offset in 1..=synthetic_bold_passes(*font_size) {
                    libfont_client::draw_string_buf(
                        buf,
                        stride,
                        buf_h,
                        x + offset,
                        draw_y,
                        *color,
                        *font_id,
                        font_size.face(),
                        text,
                    );
                }
            }
        }
    };
    if *letter_spacing == 0 {
        draw(draw_x, text);
    } else {
        for (at, c) in text.char_indices() {
            let x = draw_x + super::DisplayList::run_prefix_width(kind, text, at);
            draw(x, c.encode_utf8(&mut [0; 4]));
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
        DrawKind::Shadow(shadow) => {
            shadow::paint(buf, stride, buf_h, (draw_x, draw_y, cmd.src_w, cmd.src_h), clip, shadow);
        }
        DrawKind::BorderSides(sides) => {
            spans::paint_sides(buf, stride, buf_h, (draw_x, draw_y, cmd.src_w, cmd.src_h), clip, sides);
        }
        DrawKind::BorderImage(frame) => border_image::paint(images, frame, buf, stride, buf_h, (draw_x, draw_y, cmd.src_w, cmd.src_h), clip),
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
        DrawKind::Gradient(gradient) => {
            let area = [draw_x, draw_y, cmd.src_w, cmd.src_h];
            let stops = &gradient.stops[..];
            match gradient.shape {
                _ if stops.len() < 2 => if let Some(stop) = stops.first() {
                    fill_rect_buf(buf, stride, buf_h, clip.0, clip.1, clip.2, clip.3, stop.color);
                },
                PlacedShape::Linear { angle } => fill_linear_gradient_buf(buf, stride, buf_h, area, clip, angle, stops),
                PlacedShape::Radial { center, radii } =>
                    fill_radial_gradient_buf(buf, stride, buf_h, area, clip, center, radii, stops),
                PlacedShape::Conic { from, center } =>
                    fill_conic_gradient_buf(buf, stride, buf_h, area, clip, from, center, stops),
            }
        }
        DrawKind::Text { .. } => paint_text(&cmd.kind, buf, stride, buf_h, draw_x, draw_y),
        DrawKind::TextShadow(shadow) => {
            text_shadow::paint(buf, stride, buf_h, (draw_x, draw_y, cmd.src_w, cmd.src_h), clip, shadow);
        }
        DrawKind::Layer(layer) => paint_layer(images, layer, cmd, buf, stride, buf_h, (draw_x, draw_y), clip),
        DrawKind::Image {
            src,
            radii,
            intrinsic_scale,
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
                    *intrinsic_scale,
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
    // All others need smooth edges.
    let slanted = !rotation.keeps_pixels();
    let upright = slanted && rotation.is_upright();
    let cpu = |dest: *mut u32, pitch: u32| unsafe {
        for row in 0..(y1-y0) {
            for col in 0..(x1-x0) {
                let (sx, sy) = inverse.map(
                    (tile_x_start + x0 + col) as f32 + 0.5,
                    (tile_y_start + y0 + row) as f32 + 0.5,
                );
                let (mut x, mut y) = (sx - cmd.src_x as f32, sy - cmd.src_y as f32);
                // Upright edges lie between pixels and stay sharp.
                if upright && x >= 0.0 && y >= 0.0 && x < sw as f32 && y < sh as f32 {
                    x = x.max(0.5).min(sw as f32 - 0.5);
                    y = y.max(0.5).min(sh as f32 - 0.5);
                } else if upright {
                    continue;
                }
                let pixel = dest.wrapping_add(row as usize * pitch as usize + col as usize);
                if slanted {
                    let src = turned::sample(x, y, sw, sh, |x, y| {
                        solid.unwrap_or_else(|| scratch[y as usize * sw as usize + x as usize])
                    });
                    if src >> 24 != 0 {
                        *pixel = src_over(src, *pixel);
                    }
                    continue;
                }
                let src_x = floor_f32(sx).saturating_sub(cmd.src_x);
                let src_y = floor_f32(sy).saturating_sub(cmd.src_y);
                if src_x < 0 || src_y < 0 || src_x >= sw || src_y >= sh { continue; }
                let src = solid.unwrap_or_else(|| scratch[src_y as usize * sw as usize + src_x as usize]);
                if src >> 24 != 0 {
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
    if cmd.colors.is_none() && cmd.rotation.is_none() && cmd.masks.is_empty() && cmd.rounded_clips.is_empty()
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
    if let Some(steps) = &cmd.colors {
        filter_colors(steps, &mut scratch);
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

/// Filters see colours without their coverage.
fn filter_colors(steps: &[crate::style::ColorStep], pixels: &mut [u32]) {
    let mut last = (0, 0);
    for px in pixels {
        // Neighbours are mostly of one colour.
        if *px != last.0 {
            let alpha = (*px >> 24) as i32;
            let mut color = [16, 8, 0].map(|shift| {
                let value = (*px >> shift & 255) as i32;
                if alpha == 0 { 0 } else { ((value << 16) + alpha / 2) / alpha }.min(65536)
            });
            for step in steps {
                color = step.apply(color);
            }
            let [r, g, b] = color.map(|value| ((value * alpha + 0x8000) >> 16) as u32);
            last = (*px, (alpha as u32) << 24 | r << 16 | g << 8 | b);
        }
        *px = last.1;
    }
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
    let masks: Vec<_> = masks.iter().map(|mask| LayerSampler::new(images, mask)).collect();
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
                let mut coverage = 16;
                for clip in rounded_clips {
                    let inside = clip.coverage(doc_x, doc_y);
                    coverage = coverage.min(if clip.exclude { 16 - inside } else { inside });
                    if coverage == 0 { break; }
                }
                if coverage == 0 { continue; }
                let mask_a = combined_mask_alpha(doc_x, doc_y, &masks) * coverage / 16;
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

/// The masks of one element join from the bottom up. Those of different
/// elements multiply.
fn combined_mask_alpha(doc_x: i32, doc_y: i32, masks: &[LayerSampler]) -> u32 {
    let mut alpha = 255u32;
    let mut element = 255u32;
    for mask in masks.iter().rev() {
        let (x, y, w, h) = mask.layer.clip_rect;
        let inside = doc_x >= x && doc_y >= y && doc_x < x + w && doc_y < y + h;
        let own = if inside { mask.color(doc_x, doc_y) >> 24 } else { 0 };
        element = match mask.layer.joins {
            Some(way) => way.join(own, element),
            None => {
                alpha = alpha * element / 255;
                if alpha == 0 {
                    return 0;
                }
                own
            }
        };
    }
    alpha * element / 255
}

fn rounded_clips_contain(doc_x: i32, doc_y: i32, clips: &[RoundedClip]) -> bool {
    for clip in clips {
        if rounded_clip_contains(clip, doc_x, doc_y) == clip.exclude {
            return false;
        }
    }
    true
}

impl RoundedClip {
    /// How much of a document pixel is inside, in sixteenths.
    fn coverage(&self, doc_x: i32, doc_y: i32) -> u32 {
        if let Some(shape) = &self.shape {
            let (outline, [left, top]) = &**shape;
            let (x, y) = self.inverse.map_or((doc_x as f32, doc_y as f32), |inverse| {
                let (x, y) = inverse.map(doc_x as f32 + 0.5, doc_y as f32 + 0.5);
                (x - 0.5, y - 0.5)
            });
            return outline.coverage(x - *left as f32, y - *top as f32);
        }
        let (x, y, w, h) = self.rect;
        let (px, py) = self.local_pixel(doc_x, doc_y);
        rounded_rect_coverage(px, py, x, y, w, h, self.radii) * 4
    }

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

pub(super) fn rounded_clip_contains(clip: &RoundedClip, doc_x: i32, doc_y: i32) -> bool {
    if clip.shape.is_some() {
        return clip.coverage(doc_x, doc_y) >= 8;
    }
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

/// One image layer with everything that is the same for all of its pixels.
struct LayerSampler<'a> {
    layer: &'a MaskLayer,
    gradient: Option<PlacedGradient>,
    /// The direction of a linear gradient, and the color found last.
    axis: (f32, f32, f32),
    last: core::cell::Cell<(i32, u32)>,
    /// Its colors, for large areas.
    colors: Vec<u32>,
    entry: Option<&'a super::ImageEntry>,
    /// First tile, and where the artwork lies within each tile.
    tile: (i32, i32, i32, i32),
    art: (i32, i32, i32, i32),
}

impl<'a> LayerSampler<'a> {
    fn new(images: &'a ImageCache, layer: &'a MaskLayer) -> Self {
        let entry = match &layer.image {
            BackgroundImageVal::Url(src) => images.get_ref(src).filter(|entry| {
                entry.has_pixels() && entry.width as u64 * entry.height as u64 <= entry.pixels.len() as u64
            }),
            _ => None,
        };
        let mut sampler = Self { layer, gradient: None, axis: (0.0, 0.0, 1.0), last: core::cell::Cell::new((-1, 0)), colors: Vec::new(), entry, tile: (0, 0, 0, 0), art: (0, 0, 0, 0) };
        match (&layer.image, entry) {
            (BackgroundImageVal::None, _) | (BackgroundImageVal::Url(_), None) => return sampler,
            _ => {}
        }
        let mut sized = layer.clone();
        // A vector with only a ratio fills the area as far as that allows.
        let free = entry.is_some_and(|entry| entry.extent == Extent::Free);
        if let (true, BackgroundSizeVal::Explicit(w, h)) = (free, sized.size.resolved(layer.origin_rect.2, layer.origin_rect.3)) {
            // An automatic side has no ratio to follow and takes the area.
            if w < 0 || h < 0 {
                sized.size = BackgroundSizeVal::Relative(
                    if w < 0 { LayerLength::Percent(10000) } else { LayerLength::Px(w) },
                    if h < 0 { LayerLength::Percent(10000) } else { LayerLength::Px(h) },
                );
            }
        }
        if entry.is_some_and(|entry| entry.extent == Extent::Ratio) && sized.size == BackgroundSizeVal::Auto {
            sized.size = BackgroundSizeVal::Contain;
        }
        sampler.tile = resolve_mask_image_rect(&sized, entry.filter(|_| !free).map(|entry| (entry.width, entry.height)));
        let (_, _, w, h) = sampler.tile;
        sampler.art = (0, 0, w, h);
        if let BackgroundImageVal::Gradient(gradient) = &layer.image {
            let placed = gradient.place(w, h, layer.current);
            if let PlacedShape::Linear { angle } = placed.shape {
                sampler.axis = gradient_axis(angle, w, h);
            }
            sampler.gradient = Some(placed);
        }
        // The viewport of a vector takes the size, its artwork keeps the ratio.
        if let (BackgroundImageVal::Url(src), Some(entry)) = (&layer.image, entry.filter(|_| !free)) {
            if src.starts_with("data:image/svg+xml") || src.split(['?', '#']).next().is_some_and(|path| path.ends_with(".svg")) {
                let (fit_w, fit_h) = fit_contain_size(w, h, entry.width, entry.height);
                sampler.art = ((w - fit_w) / 2, (h - fit_h) / 2, fit_w, fit_h);
            }
        }
        sampler.entry = entry.map(|entry| entry.drawn_at(sampler.art.2, sampler.art.3));
        sampler
    }

    /// Color without premultiplied alpha at a document position.
    fn color(&self, doc_x: i32, doc_y: i32) -> u32 {
        let (x, y, w, h) = self.tile;
        if w <= 0 || h <= 0 || !mask_repeats_at(self.layer.repeat, doc_x - x, doc_y - y, w, h) {
            return 0;
        }
        let tiled_x = wrap_repeat(doc_x - x, w);
        let tiled_y = wrap_repeat(doc_y - y, h);
        match &self.layer.image {
            BackgroundImageVal::None => 0,
            BackgroundImageVal::Url(_) => {
                let Some(entry) = self.entry else { return 0 };
                let (ax, ay, aw, ah) = self.art;
                let (tiled_x, tiled_y) = (tiled_x - ax, tiled_y - ay);
                if tiled_x < 0 || tiled_y < 0 || tiled_x >= aw || tiled_y >= ah {
                    return 0;
                }
                sampling::sample(&entry.pixels, entry.width, image_span(tiled_x, entry.width, aw), image_span(tiled_y, entry.height, ah))
            }
            BackgroundImageVal::Gradient(_) => {
                let Some(gradient) = &self.gradient else { return 0 };
                let at = match gradient.shape {
                    PlacedShape::Linear { .. } => gradient_position(self.axis, tiled_x, tiled_y, w, h),
                    PlacedShape::Radial { center, radii } => ellipse_position(
                        ellipse_component_sq((tiled_x - center[0]) as i64, radii[0] as i64),
                        ellipse_component_sq((tiled_y - center[1]) as i64, radii[1] as i64),
                    ),
                    PlacedShape::Conic { from, center } =>
                        conic_gradient_position(from, tiled_x - center[0], tiled_y - center[1]),
                };
                let at = at.clamp(0, 10000);
                if let Some(&color) = self.colors.get(at as usize) {
                    return color;
                }
                let (known, color) = self.last.get();
                if at == known {
                    return color;
                }
                let color = interpolate_gradient_color(&gradient.stops, at);
                self.last.set((at, color));
                color
            }
        }
    }

    /// Which part of the image belongs to each of the positions along one
    /// axis, 0 for columns and 1 for rows. None where there is no image.
    fn spans(&self, axis: usize, positions: core::ops::Range<i32>) -> Vec<Option<sampling::Span>> {
        let Some(entry) = self.entry else { return Vec::new() };
        let repeats = match self.layer.repeat {
            BackgroundRepeatVal::Repeat => true,
            BackgroundRepeatVal::RepeatX => axis == 0,
            BackgroundRepeatVal::RepeatY => axis == 1,
            _ => false,
        };
        let (start, length, art, size, source) = if axis == 0 {
            (self.tile.0, self.tile.2, self.art.0, self.art.2, entry.width)
        } else {
            (self.tile.1, self.tile.3, self.art.1, self.art.3, entry.height)
        };
        positions.map(|at| {
            let at = at - start;
            if length <= 0 || !repeats && (at < 0 || at >= length) {
                return None;
            }
            let at = wrap_repeat(at, length) - art;
            (at >= 0 && at < size).then(|| image_span(at, source, size))
        }).collect()
    }
}

fn image_span(at: i32, source: u32, size: i32) -> sampling::Span {
    // Strong reductions need every source pixel.
    if source <= 2 * size as u32 {
        sampling::Span::linear(at as u32, source, size as u32)
    } else {
        sampling::Span::new(at as u32, source, size as u32)
    }
}

fn paint_layer(
    images: &ImageCache,
    layer: &MaskLayer,
    cmd: &DrawCmd,
    buf: *mut u32,
    stride: u32,
    buf_h: u32,
    (draw_x, draw_y): (i32, i32),
    clip: (i32, i32, i32, i32),
) {
    let mut sampler = LayerSampler::new(images, layer);
    let x0 = draw_x.max(clip.0).max(0);
    let y0 = draw_y.max(clip.1).max(0);
    let x1 = draw_x.saturating_add(cmd.src_w).min(clip.0.saturating_add(clip.2)).min(stride as i32);
    let y1 = draw_y.saturating_add(cmd.src_h).min(clip.1.saturating_add(clip.3)).min(buf_h as i32);
    if let (BackgroundImageVal::Url(_), Some(entry)) = (&layer.image, sampler.entry) {
        let (dx, dy) = (cmd.src_x - draw_x, cmd.src_y - draw_y);
        let columns = sampler.spans(0, x0 + dx..x1 + dx);
        for (row, y) in sampler.spans(1, y0 + dy..y1 + dy).into_iter().zip(y0..y1) {
            let Some(row) = row else { continue };
            for (column, x) in columns.iter().zip(x0..x1) {
                let Some(column) = *column else { continue };
                let color = sampling::sample(&entry.pixels, entry.width, column, row);
                if color >> 24 != 0 {
                    unsafe { blend_pixel(buf.add(y as usize * stride as usize + x as usize), color) };
                }
            }
        }
        return;
    }
    if let Some(gradient) = &sampler.gradient {
        sampler.colors = Ramp::new(&gradient.stops, (x1 - x0).max(0) as i64 * (y1 - y0).max(0) as i64).colors;
    }
    for y in y0..y1 {
        for x in x0..x1 {
            let color = sampler.color(x - draw_x + cmd.src_x, y - draw_y + cmd.src_y);
            if color >> 24 != 0 {
                unsafe { blend_pixel(buf.add(y as usize * stride as usize + x as usize), color) };
            }
        }
    }
}

pub(super) fn resolve_mask_image_rect(
    mask: &MaskLayer,
    intrinsic: Option<(u32, u32)>,
) -> (i32, i32, i32, i32) {
    let (ox, oy, ow, oh) = mask.origin_rect;
    let scale = |n: i32, axis: usize| if mask.scale[axis] == 1000 { n } else { (n as i64 * mask.scale[axis] as i64 / 1000) as i32 };
    let size = match mask.size.resolved(ow, oh) {
        // Percentages refer to the area, which is scaled already.
        BackgroundSizeVal::Explicit(w, h) if matches!(mask.size, BackgroundSizeVal::Explicit(..)) =>
            BackgroundSizeVal::Explicit(if w < 0 { w } else { scale(w, 0) }, if h < 0 { h } else { scale(h, 1) }),
        size => size,
    };
    let (mw, mh) = match size {
        BackgroundSizeVal::Auto => intrinsic
            .map(|(w, h)| (scale(w as i32, 0).max(1), scale(h as i32, 1).max(1)))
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
            // Zero hides the image; anything smaller than a pixel rounds up.
            (if w == 0 { 0 } else { rw.max(1) }, if h == 0 { 0 } else { rh.max(1) })
        }
        BackgroundSizeVal::Relative(..) => (0, 0),
    };
    let place = |free, value, percent, axis: usize| {
        resolve_object_position_offset(free, if percent { value } else { scale(value, axis) }, percent)
            + scale(mask.offset[axis], axis)
    };
    let free_x = ow - mw;
    let free_y = oh - mh;
    let px =
        ox + place(free_x, mask.position_x, mask.position_x_is_percent, 0);
    let py =
        oy + place(free_y, mask.position_y, mask.position_y_is_percent, 1);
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

pub(crate) fn gradient_axis(angle: f32, w: i32, h: i32) -> (f32, f32, f32) {
    // CSS angles run clockwise from the upward vertical. Project the entire
    // image rectangle onto that direction, not a normalized square tile.
    let (dx, dy) = match quarter_turn(angle) {
        Some(0) => (0.0, -1.0),
        Some(90) => (1.0, 0.0),
        Some(180) => (0.0, 1.0),
        Some(_) => (-1.0, 0.0),
        None => {
            let radians = (angle % 360.0 - 90.0).to_radians();
            (cos_approx(radians), sin_approx(radians))
        }
    };
    (dx, dy, (dx.abs() * w as f32 + dy.abs() * h as f32).max(1.0))
}

/// 0, 90, 180 or 270 degrees.
fn quarter_turn(angle: f32) -> Option<i32> {
    let whole = angle as i32;
    (whole as f32 == angle && whole % 90 == 0).then(|| whole.rem_euclid(360))
}

fn gradient_position((dx, dy, length): (f32, f32, f32), x: i32, y: i32, w: i32, h: i32) -> i32 {
    let dot = (x as f32 + 0.5 - w as f32 * 0.5) * dx
        + (y as f32 + 0.5 - h as f32 * 0.5) * dy;
    ((0.5 + dot / length) * 10000.0) as i32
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
                // The clipped row lies within the buffer.
                core::slice::from_raw_parts_mut(ptr, cw).fill(color);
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
    angle: f32,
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
    let opaque = stops.iter().all(|s| s.color >> 24 == 255);
    let width = (x1 - x0) as usize;
    if let Some(angle) = quarter_turn(angle) {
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
    let (dx, dy, length) = gradient_axis(angle, w, h);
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

/// The colors of a gradient at positions from 0 to 10000. Large areas look
/// them up, with the same result.
struct Ramp<'a> {
    stops: &'a [crate::style::GradientStop],
    colors: Vec<u32>,
}

impl<'a> Ramp<'a> {
    fn new(stops: &'a [crate::style::GradientStop], pixels: i64) -> Self {
        let colors = if pixels >= 32768 {
            (0..=10000).map(|at| interpolate_gradient_color(stops, at)).collect()
        } else {
            Vec::new()
        };
        Self { stops, colors }
    }

    #[inline]
    fn color(&self, at: i32) -> u32 {
        let at = at.clamp(0, 10000);
        match self.colors.get(at as usize) {
            Some(&color) => color,
            None => interpolate_gradient_color(self.stops, at),
        }
    }
}

/// Measured from the middle of the pixel `delta` pixels after the center.
fn ellipse_component_sq(delta: i64, radius: i64) -> i64 {
    let normalized = (2 * delta + 1).abs().min(2 * radius) * 5000 / radius;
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
    center: [i32; 2],
    radii: [i32; 2],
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

    let (cx, cy) = (x.saturating_add(center[0]), y.saturating_add(center[1]));
    if radii[0] != radii[1] {
        let (rx, ry) = (radii[0] as i64, radii[1] as i64);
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
    let radius = radii[0] as i64;

    let cpu = |dest: *mut u32, pitch: u32| unsafe {
        let ramp = Ramp::new(stops, (x1 - x0) as i64 * (y1 - y0) as i64);
        for py in y0..y1 {
            let dy = 2 * (py - cy) as i64 + 1;
            let row = dest.add((py-y0) as usize * pitch as usize);
            for px in x0..x1 {
                let dx = 2 * (px - cx) as i64 + 1;
                // In 512ths of a pixel, so that small circles stay round.
                let dist = isqrt_i64((dx * dx + dy * dy).saturating_mul(1 << 16));
                let t = (dist.saturating_mul(10000) / (radius << 9)).min(10000) as i32;
                let color = ramp.color(t);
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
    [x, y, w, h]: [i32; 4],
    (clip_x, clip_y, clip_w, clip_h): (i32, i32, i32, i32),
    from: f32,
    center: [i32; 2],
    stops: &[crate::style::GradientStop],
) {
    if w <= 0 || h <= 0 || buf.is_null() {
        return;
    }
    let x0 = x.max(clip_x).max(0);
    let y0 = y.max(clip_y).max(0);
    let x1 = x.saturating_add(w).min(clip_x.saturating_add(clip_w)).min(stride as i32);
    let y1 = y.saturating_add(h).min(clip_y.saturating_add(clip_h)).min(buf_h as i32);
    let (cx, cy) = (x + center[0], y + center[1]);
    let ramp = Ramp::new(stops, (x1 - x0).max(0) as i64 * (y1 - y0).max(0) as i64);
    for py in y0..y1 {
        for px in x0..x1 {
            let color = ramp.color(conic_gradient_position(from, px - cx, py - cy));
            unsafe { blend_pixel(buf.add(py as usize * stride as usize + px as usize), color) };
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

fn conic_gradient_position(from: f32, rel_x: i32, rel_y: i32) -> i32 {
    // Conic gradients start at the top and turn clockwise.
    let turned = crate::style::atan2_degrees(rel_x as f32 + 0.5, -(rel_y as f32 + 0.5)) - from;
    let share = turned / 360.0;
    let whole = share as i32 - i32::from(share < 0.0);
    ((share - whole as f32) * 10000.0) as i32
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

#[path = "../../../librender/src/sampling.rs"]
mod sampling;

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
    blit_fitted_image(buf, stride, buf_h, dx, dy, dw, dh, clip, (dx, dy, dw, dh), radii, image);
}

pub(super) fn blit_fitted_image(
    buf: *mut u32,
    stride: u32,
    buf_h: u32,
    dx: i32,
    dy: i32,
    dw: i32,
    dh: i32,
    clip: (i32, i32, i32, i32),
    mask_rect: (i32, i32, i32, i32),
    radii: [i32; 4],
    image: &super::ImageEntry,
) {
    let image = image.drawn_at(dw, dh);
    let (src, src_w, src_h) = (&image.pixels, image.width, image.height);
    if dw <= 0 || dh <= 0 || src.is_empty() || src_w == 0 || src_h == 0 || buf.is_null() {
        return;
    }
    let s = stride as i32;
    let bh = buf_h as i32;
    let (clip_x, clip_y, clip_w, clip_h) = clip;
    let x0 = dx.max(clip_x).max(0);
    let y0 = dy.max(clip_y).max(0);
    let x1 = dx.saturating_add(dw).min(clip_x.saturating_add(clip_w)).min(s);
    let y1 = dy.saturating_add(dh).min(clip_y.saturating_add(clip_h)).min(bh);
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    // A fitted bitmap can extend outside the element or occupy only its center.
    // Keep the corner mask anchored to the original box across tile boundaries.
    let (bx, by, bw, bh_mask) = mask_rect;
    let radius = radii.iter().copied().max().unwrap_or(0)
        .clamp(0, bw.min(bh_mask).saturating_add(1) / 2);
    if src_w as u64 * src_h as u64 > src.len() as u64 { return; }
    let scaled = dw as u32 != src_w || dh as u32 != src_h;
    // Large reductions need an area filter. A single bilinear texture lookup
    // cannot integrate a footprint larger than two texels per axis.
    let linear = src_w <= 2 * dw as u32 && src_h <= 2 * dh as u32;
    let cpu = |dest: *mut u32, pitch: u32| unsafe {
        // Cache only full-width opaque area-filtered rows. Edge coverage
        // depends on the destination mask and must be applied on every paint.
        let mut slot = image.scaled_rows.borrow_mut();
        let mut rows = if !linear && image.opaque && x1 - x0 == dw
            && !image.src.starts_with("__video_")
        {
            super::cache::ScaledRows::prepare(&mut slot, dw as usize, dh as usize)
        } else { None };
        let span = if linear { sampling::Span::linear } else { sampling::Span::new };
        let columns: Vec<_> = if scaled {
            (x0..x1).map(|x| span((x - dx) as u32, src_w, dw as u32)).collect()
        } else { Vec::new() };
        for row in y0..y1 {
            let output = core::slice::from_raw_parts_mut(
                dest.add((row - y0) as usize * pitch as usize), (x1-x0) as usize);
            let sy = (row - dy) as u32;
            let origin = sy as usize * src_w as usize + (x0 - dx) as usize;
            let corners = (row - by).min(bh_mask - 1 - (row - by)) < radius;
            if !scaled && image.opaque && !corners {
                output.copy_from_slice(&src[origin..origin + output.len()]);
                continue;
            }
            let vertical = span(sy, src_h, dh as u32);
            if let Some(cache) = rows.as_mut().filter(|_| !corners) {
                let (pixels, ready) = cache.row(sy as usize);
                if *ready == 0 {
                    for (dst, &column) in pixels.iter_mut().zip(&columns) {
                        *dst = sampling::sample(src, src_w, column, vertical);
                    }
                    *ready = 1;
                }
                output.copy_from_slice(pixels);
                continue;
            }
            if scaled && linear && image.opaque && !corners {
                for (dst, &column) in output.iter_mut().zip(&columns) {
                    *dst = sampling::sample_opaque_linear(src, src_w, column, vertical);
                }
                continue;
            }
            for (i, dst) in output.iter_mut().enumerate() {
                let x = x0 + i as i32;
                let coverage = if corners && (x - bx).min(bw - 1 - (x - bx)) < radius {
                    rounded_rect_coverage(x, row, bx, by, bw, bh_mask, radii)
                } else { 4 };
                if coverage == 0 { continue; }
                let pixel = if scaled {
                    sampling::sample(src, src_w, columns[i], vertical)
                } else { src[origin + i] };
                let alpha = (pixel >> 24) * coverage / 4;
                blend_pixel(dst, (pixel & 0x00ff_ffff) | (alpha << 24));
            }
        }
    };
    #[cfg(target_os = "none")]
    if radius == 0 && scaled && linear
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
    fn scaled_image_crop_matches_full_render_after_replacement() {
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
                let mut full = vec![0xff5b0d27; width * 12];
                blit_image_buf_clipped(full.as_mut_ptr(), width as u32, 12, 0, 0,
                    width as i32, 12, (0,0,width as i32,12), [0; 4], image);
                for y in 1usize..7 {
                    for x in 2usize..12.min(width - 1) {
                        expected[y * 17 + x] = full[(y + 3) * width + x + 1];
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
            colors: None,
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
