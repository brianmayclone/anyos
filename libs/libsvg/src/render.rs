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
        stencils: &doc.stencils,
        scale,
        silhouette: false,
        depth: 0,
    };

    for el in &doc.elements {
        ctx.draw_element(el, &vb_xform, 1.0);
    }
}

// ── Render context ───────────────────────────────────────────────────

pub(crate) struct RenderCtx<'a> {
    pub pixels: &'a mut [u32],
    pub width:  u32,
    pub height: u32,
    pub defs:   &'a BTreeMap<String, Def>,
    pub stencils: &'a BTreeMap<String, Stencil>,
    /// Current effective SVG→pixel scale (used for arc detail).
    pub scale:  f32,
    /// Only the outlines count, inside a clip path.
    pub silhouette: bool,
    pub depth: u32,
}

impl<'a> RenderCtx<'a> {
    // ── Element dispatch ─────────────────────────────────────────────

    pub fn draw_element(&mut self, el: &Element, parent_xform: &Transform, parent_opacity: f32) {
        // Each local transform runs in its own coordinate system, before
        // the enclosing group's matrix and the root viewBox mapping.
        if let Element::Group { elements, transform, opacity, clip, mask } = el {
            let xform = parent_xform.concat(transform);
            return self.draw_group(elements, &xform, opacity * parent_opacity, clip.as_deref(), mask.as_deref());
        }
        let Some((lines, xform, style)) = shape_lines(el, parent_xform) else { return };
        let opacity = style.opacity * parent_opacity;
        if !matches!(el, Element::Line { .. }) {
            self.fill(&lines, style, &xform, opacity);
        }
        self.stroke(&lines, style, &xform, opacity);
    }

    // ── Fill rasterization ───────────────────────────────────────────

    /// Fill the shape using the style's fill paint.
    fn fill(&mut self, lines: &[Vec<(f32, f32)>], style: &Style, xform: &Transform, opacity: f32) {
        if self.silhouette {
            return self.fill_polys(lines, style.clip_rule, &Shade::Solid(0xFFFFFFFF), 1.0);
        }
        let alpha = clamp01(style.fill_opacity * opacity);
        if alpha < 1.0 / 255.0 || matches!(style.fill, Paint::None) { return; }
        let shade = shade(self.defs, &style.fill, lines, xform);
        self.fill_polys(lines, style.fill_rule, &shade, alpha);
    }

    /// Scanline-fill the given polylines.
    fn fill_polys(&mut self, polys: &[Vec<(f32, f32)>], fill_rule: FillRule, shade: &Shade, alpha: f32) {
        // Lines looked at within each row. Small icons need more of them, and
        // have few rows.
        let samples = match self.width.max(self.height) { 0..=64 => 16, 65..=256 => 8, _ => 4 };
        let weight = 1.0 / samples as f32;

        let mut sides: Vec<Side> = Vec::new();
        for poly in polys.iter().filter(|poly| poly.len() >= 3) {
            // SVG fills implicitly close every subpath.
            let mut from = poly[poly.len() - 1];
            for &to in poly {
                if from.1 != to.1 && from.1.max(to.1) > 0.0 && from.1.min(to.1) < self.height as f32 {
                    sides.push(Side::new(from, to));
                }
                from = to;
            }
        }
        sides.sort_unstable_by(|a, b| a.top.total_cmp(&b.top));
        let Some(first) = sides.first() else { return };

        let mut coverage = vec![0.0_f32; self.width as usize];
        let mut waiting = sides.iter().peekable();
        let mut active: Vec<&Side> = Vec::new();
        let mut crossings: Vec<(f32, i32)> = Vec::new();
        for y in (types::libm_floor(first.top) as i32).max(0)..self.height as i32 {
            if active.is_empty() && waiting.peek().is_none() { break; }
            let (mut left, mut right) = (f32::MAX, f32::MIN);
            for sample in 0..samples {
                let at = y as f32 + (sample as f32 + 0.5) * weight;
                while let Some(side) = waiting.next_if(|side| side.top <= at) { active.push(side); }
                active.retain(|side| side.bottom > at);
                crossings.clear();
                crossings.extend(active.iter().map(|side| (side.x + (at - side.y) * side.slope, side.winding)));
                crossings.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
                let (Some(&(start, _)), Some(&(end, _))) = (crossings.first(), crossings.last()) else { continue };
                (left, right) = (left.min(start), right.max(end));
                let (mut winding, mut start) = (0, 0.0);
                for &(x, turn) in &crossings {
                    let before = winding;
                    winding = match fill_rule {
                        FillRule::NonZero => winding + turn,
                        FillRule::EvenOdd => winding ^ 1,
                    };
                    if before == 0 {
                        start = x;
                    } else if winding == 0 {
                        add_span_coverage(&mut coverage, start, x, weight);
                    }
                }
            }
            let from = (types::libm_floor(left).max(0.0) as usize).min(coverage.len());
            let to = (types::libm_ceil(right).max(0.0) as usize).min(coverage.len());
            if from < to {
                self.fill_coverage_row(y as u32, from, &coverage[from..to], shade, alpha);
                coverage[from..to].fill(0.0);
            }
        }
    }

