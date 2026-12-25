//! TrueType glyph rasterizer — converts outline data into 8-bit coverage bitmaps.
//!
//! Uses pure integer fixed-point arithmetic (8 fractional bits) for no_std
//! compatibility.  The rasterizer walks each contour, flattens quadratic Bezier
//! curves into line segments, and then computes per-pixel signed area coverage
//! with a scanline accumulator.

use alloc::vec;
use alloc::vec::Vec;
use super::ttf::{GlyphOutline, GlyphPoint};
use super::grid_fit::VerticalFit;

/// Rasterized glyph as a row-major 8-bit coverage bitmap.
pub struct GlyphBitmap {
    pub width: u32,
    pub height: u32,
    pub x_offset: i32,
    pub y_offset: i32,
    pub coverage: Vec<u8>,
}

const FP_SHIFT: i32 = 8;
const FP_ONE: i32 = 1 << FP_SHIFT;

#[inline(always)]
fn fp_mul(a: i32, b: i32) -> i32 { ((a as i64 * b as i64) >> FP_SHIFT) as i32 }

#[inline(always)]
fn fp_floor(v: i32) -> i32 { v >> FP_SHIFT }

#[inline(always)]
fn fp_ceil(v: i32) -> i32 { (v + FP_ONE - 1) >> FP_SHIFT }

#[derive(Clone)]
struct Edge { x0: i32, y0: i32, x1: i32, y1: i32, winding: i32 }

/// Where and how a glyph is placed on the pixel grid.
#[derive(Clone, Copy, Default)]
pub struct Placement<'a> {
    /// Offset to the right in 1/256 pixel, below one pixel.
    pub shift: i32,
    pub fit: Option<&'a VerticalFit>,
}

/// `size` is in 1/64 of a pixel.
pub fn rasterize(outline: &GlyphOutline, size: u32, units_per_em: u16, at: Placement) -> Option<GlyphBitmap> {
    rasterize_impl(outline, size, units_per_em, 1, at)
}

pub fn rasterize_subpixel(outline: &GlyphOutline, size: u32, units_per_em: u16, at: Placement) -> Option<GlyphBitmap> {
    rasterize_impl(outline, size, units_per_em, 3, at)
}

fn rasterize_impl(outline: &GlyphOutline, size: u32, units_per_em: u16, h_scale: u32, at: Placement) -> Option<GlyphBitmap> {
    if outline.points.is_empty() || outline.contour_ends.is_empty() { return None; }
    if units_per_em == 0 || size == 0 { return None; }
    let scale_fp = ((size as i64 * FP_ONE as i64 * FP_ONE as i64) / (units_per_em as i64 * 64)) as i32;
    if scale_fp == 0 { return None; }
    let scale_x_fp = scale_fp * h_scale as i32;
    let scale_y_fp = scale_fp;
    let shift = at.shift * h_scale as i32;
    let map_x = |x: i16| fp_mul(x as i32, scale_x_fp) + shift;
    let map_y = |y: i16| match at.fit {
        Some(fit) => fit.map(y as i32),
        None => fp_mul(y as i32, scale_y_fp),
    };
    let bbox_x_min = map_x(outline.x_min);
    let bbox_y_min = map_y(outline.y_min);
    let bbox_x_max = map_x(outline.x_max);
    let bbox_y_max = map_y(outline.y_max);
    let pad: i32 = 1;
    // LCD samples must start on an R subpixel and end on B, including
    // negative left bearings. Keep one full pixel for the FIR fringe.
    let step = h_scale as i32;
    let px_x_min = (fp_floor(bbox_x_min).div_euclid(step) - pad) * step;
    let px_y_min = fp_floor(bbox_y_min) - pad;
    let px_x_max = ((fp_ceil(bbox_x_max) + step - 1).div_euclid(step) + pad) * step;
    let px_y_max = fp_ceil(bbox_y_max) + pad;
    let width = (px_x_max - px_x_min) as u32;
    let height = (px_y_max - px_y_min) as u32;
    if width == 0 || height == 0 || width > 4096 || height > 4096 { return None; }
    let mut edges: Vec<Edge> = Vec::new();
    let mut contour_start: usize = 0;
    for &end_idx in &outline.contour_ends {
        let end = end_idx as usize;
        if end >= outline.points.len() || contour_start > end { contour_start = end + 1; continue; }
        let contour = &outline.points[contour_start..=end];
        if contour.len() >= 2 { flatten_contour(contour, &mut edges, &map_x, &map_y); }
        contour_start = end + 1;
    }
    if edges.is_empty() { return None; }
    let y_flip = px_y_max << FP_SHIFT;
    for edge in &mut edges {
        edge.y0 = y_flip - edge.y0;
        edge.y1 = y_flip - edge.y1;
        if edge.y0 > edge.y1 {
            core::mem::swap(&mut edge.y0, &mut edge.y1);
            core::mem::swap(&mut edge.x0, &mut edge.x1);
            edge.winding = -edge.winding;
        }
    }
    let offset_x = px_x_min;
    let coverage = rasterize_edges(&edges, width, height, offset_x);
    Some(GlyphBitmap { width, height, x_offset: px_x_min, y_offset: px_y_max, coverage })
}

