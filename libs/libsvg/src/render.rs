// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! SVG-to-pixel renderer.
//!
//! Walks the parsed [`SvgDoc`] element tree, converts each shape to a
//! polyline (via [`path`] flattening), then rasterizes fills and strokes
//! using a non-zero / even-odd scanline fill algorithm.

use alloc::vec::Vec;
use alloc::vec;
use alloc::collections::BTreeMap;
use alloc::string::String;

use crate::types::{self, *};
use crate::path;
use crate::gradient::{Bounds, Shade};

// ── Public API ───────────────────────────────────────────────────────

/// Render a parsed [`SvgDoc`] into an ARGB8888 pixel buffer.
///
/// `preserveAspectRatio` places the drawing where the ratio differs.
pub fn render(
    doc: &SvgDoc,
    out: &mut [u32],
    out_w: u32,
    out_h: u32,
    bg_color: u32,
) {
    if out_w == 0 || out_h == 0 || out.len() < (out_w as usize) * (out_h as usize) {
        return;
    }

    // Fill background
    for px in out.iter_mut() { *px = bg_color; }

    let (vb_x, vb_y, vb_w, vb_h) = if let Some(vb) = doc.view_box {
        (vb[0], vb[1], vb[2], vb[3])
    } else {
        // Without a size of its own the document takes the picture's.
        let or = |own: f32, out: u32| if own > 0.0 { own } else { out as f32 };
        (0.0, 0.0, or(doc.width, out_w), or(doc.height, out_h))
    };

    if vb_w <= 0.0 || vb_h <= 0.0 { return; }

    let vb_xform = doc.fit.transform([vb_x, vb_y, vb_w, vb_h], out_w as f32, out_h as f32);
    let scale = vb_xform.0[0].min(vb_xform.0[3]);

    let mut ctx = RenderCtx {
        pixels: out,
        width: out_w,
        height: out_h,
        defs: &doc.defs,
        scale,
    };

    for el in &doc.elements {
        ctx.draw_element(el, &vb_xform, 1.0);
    }
}

// ── Render context ───────────────────────────────────────────────────

struct RenderCtx<'a> {
    pixels: &'a mut [u32],
    width:  u32,
    height: u32,
    defs:   &'a BTreeMap<String, Def>,
    /// Current effective SVG→pixel scale (used for stroke width and arc detail).
    scale:  f32,
}

impl<'a> RenderCtx<'a> {
    // ── Element dispatch ─────────────────────────────────────────────

    fn draw_element(&mut self, el: &Element, parent_xform: &Transform, parent_opacity: f32) {
        // Each local transform runs in its own coordinate system, before
        // the enclosing group's matrix and the root viewBox mapping.
        match el {
            Element::Group { elements, transform, opacity } => {
                let xform = parent_xform.concat(transform);
                let op = opacity * parent_opacity;
                for child in elements {
                    self.draw_element(child, &xform, op);
                }
            }

            Element::Path { cmds, style, transform } => {
                if !style.display { return; }
                let xform = parent_xform.concat(transform);
                let effective_op = style.opacity * parent_opacity;
                let polys = path::flatten(cmds, &xform, self.scale);
                self.fill(&polys, style, &xform, effective_op);
                self.stroke_polys(&polys, style, &xform, effective_op);
            }

            Element::Rect { x, y, w, h, rx, ry, style, transform } => {
                if !style.display { return; }
                let xform = parent_xform.concat(transform);
                let effective_op = style.opacity * parent_opacity;
                let polys = vec![path::rect_to_poly(*x, *y, *w, *h, *rx, *ry, &xform)];
                self.fill(&polys, style, &xform, effective_op);
                self.stroke_polys(&polys, style, &xform, effective_op);
            }

            Element::Circle { cx, cy, r, style, transform } => {
                if !style.display { return; }
                let xform = parent_xform.concat(transform);
                let effective_op = style.opacity * parent_opacity;
                let pts = path::circle_to_poly(*cx, *cy, *r, &xform, self.scale);
                let polys = vec![pts];
                self.fill(&polys, style, &xform, effective_op);
                self.stroke_polys(&polys, style, &xform, effective_op);
            }

            Element::Ellipse { cx, cy, rx, ry, style, transform } => {
                if !style.display { return; }
                let xform = parent_xform.concat(transform);
                let effective_op = style.opacity * parent_opacity;
                let pts = path::ellipse_to_poly(*cx, *cy, *rx, *ry, &xform, self.scale);
                let polys = vec![pts];
                self.fill(&polys, style, &xform, effective_op);
                self.stroke_polys(&polys, style, &xform, effective_op);
            }

            Element::Line { x1, y1, x2, y2, style, transform } => {
                if !style.display { return; }
                let xform = parent_xform.concat(transform);
                let effective_op = style.opacity * parent_opacity;
                let (ax, ay) = xform.apply(*x1, *y1);
                let (bx, by) = xform.apply(*x2, *y2);
                let polys = vec![vec![(ax, ay), (bx, by)]];
                self.stroke_polys(&polys, style, &xform, effective_op);
            }

            Element::Polyline { pts, style, transform } => {
                if !style.display { return; }
                let xform = parent_xform.concat(transform);
                let effective_op = style.opacity * parent_opacity;
                let scaled: Vec<(f32,f32)> = pts.iter().map(|(px,py)| {
                    let (tx,ty) = xform.apply(*px, *py);
                    (tx, ty)
                }).collect();
                let polys = vec![scaled];
                self.stroke_polys(&polys, style, &xform, effective_op);
            }

            Element::Polygon { pts, style, transform } => {
                if !style.display { return; }
                let xform = parent_xform.concat(transform);
                let effective_op = style.opacity * parent_opacity;
                let mut scaled: Vec<(f32,f32)> = pts.iter().map(|(px,py)| {
                    let (tx,ty) = xform.apply(*px, *py);
                    (tx, ty)
                }).collect();
                // Close polygon
                if let (Some(first), Some(last)) = (scaled.first().copied(), scaled.last().copied()) {
                    if (first.0 - last.0).abs() > 0.5 || (first.1 - last.1).abs() > 0.5 {
                        scaled.push(first);
                    }
                }
                let polys = vec![scaled];
                self.fill(&polys, style, &xform, effective_op);
                self.stroke_polys(&polys, style, &xform, effective_op);
            }
        }
    }