    fn fill_coverage_row(&mut self, y: u32, from: usize, coverage: &[f32], shade: &Shade, alpha: f32) {
        let start = y as usize * self.width as usize + from;
        let pixels = &mut self.pixels[start..start + coverage.len()];
        for (x, (pixel, &coverage)) in pixels.iter_mut().zip(coverage).enumerate() {
            let coverage = clamp01(coverage);
            if coverage < 1.0 / 255.0 {
                continue;
            }
            let color = shade.color((from + x) as f32 + 0.5, y as f32 + 0.5);
            *pixel = alpha_blend(*pixel, apply_alpha(color, alpha * coverage));
        }
    }

    // ── Stroke rasterization ─────────────────────────────────────────

    fn stroke(&mut self, lines: &[Vec<(f32, f32)>], style: &Style, xform: &Transform, opacity: f32) {
        // A line thinner than the sampling is drawn wider and paler.
        const THINNEST: f32 = 0.5;
        if matches!(style.stroke, Paint::None) || self.silhouette { return; }
        let scale = path::device_scale(xform);
        let wide = style.stroke_width * scale;
        let alpha = clamp01(style.stroke_opacity * opacity) * (wide / THINNEST).min(1.0);
        if !(alpha >= 1.0 / 255.0) { return; }
        // The pen moves in the coordinate system of the shape.
        let Some(own) = own_lines(lines, xform) else { return };
        let mut outline = crate::stroke::outline(&own, style, wide.max(THINNEST) / scale, scale);
        for point in outline.iter_mut().flatten() { *point = xform.apply(point.0, point.1); }
        let shade = shade(self.defs, &style.stroke, lines, xform);
        self.fill_polys(&outline, FillRule::NonZero, &shade, alpha);
    }
}

/// One side of a polygon, from its upper end down.
struct Side {
    top: f32,
    bottom: f32,
    /// A point on it, and the way sideways per row.
    x: f32,
    y: f32,
    slope: f32,
    winding: i32,
}

impl Side {
    fn new(from: (f32, f32), to: (f32, f32)) -> Side {
        Side {
            top: from.1.min(to.1), bottom: from.1.max(to.1),
            x: from.0, y: from.1, slope: (to.0 - from.0) / (to.1 - from.1),
            winding: if to.1 > from.1 { 1 } else { -1 },
        }
    }
}

/// The lines of a visible shape in the picture, with the whole transform and
/// the style.
pub(crate) fn shape_lines<'e>(el: &'e Element, parent: &Transform) -> Option<(Vec<Vec<(f32, f32)>>, Transform, &'e Style)> {
    let (style, transform) = match el {
        Element::Path { style, transform, .. } | Element::Rect { style, transform, .. }
        | Element::Circle { style, transform, .. } | Element::Ellipse { style, transform, .. }
        | Element::Line { style, transform, .. } | Element::Polyline { style, transform, .. }
        | Element::Polygon { style, transform, .. } => (style, transform),
        Element::Group { .. } => return None,
    };
    if !style.display { return None; }
    let xform = parent.concat(transform);
    let scale = path::device_scale(&xform);
    let lines = match el {
        Element::Path { cmds, .. } => path::flatten(cmds, &xform, scale),
        Element::Rect { x, y, w, h, rx, ry, .. } => vec![path::rect_to_poly(*x, *y, *w, *h, *rx, *ry, &xform)],
        Element::Circle { cx, cy, r, .. } => vec![path::circle_to_poly(*cx, *cy, *r, &xform, scale)],
        Element::Ellipse { cx, cy, rx, ry, .. } => vec![path::ellipse_to_poly(*cx, *cy, *rx, *ry, &xform, scale)],
        Element::Line { x1, y1, x2, y2, .. } => vec![vec![xform.apply(*x1, *y1), xform.apply(*x2, *y2)]],
        Element::Polyline { pts, .. } | Element::Polygon { pts, .. } => {
            let mut line: Vec<(f32, f32)> = pts.iter().map(|&(x, y)| xform.apply(x, y)).collect();
            if matches!(el, Element::Polygon { .. }) && line.first() != line.last() { line.extend(line.first().copied()); }
            vec![line]
        }
        Element::Group { .. } => return None,
    };
    Some((lines, xform, style))
}

