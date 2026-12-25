// SPDX-License-Identifier: MIT
//! Vertical grid fitting for small text.
//!
//! Baseline, x-height and cap height rarely fall on pixel rows, which blurs
//! every horizontal stroke. A monotone, piecewise linear map moves these
//! lines and the strokes between them onto the pixel grid. Horizontal
//! positions stay untouched, so letter shapes and spacing do not change.

use alloc::vec::Vec;
use crate::ttf::{GlyphOutline, TtfFont};

/// Above this size strokes span enough rows to look sharp by themselves.
const MAX_SIZE: u32 = 48;
/// Sizes are given in fractions of a pixel.
const PARTS: u32 = 64;
const ONE: i32 = 256;

/// Heights of the Latin letters of a face in font units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceHeights {
    x: i32,
    cap: i32,
    /// Extent of round letters beyond the flat ones.
    overshoot: i32,
    /// Thickness of a horizontal stroke.
    stroke: i32,
    /// Top of the line box.
    ascent: i32,
}

impl FaceHeights {
    /// None for icon fonts and faces without usable Latin letters.
    pub fn measure(font: &TtfFont) -> Option<Self> {
        if !font.has_glyf_outlines { return None; }
        let outline = |ch: char| match font.char_to_glyph(ch as u32) {
            0 => None,
            gid => font.glyph_outline(gid),
        };
        let bar = outline('T')?;
        let cap = bar.y_max as i32;
        let x = outline('x')?.y_max as i32;
        let round = outline('o')?;
        let under = bar.points.iter().map(|p| p.y as i32).filter(|&y| y < cap).max()?;
        let em = font.units_per_em as i32;
        let heights = FaceHeights {
            x, cap,
            overshoot: (round.y_max as i32 - x).max(-(round.y_min as i32)).max(0),
            stroke: cap - under,
            ascent: font.ascent as i32,
        };
        let plausible = bar.y_min == 0 && x > em / 4 && cap > x && cap < em
            && heights.overshoot < em / 24
            && heights.stroke > em / 64 && heights.stroke * 3 < x;
        plausible.then_some(heights)
    }
}

/// Maps font units to 1/256 pixel for one glyph at one size.
pub struct VerticalFit {
    /// Font unit and target, both increasing.
    knots: Vec<(i32, i32)>,
    size: i32,
    em: i32,
}

fn round_px(v: i32) -> i32 { (v + ONE / 2).div_euclid(ONE) * ONE }

impl VerticalFit {
    pub fn new(face: &FaceHeights, outline: &GlyphOutline, size: u32, em: u16) -> Option<Self> {
        if size > MAX_SIZE * PARTS || size < 6 * PARTS { return None; }
        let mut fit = VerticalFit { knots: Vec::new(), size: size as i32, em: em as i32 };
        // A larger x-height helps small text, so round up a little early.
        let x = round_px(fit.scale(face.x) + ONE / 10);
        let cap = round_px(fit.scale(face.cap)).max(x + ONE);
        let natural = fit.scale(face.stroke);
        let whole = round_px(natural).max(ONE);
        // Keep the weight of the design when a whole pixel is too far off.
        let stroke = if (whole - natural).abs() <= ONE * 3 / 10 { whole } else { natural };
        if x < stroke * 2 { return None; }

        // Round letters may only exceed the lines once that is a visible amount.
        let over = fit.scale(face.overshoot);
        let over = if over < ONE / 2 { 0 } else { over };
        fit.add(-face.overshoot, -over);
        fit.add(0, 0);
        fit.add(face.x, x);
        fit.add(face.x + face.overshoot, x + over);
        fit.add(face.cap, cap);
        fit.add(face.cap + face.overshoot, cap + over);
        // Accents of capitals end at the top of the line. The ring of a
        // capital A slightly exceeds it, so press that into the line too.
        let top = outline.y_max as i32;
        let top = if top <= face.ascent + fit.em / 12 { top.max(face.ascent) } else { face.ascent };
        if top > face.cap + face.overshoot {
            fit.add(top, round_px(fit.scale(face.ascent)).max(cap + over));
        }
        fit.add_strokes(face, outline, stroke);
        Some(fit)
    }

    fn scale(&self, y: i32) -> i32 { (y as i64 * self.size as i64 * ONE as i64 / (self.em as i64 * PARTS as i64)) as i32 }

    /// Insert a point unless it would fold the outline over.
    fn add(&mut self, from: i32, to: i32) -> bool {
        let i = self.knots.partition_point(|k| k.0 < from);
        if self.knots.get(i).is_some_and(|k| k.0 == from || k.1 < to)
            || i > 0 && self.knots[i - 1].1 > to { return false; }
        self.knots.insert(i, (from, to));
        true
    }

    /// Give horizontal strokes one thickness and a sharp edge.
    fn add_strokes(&mut self, face: &FaceHeights, outline: &GlyphOutline, stroke: i32) {
        let mut edges = Vec::new();
        let mut start = 0;
        for &end in &outline.contour_ends {
            let end = end as usize;
            if end >= outline.points.len() || start > end { return; }
            let contour = &outline.points[start..=end];
            for (i, p) in contour.iter().enumerate() {
                let next = &contour[(i + 1) % contour.len()];
                // Flat runs include the extremes of curves, where the
                // neighbouring control point lies at the same height.
                if p.y == next.y && (p.x as i32 - next.x as i32).abs() > self.em / 24 {
                    edges.push(p.y as i32);
                }
            }
            start = end + 1;
        }
        edges.sort_unstable();
        edges.dedup();
        let mut i = 0;
        while i + 1 < edges.len() {
            let low = edges[i];
            let Some(high) = edges[i + 1..].iter().copied().find(|h| {
                let t = h - low;
                t * 10 >= face.stroke * 6 && t * 10 <= face.stroke * 14
            }) else { i += 1; continue };
            let (a, b) = (self.map(low), self.map(high));
            let line = |y: i32| self.knots.iter().any(|k| k.0 == y);
            if line(low) {
                self.add(high, a + stroke);
            } else if line(high) {
                self.add(low, b - stroke);
            } else {
                // Free strokes such as the bar of e and H.
                let target = round_px((a + b - stroke) / 2);
                if self.add(low, target) && !self.add(high, target + stroke) {
                    self.knots.retain(|k| k.0 != low);
                }
            }
            while i < edges.len() && edges[i] <= high { i += 1; }
        }
    }

    pub fn map(&self, y: i32) -> i32 {
        let i = self.knots.partition_point(|k| k.0 <= y);
        if i == 0 {
            let k = self.knots[0];
            return k.1 + self.scale(y - k.0);
        }
        let a = self.knots[i - 1];
        match self.knots.get(i) {
            Some(b) => a.1 + ((y - a.0) as i64 * (b.1 - a.1) as i64 / (b.0 - a.0) as i64) as i32,
            None => a.1 + self.scale(y - a.0),
        }
    }
}