    // ── Fill rasterization ───────────────────────────────────────────

    /// Fill the shape using the style's fill paint.
    fn fill(&mut self, polys: &[Vec<(f32, f32)>], style: &Style, xform: &Transform, opacity: f32) {
        let alpha = clamp01(style.fill_opacity * opacity);
        if alpha < 1.0 / 255.0 || matches!(style.fill, Paint::None) { return; }
        let shade = shade(self.defs, &style.fill, polys, xform);
        self.fill_polys(polys, style.fill_rule, &shade, alpha);
    }

    /// Scanline-fill the given polylines.
    fn fill_polys(&mut self, polys: &[Vec<(f32, f32)>], fill_rule: FillRule, shade: &Shade, alpha: f32) {
        let bounds = poly_bounds(polys);
        let w = self.width as i32;
        let h = self.height as i32;

        // Determine scanline y range
        let y_min = (types::libm_floor(bounds.y) as i32).max(0);
        let y_max = types::libm_ceil(bounds.y + bounds.h) as i32;
        let y_max = y_max.min(h - 1);

        const AA_SAMPLES: [f32; 4] = [0.125, 0.375, 0.625, 0.875];
        const AA_WEIGHT: f32 = 1.0 / AA_SAMPLES.len() as f32;

        for y in y_min..=y_max {
            let mut coverage = vec![0.0_f32; w as usize];

            for sample_y in AA_SAMPLES {
                let mut crossings: Vec<f32> = Vec::new();
                let mut winding_crossings: Vec<(f32, i32)> = Vec::new();
                let yf = y as f32 + sample_y;

                for poly in polys {
                    if poly.len() < 3 { continue; }
                    // SVG fills implicitly close every subpath. Keep the
                    // original point sequence unchanged for stroke joins.
                    let mut previous = poly[poly.len() - 1];
                    for &(x1, y1) in poly {
                        let (x0, y0) = previous;
                        previous = (x1, y1);
                        if (y0 <= yf && y1 > yf) || (y1 <= yf && y0 > yf) {
                            let x = x0 + (yf - y0) * (x1 - x0) / (y1 - y0);
                            crossings.push(x);
                            let winding = if y1 > y0 { 1 } else { -1 };
                            winding_crossings.push((x, winding));
                        }
                    }
                }

                match fill_rule {
                    FillRule::NonZero => {
                        if winding_crossings.is_empty() { continue; }
                        winding_crossings.sort_by(|a, b| {
                            a.0.partial_cmp(&b.0).unwrap_or(core::cmp::Ordering::Equal)
                        });

                        let mut winding = 0;
                        let mut span_start: Option<f32> = None;

                        for (x, delta) in winding_crossings {
                            let before = winding;
                            winding += delta;

                            if before == 0 && winding != 0 {
                                span_start = Some(x);
                            } else if before != 0 && winding == 0 {
                                if let Some(start) = span_start.take() {
                                    add_span_coverage(&mut coverage, start, x, AA_WEIGHT);
                                }
                            }
                        }
                    }
                    FillRule::EvenOdd => {
                        if crossings.is_empty() { continue; }
                        crossings.sort_by(|a, b| {
                            a.partial_cmp(b).unwrap_or(core::cmp::Ordering::Equal)
                        });

                        let mut i = 0;
                        while i + 1 < crossings.len() {
                            add_span_coverage(&mut coverage, crossings[i], crossings[i + 1], AA_WEIGHT);
                            i += 2;
                        }
                    }
                }
            }

            self.fill_coverage_row(y as u32, &coverage, shade, alpha);
        }
    }