fn flatten_contour(points: &[GlyphPoint], edges: &mut Vec<Edge>, map_x: &dyn Fn(i16) -> i32, map_y: &dyn Fn(i16) -> i32) {
    let n = points.len();
    if n < 2 { return; }
    let mut scaled: Vec<(i32, i32, bool)> = Vec::with_capacity(n);
    for p in points {
        scaled.push((map_x(p.x), map_y(p.y), p.on_curve));
    }
    let mut expanded: Vec<(i32, i32, bool)> = Vec::with_capacity(scaled.len() * 2);
    for i in 0..scaled.len() {
        let cur = scaled[i];
        expanded.push(cur);
        let next = scaled[(i + 1) % scaled.len()];
        if !cur.2 && !next.2 {
            expanded.push(((cur.0 + next.0) / 2, (cur.1 + next.1) / 2, true));
        }
    }
    let m = expanded.len();
    if m < 2 { return; }
    // TrueType allows the first point to be a quadratic control point.
    // Start at an explicit or implied on-curve point so the closing curve
    // is emitted exactly once, with no dangling control-to-endpoint edge.
    let Some(first) = expanded.iter().position(|p| p.2) else { return; };
    expanded.rotate_left(first);
    let mut i = 0;
    while i < m {
        let (x0, y0, _) = expanded[i];
        let (x1, y1, on1) = expanded[(i + 1) % m];
        if on1 {
            add_edge(edges, x0, y0, x1, y1);
            i += 1;
        } else {
            let (x2, y2, _) = expanded[(i + 2) % m];
            subdivide_bezier(x0, y0, x1, y1, x2, y2, edges, 0);
            i += 2;
        }
    }
}
fn add_edge(edges: &mut Vec<Edge>, x0: i32, y0: i32, x1: i32, y1: i32) {
    if y0 == y1 { return; }
    let (ex0, ey0, ex1, ey1, w) = if y0 < y1 {
        (x0, y0, x1, y1, 1i32)
    } else {
        (x1, y1, x0, y0, -1i32)
    };
    edges.push(Edge { x0: ex0, y0: ey0, x1: ex1, y1: ey1, winding: w });
}
fn subdivide_bezier(
    p0x: i32, p0y: i32, p1x: i32, p1y: i32, p2x: i32, p2y: i32,
    edges: &mut Vec<Edge>, depth: u32,
) {
    let mx = (p0x + p2x) / 2;
    let my = (p0y + p2y) / 2;
    let dx = p1x - mx;
    let dy = p1y - my;
    let dist_sq = dx as i64 * dx as i64 + dy as i64 * dy as i64;
    // A quadratic departs from its chord by half the control point's
    // midpoint deviation. Limit that error to 1/32 pixel on cache fill.
    let deviation = (FP_ONE / 16) as i64;
    let threshold = deviation * deviation;
    if dist_sq <= threshold || depth >= 8 {
        add_edge(edges, p0x, p0y, p2x, p2y);
        return;
    }
    let q0x = (p0x + p1x) / 2;
    let q0y = (p0y + p1y) / 2;
    let q1x = (p1x + p2x) / 2;
    let q1y = (p1y + p2y) / 2;
    let rx = (q0x + q1x) / 2;
    let ry = (q0y + q1y) / 2;
    subdivide_bezier(p0x, p0y, q0x, q0y, rx, ry, edges, depth + 1);
    subdivide_bezier(rx, ry, q1x, q1y, p2x, p2y, edges, depth + 1);
}
fn rasterize_edges(edges: &[Edge], width: u32, height: u32, offset_x: i32) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let mut accum: Vec<i32> = vec![0i32; w * h];
    for edge in edges {
        let ey0 = edge.y0;
        let ey1 = edge.y1;
        if ey0 >= ey1 { continue; }
        let row_start = fp_floor(ey0).max(0) as usize;
        let row_end = fp_ceil(ey1).clamp(0, height as i32) as usize;
        if row_start >= row_end { continue; }
        let dy = ey1 - ey0;
        let dx_total = (edge.x1 - edge.x0) as i64;
        for row in row_start..row_end {
            let y_top = (row as i32 * FP_ONE).max(ey0);
            let y_bot = ((row as i32 + 1) * FP_ONE).min(ey1);
            if y_top >= y_bot { continue; }
            let row_coverage = y_bot - y_top;
            let x_at_top = edge.x0 as i64 + dx_total * (y_top - ey0) as i64 / dy as i64;
            let x_at_bot = edge.x0 as i64 + dx_total * (y_bot - ey0) as i64 / dy as i64;
            let left = x_at_top.min(x_at_bot) as i32 - (offset_x << FP_SHIFT);
            let right = x_at_top.max(x_at_bot) as i32 - (offset_x << FP_SHIFT);
            accumulate(&mut accum[row * w..][..w], left, right, row_coverage, edge.winding);
        }
    }
    let mut coverage: Vec<u8> = vec![0u8; w * h];
    for row in 0..h {
        let base = row * w;
        let mut sum: i32 = 0;
        for col in 0..w {
            sum += accum[base + col];
            let v = if sum < 0 { -sum } else { sum };
            coverage[base + col] = v.min(255) as u8;
        }
    }
    coverage
}