/// Back from the picture to the coordinate system of the shape.
fn own_lines(lines: &[Vec<(f32, f32)>], xform: &Transform) -> Option<Vec<Vec<(f32, f32)>>> {
    let back = xform.inverse()?;
    Some(lines.iter().map(|line| line.iter().map(|&(x, y)| back.apply(x, y)).collect()).collect())
}

// ── Paint resolution ─────────────────────────────────────────────────

/// `polys` is the shape itself, also for its stroke.
fn shade<'d>(
    defs: &'d BTreeMap<String, Def>, paint: &Paint, polys: &[Vec<(f32, f32)>], xform: &Transform,
) -> Shade<'d> {
    match paint {
        Paint::None => Shade::Solid(0),
        Paint::Color(color) => Shade::Solid(*color),
        Paint::Url(id) => match (defs.get(id.as_str()), own_lines(polys, xform)) {
            (Some(def), Some(own)) => Shade::new(def, xform, poly_bounds(&own)),
            // A paint that is missing or not known paints nothing.
            _ => Shade::Solid(0),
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

// ── Utility ───────────────────────────────────────────────────────────

/// Compute the axis-aligned bounding box of all polylines.
pub(crate) fn poly_bounds(polys: &[Vec<(f32, f32)>]) -> Bounds {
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
pub(crate) fn alpha_blend(dst: u32, src: u32) -> u32 {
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
pub(crate) fn apply_alpha(color: u32, factor: f32) -> u32 {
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
    fn missing_paints_leave_the_picture_empty() {
        let doc = parser::parse(br##"<svg viewBox="0 0 4 4"><rect width="4" height="4" fill="url(#nowhere)" stroke="url(#nowhere)"/></svg>"##).unwrap();
        let mut pixels = vec![0u32; 16];
        render(&doc, &mut pixels, 4, 4, 0);
        assert_eq!(pixels, [0; 16]);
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

    /// The colours of some pixels of a drawing 24 units wide, ten times as large.
    fn colors(body: &str, at: &[(usize, usize)]) -> Vec<u32> {
        let text = alloc::format!("<svg viewBox='0 0 24 24'>{body}</svg>");
        let mut pixels = vec![0u32; 240 * 240];
        render(&parser::parse(text.as_bytes()).unwrap(), &mut pixels, 240, 240, 0);
        at.iter().map(|&(x, y)| pixels[y * 240 + x]).collect()
    }

    #[test]
    fn clip_paths_cut_shapes_and_groups() {
        const RED: u32 = 0xFFFF0000;
        let half = "<clipPath id='c'><rect width='12' height='24' fill='none'/></clipPath>";
        let all = "<rect width='24' height='24' fill='red'/>";
        for body in [
            alloc::format!("{half}<g clip-path='url(#c)'>{all}</g>"),
            // Named before it exists, on a shape, from a style.
            alloc::format!("<rect width='24' height='24' style='fill:red;clip-path:url(\"#c\")'/>{half}"),
            alloc::format!("<clipPath id='c' clipPathUnits='objectBoundingBox'><path d='M0 0H.5V1H0Z'/></clipPath>\
                <rect width='24' height='24' fill='red' clip-path='url(#c)'/>"),
            alloc::format!("<clipPath id='c' transform='scale(.5 1)'>{all}</clipPath><g clip-path='url(#c)'>{all}</g>"),
        ] {
            assert_eq!(colors(&body, &[(60, 120), (180, 120)]), [RED, 0], "{body}");
        }
        // The transform of the shape moves its clip path, too.
        assert_eq!(colors(&alloc::format!("{half}<rect transform='translate(6 0)' width='24' height='24' fill='red' clip-path='url(#c)'/>"),
            &[(30, 9), (90, 9), (170, 9), (190, 9)]), [0, RED, RED, 0]);
        // An unknown name does nothing, an empty clip path hides everything,
        // one that cuts itself ends.
        assert_eq!(colors("<rect width='24' height='24' fill='red' clip-path='url(#x)'/>", &[(9, 9)]), [RED]);
        assert_eq!(colors("<clipPath id='c'/><rect width='24' height='24' fill='red' clip-path='url(#c)'/>", &[(9, 9)]), [0]);
        colors(&alloc::format!("<clipPath id='c' clip-path='url(#c)'>{all}</clipPath><g clip-path='url(#c)'>{all}</g>"), &[(9, 9)]);
    }

    #[test]
    fn masks_count_brightness_or_opacity() {
        let mask = |attributes: &str, color: &str| colors(&alloc::format!(
            "<mask id='m' {attributes}><rect width='24' height='24' fill='{color}'/></mask>\
             <rect width='24' height='24' fill='#00f' mask='url(#m)'/>"), &[(120, 120)])[0] >> 24;
        assert_eq!([mask("", "white"), mask("", "black"), mask("style='mask-type:alpha'", "black")], [255, 0, 255]);
        assert!((52..=56).contains(&mask("", "red")) && (126..=129).contains(&mask("", "rgb(255 255 255/50%)")));
        // Nothing shows outside of the region.
        assert_eq!(colors("<mask id='m' width='.5'><rect width='24' height='24' fill='white'/></mask>\
            <rect width='24' height='24' fill='blue' mask='url(#m)'/>", &[(90, 9), (100, 9)]), [0xFF0000FF, 0]);
    }

    #[test]
    fn the_opacity_of_a_group_counts_for_the_whole() {
        let found = colors("<g opacity='.5'><rect width='16' height='24' fill='red'/><rect x='8' width='16' height='24' fill='blue'/></g>",
            &[(40, 9), (120, 9), (200, 9)]);
        assert_eq!(found[1], found[2]);
        assert!((127..=128).contains(&(found[1] >> 24)));
    }

    #[test]
    fn strokes_have_corners_ends_and_dashes() {
        let ink = |attributes: &str, at: &[(usize, usize)]| {
            colors(&alloc::format!("<path fill='none' stroke='#000' stroke-width='4' {attributes}/>"), at)
                .into_iter().map(|color| color >> 24).collect::<Vec<_>>()
        };
        let square = "d='M6 6H18V18H6Z'";
        let corners = [(42, 42), (198, 42), (198, 198), (42, 198)];
        assert_eq!(ink(square, &corners), [255; 4]);
        assert_eq!(ink(&alloc::format!("{square} stroke-linejoin='round'"), &corners), [0; 4]);
        assert_eq!(ink(&alloc::format!("{square} stroke-linejoin='bevel'"), &corners), [0; 4]);
        // The sides are as wide as the line, right up to the corners.
        assert_eq!(ink(square, &[(120, 42), (120, 78), (120, 82), (78, 78), (82, 82)]), [255, 255, 0, 255, 0]);
        // Ends.
        let ends = [(45, 120), (45, 104), (75, 104)];
        assert_eq!(ink("d='M6 12H18'", &ends), [0, 0, 255]);
        assert_eq!(ink("d='M6 12H18' stroke-linecap='round'", &ends), [255, 0, 255]);
        assert_eq!(ink("d='M6 12H18' stroke-linecap='square'", &ends), [255, 255, 255]);
        // A point is as round as the end of a line.
        assert_eq!(ink("d='M12 12h0' stroke-linecap='round'", &[(120, 120), (105, 120), (104, 104)]), [255, 255, 0]);
        // Dashes of four, gaps of two, from the second unit on.
        assert_eq!(ink("d='M0 12H24' stroke-dasharray='4 2' stroke-dashoffset='1'",
            &[(20, 120), (40, 120), (60, 120), (89, 120), (100, 120)]), [255, 0, 255, 255, 0]);
        // The scale of a group widens the line.
        assert_eq!(colors("<g transform='scale(4)'><path stroke='#000' d='M0 3H6'/></g>", &[(120, 102), (120, 138), (120, 145)])
            .into_iter().map(|color| color >> 24).collect::<Vec<_>>(), [255, 255, 0]);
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