    fn fill_coverage_row(
        &mut self,
        y: u32,
        coverage: &[f32],
        shade: &Shade,
        alpha: f32,
    ) {
        let row_off = (y * self.width) as usize;
        for (x, &coverage) in coverage.iter().enumerate() {
            let coverage = clamp01(coverage);
            if coverage < 1.0 / 255.0 {
                continue;
            }
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let color = shade.color(px, py);
            let color = apply_alpha(color, alpha * coverage);
            let idx = row_off + x;
            if idx < self.pixels.len() {
                self.pixels[idx] = alpha_blend(self.pixels[idx], color);
            }
        }
    }

    // ── Stroke rasterization ─────────────────────────────────────────

    /// Rasterize the stroke of each polyline by generating a thick polygon.
    fn stroke_polys(
        &mut self,
        polys: &[Vec<(f32, f32)>],
        style: &Style,
        xform: &Transform,
        opacity: f32,
    ) {
        // A line thinner than the sampling is drawn wider and paler.
        const THINNEST: f32 = 0.5;
        let sw = style.stroke_width * self.scale;
        let pale = (sw / THINNEST).min(1.0);
        let sw = sw.max(THINNEST);
        let total_alpha = clamp01(style.stroke_opacity * opacity) * pale;
        if !(total_alpha >= 1.0 / 255.0) { return; }
        if matches!(style.stroke, Paint::None) { return; }
        let shade = shade(self.defs, &style.stroke, polys, xform);

        for poly in polys {
            if poly.len() < 2 { continue; }
            // Expand stroke into a thick polygon via offset
            let thick = stroke_expand(poly, sw * 0.5, style.stroke_linecap);
            if thick.len() < 3 { continue; }

            self.fill_polys(&[thick], FillRule::NonZero, &shade, total_alpha);
        }
    }
}

// ── Paint resolution ─────────────────────────────────────────────────

/// `polys` is the shape itself, also for its stroke.
fn shade<'d>(
    defs: &'d BTreeMap<String, Def>, paint: &Paint, polys: &[Vec<(f32, f32)>], xform: &Transform,
) -> Shade<'d> {
    match paint {
        Paint::None => Shade::Solid(0),
        Paint::Color(color) => Shade::Solid(*color),
        Paint::Url(id) => match (defs.get(id.as_str()), xform.inverse()) {
            (Some(def), Some(back)) => {
                let own: Vec<Vec<(f32, f32)>> = polys.iter()
                    .map(|poly| poly.iter().map(|&(x, y)| back.apply(x, y)).collect())
                    .collect();
                Shade::new(def, xform, poly_bounds(&own))
            }
            (Some(_), None) => Shade::Solid(0),
            (None, _) => Shade::Solid(0xFF808080),
        },
    }
}

fn add_span_coverage(coverage: &mut [f32], mut start: f32, mut end: f32, weight: f32) {
    if coverage.is_empty() {
        return;
    }
    if end < start {
        core::mem::swap(&mut start, &mut end);
    }
    if end <= 0.0 || start >= coverage.len() as f32 {
        return;
    }

    let x0 = (types::libm_floor(start) as i32).max(0);
    let x1 = (types::libm_ceil(end) as i32).min(coverage.len() as i32);
    for x in x0..x1 {
        let left = (x as f32).max(start);
        let right = ((x + 1) as f32).min(end);
        let amount = (right - left).max(0.0).min(1.0) * weight;
        coverage[x as usize] += amount;
    }
}

// ── Stroke expansion ─────────────────────────────────────────────────