/// Add the change in signed area at each column. The scanline prefix
/// sum turns these changes into the area to the right of each edge.
fn accumulate(row: &mut [i32], left: i32, right: i32, height: i32, winding: i32) {
    let first = fp_floor(left);
    let last = fp_floor(right);
    if first >= row.len() as i32 { return; }
    if last < 0 {
        row[0] += height * winding;
        return;
    }
    if first == last {
        // A trapezoid confined to one column needs just its mean width.
        let i = first as usize;
        let frac2 = left + right - 2 * first * FP_ONE;
        let tail = (height * frac2 + FP_ONE) >> (FP_SHIFT + 1);
        row[i] += (height - tail) * winding;
        if i + 1 < row.len() { row[i + 1] += tail * winding; }
        return;
    }

    // A shallow edge can cross several columns in a single scanline.
    // Integrate clamp(t, 0, FP_ONE) over its horizontal span. The
    // primitive is doubled to retain fractional triangle areas.
    let integral = |x: i32| -> i64 {
        let t = x.max(0) as i64;
        let unit = FP_ONE as i64;
        if t < unit { t * t } else { unit * (2 * t - unit) }
    };
    let denom = 2 * FP_ONE as i64 * (right - left) as i64;
    let mut prev = 0;
    let end = (last + 1).min(row.len() as i32);
    for col in first.max(0)..end {
        let x = (col + 1) * FP_ONE;
        let area = integral(x - left) - integral(x - right);
        let covered = ((area * height as i64 + denom / 2) / denom) as i32;
        row[col as usize] += (covered - prev) * winding;
        prev = covered;
    }
    if (end as usize) < row.len() {
        row[end as usize] += (height - prev) * winding;
    }
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;

    #[test]
    fn small_curved_stroke_preserves_analytic_ink_area() {
        // A 12px quadratic arch with a 6px control point encloses
        // integral 12 * 12 * t * (1 - t) dt = 24 square pixels.
        let arch = GlyphOutline {
            num_contours: 1, x_min: 0, y_min: 0, x_max: 12, y_max: 6,
            contour_ends: vec![2],
            points: [(0, 0, true), (6, 6, false), (12, 0, true)]
                .map(|(x, y, on_curve)| GlyphPoint { x, y, on_curve }).to_vec(),
        };
        for scale in [1, 3] {
            let bitmap = rasterize_impl(&arch, 12 * 64, 12, scale, Placement::default()).unwrap();
            let ink = bitmap.coverage.iter().map(|&v| v as u32).sum::<u32>();
            assert!(ink.abs_diff(24 * 255 * scale) < 48 * scale, "ink {ink} scale {scale}");
        }
    }

    #[test]
    fn shallow_edge_integrates_all_columns_with_mirrored_winding() {
        let mut row = [0; 6];
        accumulate(&mut row, 0, 4 * FP_ONE, FP_ONE, 1);
        let mut sum = 0;
        assert_eq!(row.map(|d| { sum += d; sum }), [32, 96, 160, 224, 256, 256]);
        accumulate(&mut row, 0, 4 * FP_ONE, FP_ONE, -1);
        assert_eq!(row, [0; 6]);
        // Part of the edge lies to the left of the clipped glyph.
        accumulate(&mut row, -2 * FP_ONE, 2 * FP_ONE, FP_ONE, 1);
        assert_eq!(row, [160, 64, 32, 0, 0, 0]);
    }

    #[test]
    fn starting_at_a_quadratic_control_point_keeps_the_same_curve() {
        let mut outline = GlyphOutline {
            num_contours: 1, x_min: -9, y_min: 0, x_max: 42, y_max: 56,
            contour_ends: vec![3],
            points: [(-9, 0, true), (15, 56, false), (42, 0, true), (17, 7, false)]
                .map(|(x, y, on_curve)| GlyphPoint { x, y, on_curve }).to_vec(),
        };
        let expected = rasterize(&outline, 17 * 64, 64, Placement::default()).unwrap().coverage;
        for _ in 0..4 {
            outline.points.rotate_left(1);
            assert_eq!(rasterize(&outline, 17 * 64, 64, Placement::default()).unwrap().coverage, expected);
        }
        let lcd = rasterize_subpixel(&outline, 17 * 64, 64, Placement::default()).unwrap();
        assert_eq!(lcd.x_offset % 3, 0);
        assert_eq!(lcd.width % 3, 0);
        assert!(lcd.x_offset < 0);
    }
}