/// Build a closed polygon that encloses the stroke of `poly` at half-width `hw`.
fn stroke_expand(poly: &[(f32, f32)], hw: f32, cap: LineCap) -> Vec<(f32, f32)> {
    let n = poly.len();
    if n < 2 { return Vec::new(); }

    let mut left:  Vec<(f32,f32)> = Vec::with_capacity(n + 8);
    let mut right: Vec<(f32,f32)> = Vec::with_capacity(n + 8);

    for i in 0..n {
        let (dx, dy) = seg_normal(poly, i);
        let lx = poly[i].0 + dx * hw;
        let ly = poly[i].1 + dy * hw;
        let rx = poly[i].0 - dx * hw;
        let ry = poly[i].1 - dy * hw;
        left.push((lx, ly));
        right.push((rx, ry));
    }

    // Add end cap
    let end_cap = match cap {
        LineCap::Round  => round_cap(poly[n-1], poly[n-2], hw),
        LineCap::Square => square_cap(poly[n-1], poly[n-2], hw),
        LineCap::Butt   => Vec::new(),
    };
    // Add start cap
    let start_cap = match cap {
        LineCap::Round  => round_cap(poly[0], poly[1], hw),
        LineCap::Square => square_cap(poly[0], poly[1], hw),
        LineCap::Butt   => Vec::new(),
    };

    // Combine: left forward, end cap, right backward, start cap → closed polygon
    let total = left.len() + end_cap.len() + right.len() + start_cap.len() + 1;
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&left);
    out.extend(end_cap);
    out.extend(right.iter().rev());
    out.extend(start_cap);
    if let Some(first) = out.first().copied() {
        out.push(first); // close polygon
    }
    out
}

/// Compute a unit normal vector at polyline point `i`.
fn seg_normal(poly: &[(f32, f32)], i: usize) -> (f32, f32) {
    let n = poly.len();
    let (dx, dy) = if i == 0 {
        dir(poly[0], poly[1])
    } else if i == n - 1 {
        dir(poly[n-2], poly[n-1])
    } else {
        // Average of two segment directions
        let (d1x, d1y) = dir(poly[i-1], poly[i]);
        let (d2x, d2y) = dir(poly[i], poly[i+1]);
        let ax = d1x + d2x;
        let ay = d1y + d2y;
        let len = types::libm_sqrt(ax*ax + ay*ay).max(1e-6);
        (ax / len, ay / len)
    };
    // Normal: perpendicular (rotate 90°)
    (-dy, dx)
}

fn dir(a: (f32,f32), b: (f32,f32)) -> (f32,f32) {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len = types::libm_sqrt(dx*dx + dy*dy).max(1e-6);
    (dx/len, dy/len)
}

fn round_cap(tip: (f32,f32), prev: (f32,f32), hw: f32) -> Vec<(f32,f32)> {
    use crate::types::libm_cos;
    use crate::types::libm_sin;
    use crate::types::libm_atan2;
    let angle = libm_atan2(tip.1 - prev.1, tip.0 - prev.0);
    let n = 8usize;
    let mut pts = Vec::with_capacity(n + 1);
    for i in 0..=n {
        let a = angle + core::f32::consts::PI * 0.5
              - core::f32::consts::PI * i as f32 / n as f32;
        pts.push((tip.0 + libm_cos(a) * hw, tip.1 + libm_sin(a) * hw));
    }
    pts
}

fn square_cap(tip: (f32,f32), prev: (f32,f32), hw: f32) -> Vec<(f32,f32)> {
    let (dx, dy) = dir(prev, tip);
    let nx = -dy * hw;
    let ny =  dx * hw;
    let ext_x = tip.0 + dx * hw;
    let ext_y = tip.1 + dy * hw;
    vec![
        (ext_x + nx, ext_y + ny),
        (ext_x - nx, ext_y - ny),
    ]
}

// ── Utility ───────────────────────────────────────────────────────────

/// Compute the axis-aligned bounding box of all polylines.
fn poly_bounds(polys: &[Vec<(f32, f32)>]) -> Bounds {
    let mut min_x = f32::MAX;
    let mut min_y = f32::MAX;
    let mut max_x = f32::MIN;
    let mut max_y = f32::MIN;
    for poly in polys {
        for &(x, y) in poly {
            if x < min_x { min_x = x; }
            if y < min_y { min_y = y; }
            if x > max_x { max_x = x; }
            if y > max_y { max_y = y; }
        }
    }
    if min_x > max_x {
        Bounds { x: 0.0, y: 0.0, w: 0.0, h: 0.0 }
    } else {
        Bounds { x: min_x, y: min_y, w: max_x - min_x, h: max_y - min_y }
    }
}

/// Blend ARGB8888 `src` over `dst` using the source alpha.
#[inline]
fn alpha_blend(dst: u32, src: u32) -> u32 {
    let sa = (src >> 24) & 0xFF;
    if sa == 255 { return src; }
    if sa == 0   { return dst; }
    let da = (dst >> 24) & 0xFF;
    let inv_sa = 255 - sa;
    let out_a = sa + (da * inv_sa + 127) / 255;
    if out_a == 0 {
        return 0;
    }

    let blend_ch = |shift: u32| -> u32 {
        let sc = (src >> shift) & 0xFF;
        let dc = (dst >> shift) & 0xFF;
        let dst_part = (dc * da * inv_sa + 127) / 255;
        let premul = sc * sa + dst_part;
        (premul + out_a / 2) / out_a
    };
    (out_a << 24)
      | (blend_ch(16) << 16)
      | (blend_ch( 8) <<  8)
      |  blend_ch( 0)
}

/// Scale the alpha channel of an ARGB8888 colour by `factor` ∈ [0, 1].
#[inline]
fn apply_alpha(color: u32, factor: f32) -> u32 {
    if factor >= 1.0 { return color; }
    let a = ((color >> 24) as f32 * factor) as u32;
    (a << 24) | (color & 0x00FFFFFF)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser;

    #[test]
    fn alpha_blend_keeps_transparent_destination_transparent() {
        assert_eq!(alpha_blend(0x00000000, 0x80FFFFFF), 0x80FFFFFF);
        assert_eq!(alpha_blend(0x00000000, 0x40000000), 0x40000000);
    }

    #[test]
    fn magnified_quarters_diameters_and_ellipses_match_the_same_outline() {
        let doc = parser::parse(br#"
            <svg viewBox="0 0 600 200">
                <path transform="scale(100000)" d="M.0018 .001
                    A.0008 .0006 0 0 1 .001 .0016 A.0008 .0006 0 0 1 .0002 .001
                    A.0008 .0006 0 0 1 .001 .0004 A.0008 .0006 0 0 1 .0018 .001Z"/>
                <g transform="scale(100)">
                    <ellipse cx="3" cy="1" rx=".8" ry=".6"/>
                    <path d="M5.8 1A.8 .6 0 0 1 4.2 1A.8 .6 0 0 1 5.8 1Z"/>
                </g>
            </svg>
        "#).unwrap();
        let mut pixels = vec![0u32; 600 * 200];
        render(&doc, &mut pixels, 600, 200, 0);
        for (i, pixel) in pixels.iter().enumerate() {
            let x = (i % 200) as f32 + 0.5 - 100.;
            let y = (i / 600) as f32 + 0.5 - 100.;
            // Ignore the one-pixel antialiasing band around the ideal curve.
            let r = ((x / 80.).powi(2) + (y / 60.).powi(2)).sqrt();
            if (r - 1.).abs() > 1. / 60. {
                assert_eq!(*pixel >> 24, if r < 1. { 255 } else { 0 },
                    "unexpected coverage at {},{}", i % 600, i / 600);
            }
        }
    }

    #[test]
    fn one_size_alone_keeps_the_ratio_of_the_view_box() {
        for size in ["height='5'", "width='10' height='auto'", "width='100%' height='5'", ""] {
            let text = alloc::format!("<svg viewBox='0 0 40 20' {size}><rect width='40' height='20'/></svg>");
            let doc = parser::parse(text.as_bytes()).unwrap();
            assert_eq!(doc.width, doc.height * 2.0, "{size}");
            let mut pixels = vec![0u32; 40 * 20];
            render(&doc, &mut pixels, 40, 20, 0);
            assert!([0, 39, 40 * 19, 40 * 20 - 1].iter().all(|&at| pixels[at] >> 24 == 255), "{size}");
        }
    }

    #[test]
    fn the_root_places_its_view_box() {
        let sides = |fit: &str| {
            let text = alloc::format!("<svg viewBox='0 0 10 10' preserveAspectRatio='{fit}'><rect width='10' height='10'/></svg>");
            let mut pixels = vec![0u32; 40 * 20];
            render(&parser::parse(text.as_bytes()).unwrap(), &mut pixels, 40, 20, 0);
            [1, 12, 27, 38].map(|x| pixels[10 * 40 + x] >> 24 == 255)
        };
        assert_eq!(sides("xMidYMid"), [false, true, true, false]);
        assert_eq!(sides("xMinYMid meet"), [true, true, false, false]);
        assert_eq!(sides("xMaxYMax"), [false, false, true, true]);
        assert_eq!(sides("none"), [true; 4]);
        assert_eq!(sides("xMidYMid slice"), [true; 4]);
    }

    #[test]
    fn an_inner_svg_keeps_the_outer_size_and_fits_its_own_view_box() {
        let alpha = |body: &str, at: &[(usize, usize)]| {
            let text = alloc::format!("<svg viewBox='0 0 10 10' width='10' height='10'>{body}</svg>");
            let mut pixels = vec![0u32; 30 * 30];
            render(&parser::parse(text.as_bytes()).unwrap(), &mut pixels, 30, 30, 0);
            at.iter().map(|&(x, y)| pixels[y * 30 + x] >> 24).collect::<Vec<_>>()
        };
        // Sprite symbols without a view box, drawn at three times the size.
        let all = "<rect width='100%' height='100%'/>";
        let sprite = alloc::format!("<svg width='100%' height='100%'>{all}</svg>");
        assert_eq!(alpha(&sprite, &[(1, 1), (28, 28)]), [255, 255]);
        // Its own units, centred in the outer square.
        let wide = "<svg viewBox='0 0 40 20'><rect width='40' height='20'/></svg>";
        assert_eq!(alpha(wide, &[(15, 3), (1, 15), (28, 15), (15, 27)]), [0, 255, 255, 0]);
        let stretched = "<svg viewBox='0 0 40 20' preserveAspectRatio='none'><rect width='40' height='20'/></svg>";
        assert_eq!(alpha(stretched, &[(15, 3), (15, 27)]), [255, 255]);
        // Position and size; what follows is back in the outer units.
        let placed = "<svg x='5' y='5' width='5' height='5' viewBox='0 0 1 1'><rect width='1' height='1'/></svg>\
            <rect width='2' height='2'/>";
        assert_eq!(alpha(placed, &[(2, 2), (10, 10), (17, 17), (28, 28)]), [255, 0, 255, 255]);
        assert_eq!(alpha("<svg width='0'><rect width='9' height='9'/></svg>", &[(3, 3)]), [0]);
    }

    /// The red share of the pixels `at` of a gradient from black to red.
    fn reds(shape: &str, gradient: &str, side: u32, at: &[(u32, u32)]) -> Vec<i32> {
        let text = alloc::format!("<svg viewBox='0 0 10 10'><defs>{gradient}</defs>{shape}</svg>")
            .replace("STOPS", "<stop stop-color='#000'/><stop offset='1' stop-color='#f00'/>");
        let mut pixels = vec![0u32; (side * side) as usize];
        render(&parser::parse(text.as_bytes()).unwrap(), &mut pixels, side, side, 0);
        at.iter().map(|&(x, y)| (pixels[(y * side + x) as usize] >> 16 & 0xFF) as i32).collect()
    }

    fn near(found: Vec<i32>, expected: &[i32]) {
        assert!(found.len() == expected.len() && found.iter().zip(expected).all(|(a, b)| (a - b).abs() <= 6),
            "{found:?} instead of {expected:?}");
    }

    #[test]
    fn gradients_scale_and_turn_with_their_shape() {
        let all = "<rect width='10' height='10' fill='url(#a)'/>";
        let user = "gradientUnits='userSpaceOnUse'";
        // The same share of the way at every size of the picture.
        for side in [10, 40, 100] {
            let q = side / 4;
            let expected = [255 * q as i32 / side as i32, 255 * 3 * q as i32 / side as i32];
            let half = 128 / side as i32;
            near(reds(all, &alloc::format!("<linearGradient id='a' {user} x1='0' x2='10' y1='0' y2='0'>STOPS</linearGradient>"),
                side, &[(q, 1), (3 * q, 1)]), &expected.map(|red| red + half));
        }
        // Moved shapes take their coordinate system along.
        near(reds("<g transform='translate(5 0) scale(.5)'><rect width='10' height='10' fill='url(#a)'/></g>",
            &alloc::format!("<linearGradient id='a' {user} x1='0' x2='10' y1='0' y2='0'>STOPS</linearGradient>"),
            100, &[(50, 10), (75, 10), (99, 10)]), &[3, 130, 253]);
        // Turned relative to the shape: from top to bottom.
        near(reds(all, "<linearGradient id='a' gradientTransform='rotate(90)'>STOPS</linearGradient>",
            100, &[(10, 25), (90, 25), (50, 75)]), &[65, 65, 193]);
        // An ellipse in a wide shape reaches both edges at the same time.
        near(reds("<rect width='10' height='5' fill='url(#a)'/>", "<radialGradient id='a'>STOPS</radialGradient>",
            100, &[(50, 25), (99, 25), (50, 49), (75, 25)]), &[7, 252, 250, 130]);
        // A flattened circle.
        near(reds(all, &alloc::format!("<radialGradient id='a' {user} cx='0' cy='0' r='1' \
            gradientTransform='matrix(10 0 0 5 0 0)'>STOPS</radialGradient>"),
            100, &[(50, 0), (0, 25), (0, 75)]), &[129, 130, 255]);
        // Seen from a focal point at the left.
        near(reds(all, "<radialGradient id='a' fx='.25'>STOPS</radialGradient>",
            100, &[(25, 50), (62, 50), (12, 50)]), &[2, 128, 128]);
        // The stroke uses the box of the shape, without its own width.
        near(reds("<path d='M2 5H8V6' stroke='url(#a)' stroke-width='2' fill='none'/>",
            "<linearGradient id='a'>STOPS</linearGradient>", 100, &[(35, 50), (65, 50)]), &[66, 193]);
    }

    #[test]
    fn thin_lines_stay_visible() {
        let mut pixels = vec![0u32; 400];
        let text = b"<svg viewBox='0 0 200 200'><path d='M0 105H200' stroke='red' stroke-width='2'/></svg>";
        render(&parser::parse(text).unwrap(), &mut pixels, 20, 20, 0);
        let alpha: u32 = (0..20).map(|y| pixels[y * 20 + 10] >> 24).sum();
        assert!((40..=64).contains(&alpha), "{alpha}");
    }

    #[test]
    fn a_gradient_takes_its_stops_from_one_that_comes_later() {
        let red = "<stop stop-color='red'/><stop offset='1' stop-color='red'/>";
        for (defs, expected) in [
            (alloc::format!("<radialGradient id='a' href='#b'/><linearGradient id='b'>{red}</linearGradient>"), 0xFFFF0000),
            (alloc::format!("<linearGradient id='b'>{red}</linearGradient><radialGradient id='a' xlink:href='#b'/>"), 0xFFFF0000),
            (alloc::format!("<linearGradient id='a' href='#c'/><linearGradient id='c' href='#b'/>\
                <linearGradient id='b'>{red}</linearGradient>"), 0xFFFF0000),
        ] {
            let text = alloc::format!("<svg viewBox='0 0 10 10'><defs>{defs}</defs><rect width='10' height='10' fill='url(#a)'/></svg>");
            let mut pixels = vec![0u32; 100];
            render(&parser::parse(text.as_bytes()).unwrap(), &mut pixels, 10, 10, 0);
            assert_eq!(pixels[55], expected, "{defs}");
        }
        // References in a circle end.
        assert!(parser::parse(b"<svg viewBox='0 0 1 1'><linearGradient id='a' href='#b'/><linearGradient id='b' href='#a'/></svg>").is_some());
    }

    #[test]
    fn a_used_element_takes_its_look_from_the_place_of_use() {
        let color = |body: &str| {
            let text = alloc::format!("<svg viewBox='0 0 10 10'>{body}</svg>");
            let mut pixels = vec![0u32; 100];
            render(&parser::parse(text.as_bytes()).unwrap(), &mut pixels, 10, 10, 0);
            [pixels[22], pixels[77]]
        };
        let (red, blue) = (0xFFFF0000, 0xFF0000FF);
        let shape = "<defs><rect id='r' width='5' height='5'/></defs>";
        assert_eq!(color(&alloc::format!("{shape}<use href='#r' x='5' y='5' fill='blue'/>")), [0, blue]);
        // Colours of its own stay, and the target may come later.
        assert_eq!(color("<g fill='blue'><use href='#g'/></g><defs><g id='g' transform='translate(5 5)'>\
            <rect width='5' height='5'/><rect x='-5' y='-5' width='5' height='5' fill='red'/></g></defs>"), [red, blue]);
        // Uses in a symbol, which fills the place given.
        assert_eq!(color("<defs><symbol id='s' viewBox='0 0 1 1'><use href='#p'/></symbol><path id='p' d='M0 0h1v1H0z'/></defs>\
            <use href='#s' width='5' height='5' style='fill:red'/>"), [red, 0]);
        // References in a circle end.
        assert_eq!(color("<g id='a'><use href='#a'/><rect width='5' height='5' fill='red'/></g>"), [red, 0]);
        // The opacity of a group counts once.
        assert!((127..=128).contains(&(color("<g opacity='.5'><rect width='5' height='5'/></g>")[0] >> 24)));
    }

    #[test]
    fn broken_number_lists_end_and_percentages_use_the_viewport() {
        let dot = |head: &str| {
            let text = alloc::format!("<svg {head}><circle cx='50%' cy='50%' r='4'/></svg>");
            let mut pixels = vec![0u32; 40 * 20];
            let doc = parser::parse_for(text.as_bytes(), (40.0, 20.0)).unwrap();
            render(&doc, &mut pixels, 40, 20, 0);
            (pixels[10 * 40 + 20] >> 24, pixels[2 * 40 + 20] >> 24, pixels[0])
        };
        // An invalid view box is ignored.
        assert_eq!(dot("viewBox='0 0 100% 100%'"), (255, 0, 0));
        assert_eq!(dot("viewBox='0 0 40'"), (255, 0, 0));
        assert_eq!(dot("viewBox='0 0 80 40'"), (255, 0, 0));
        assert_eq!(dot("width='40' height='20'"), (255, 0, 0));
        assert_eq!(types::parse_floats("1,2 3-4.5e1.5 x 7"), [1.0, 2.0, 3.0, -45.0, 0.5]);
        for text in ["%", "+", "-,", ".", "e", "1e", "é", "1é2"] {
            types::parse_floats(text);
            crate::path::parse_path_d(text);
        }
    }

    #[test]
    fn child_transforms_precede_group_and_viewbox_mapping() {
        let doc = parser::parse(br#"
            <svg viewBox="-10 -10 20 20" fill="none">
              <g transform="translate(2 0)" stroke="red" stroke-width="1">
                <ellipse rx="7" ry="3" transform="rotate(90)"/>
              </g>
            </svg>
        "#).unwrap();
        let mut pixels = [0u32; 100 * 100];
        render(&doc, &mut pixels, 100, 100, 0);
        // Vertical ellipse around (60,50) with radii 15 and 35.
        for (x,y) in [(45,50), (75,50), (60,15), (60,85)] {
            assert_ne!(pixels[y*100+x] >> 24, 0, "missing stroke at {x},{y}");
        }
        assert_eq!(pixels[50 * 100 + 60], 0, "inherited fill=none");
        assert_eq!(pixels[50 * 100 + 26], 0);
    }

    #[test]
    fn fill_closes_each_open_subpath_but_stroke_preserves_open_ends() {
        fn pixels(svg: &[u8]) -> [u32; 400] {
            let doc = parser::parse(svg).unwrap();
            let mut pixels = [0; 400];
            render(&doc, &mut pixels, 20, 20, 0);
            pixels
        }
        let closed = pixels(br#"<svg viewBox="0 0 20 20"><path d="M18 10L2 2L2 18Z" fill="white"/></svg>"#);
        let open = pixels(br#"<svg viewBox="0 0 20 20"><path d="M18 10L2 2L2 18" fill="white"/></svg>"#);
        assert_ne!(closed[13 * 20 + 4], 0);
        assert!(open == closed);
        let halves = pixels(br#"<svg viewBox="0 0 20 20"><path fill-rule="evenodd" d="M18 10L2 2L2 10 M18 10L2 10L2 18" fill="white"/></svg>"#);
        assert!(halves == closed);
        let stroke = pixels(br#"<svg viewBox="0 0 20 20"><path d="M18 10L2 2L2 18" fill="none" stroke="white" stroke-width="2"/></svg>"#);
        assert_ne!(stroke[6 * 20 + 10], 0);
        assert_eq!(stroke[14 * 20 + 10], 0);
    }

    #[test]
    fn white_svg_antialias_edges_stay_white_not_gray() {
        let svg = br#"
            <svg width="10" height="10" viewBox="0 0 10 10" xmlns="http://www.w3.org/2000/svg">
              <circle cx="5" cy="5" r="4.2" fill="white"/>
            </svg>
        "#;
        let doc = parser::parse(svg).expect("parse svg");
        let mut pixels = [0u32; 100];
        render(&doc, &mut pixels, 10, 10, 0x00000000);

        let mut saw_partial_edge = false;
        for px in pixels {
            let alpha = px >> 24;
            if alpha > 0 && alpha < 255 {
                saw_partial_edge = true;
                assert_eq!(px & 0x00FFFFFF, 0x00FFFFFF);
            }
        }
        assert!(saw_partial_edge, "expected antialiased edge pixels");
    }
}
