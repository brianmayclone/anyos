// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Gradient colour computation.
//!
//! A gradient is defined in its own coordinate system. `Shade` keeps the way
//! back from a pixel to that system, so that scaled, turned and slanted
//! gradients all come out right. Colours are ARGB8888.

use crate::types::{
    Def, GradientUnits, Spread, GradientStop, Transform,
    libm_sqrt, libm_floor, clamp01,
};

/// Bounds of a shape in its own coordinate system.
#[derive(Clone, Copy)]
pub struct Bounds {
    pub x: f32, pub y: f32,
    pub w: f32, pub h: f32,
}

/// A paint that is ready to give the colour of every pixel.
pub enum Shade<'a> {
    Solid(u32),
    Gradient { stops: &'a [GradientStop], spread: Spread, to_gradient: Transform, line: Line },
}

/// How a place in the gradient's coordinate system becomes an offset.
pub enum Line {
    /// Start, and the direction divided by its squared length.
    Straight { x: f32, y: f32, dx: f32, dy: f32 },
    /// Focal point, the way from there to the centre, and the radius.
    Round { fx: f32, fy: f32, ex: f32, ey: f32, r: f32 },
}

impl<'a> Shade<'a> {
    /// `to_pixels` leads from the shape's coordinate system to the picture.
    pub fn new(def: &'a Def, to_pixels: &Transform, shape: Bounds) -> Shade<'a> {
        let (units, xform, spread, stops) = match def {
            Def::LinearGradient(g) => (g.units, &g.xform, g.spread, &g.stops),
            Def::RadialGradient(g) => (g.units, &g.xform, g.spread, &g.stops),
        };
        let last = match stops.as_slice() {
            // Without stops nothing is painted.
            [] => return Shade::Solid(0),
            [only] => return Shade::Solid(only.1),
            [.., last] => last.1,
        };
        let line = match def {
            Def::LinearGradient(g) => {
                let (dx, dy) = (g.x2 - g.x1, g.y2 - g.y1);
                let len2 = dx * dx + dy * dy;
                if !(len2 > 0.0) { return Shade::Solid(last); }
                Line::Straight { x: g.x1, y: g.y1, dx: dx / len2, dy: dy / len2 }
            }
            Def::RadialGradient(g) => {
                if !(g.r > 0.0) { return Shade::Solid(last); }
                let (mut ex, mut ey) = (g.cx - g.fx, g.cy - g.fy);
                // A focal point outside the circle moves to its edge.
                let away = libm_sqrt(ex * ex + ey * ey);
                if away > g.r * 0.999 {
                    let shorter = g.r * 0.999 / away;
                    ex *= shorter;
                    ey *= shorter;
                }
                Line::Round { fx: g.cx - ex, fy: g.cy - ey, ex, ey, r: g.r }
            }
        };
        let placed = if units == GradientUnits::ObjectBoundingBox {
            to_pixels.concat(&Transform([shape.w, 0.0, 0.0, shape.h, shape.x, shape.y])).concat(xform)
        } else {
            to_pixels.concat(xform)
        };
        match placed.inverse() {
            Some(to_gradient) => Shade::Gradient { stops, spread, to_gradient, line },
            None => Shade::Solid(0),
        }
    }

    /// The colour in the middle of a pixel.
    pub fn color(&self, px: f32, py: f32) -> u32 {
        let (stops, spread, to_gradient, line) = match self {
            Shade::Solid(color) => return *color,
            Shade::Gradient { stops, spread, to_gradient, line } => (stops, spread, to_gradient, line),
        };
        let (x, y) = to_gradient.apply(px, py);
        let t = match *line {
            Line::Straight { x: x1, y: y1, dx, dy } => (x - x1) * dx + (y - y1) * dy,
            Line::Round { fx, fy, ex, ey, r } => {
                // The circle through this place: |d - t e| = t r.
                let (dx, dy) = (x - fx, y - fy);
                let along = dx * ex + dy * ey;
                let a = r * r - ex * ex - ey * ey;
                (libm_sqrt(along * along + a * (dx * dx + dy * dy)) - along) / a
            }
        };
        interpolate_stops(stops, apply_spread(t, *spread))
    }
}

// ── Stop interpolation ───────────────────────────────────────────────

/// Interpolate between gradient stops at parameter `t` ∈ [0, 1].
pub fn interpolate_stops(stops: &[GradientStop], t: f32) -> u32 {
    if stops.is_empty() { return 0; }
    if stops.len() == 1 { return stops[0].1; }

    // Clamp to first/last stop
    if t <= stops[0].0 { return stops[0].1; }
    let last = stops[stops.len() - 1];
    if t >= last.0 { return last.1; }

    // Find surrounding stops
    let mut lo = 0;
    for i in 1..stops.len() {
        if stops[i].0 >= t {
            let hi = i;
            lo = hi - 1;
            let t0 = stops[lo].0;
            let t1 = stops[hi].0;
            let dt = t1 - t0;
            let f = if dt < 1e-10 { 0.0 } else { (t - t0) / dt };
            return lerp_argb(stops[lo].1, stops[hi].1, f);
        }
    }
    last.1
}

fn apply_spread(mut t: f32, spread: Spread) -> f32 {
    match spread {
        Spread::Pad => clamp01(t),
        Spread::Repeat => {
            t = t - libm_floor(t);
            if t < 0.0 { t += 1.0; }
            t
        }
        Spread::Reflect => {
            t = t.abs();
            let it = t as u32;
            let frac = t - it as f32;
            if it % 2 == 0 { frac } else { 1.0 - frac }
        }
    }
}

/// Linear interpolation between two ARGB8888 colours.
#[inline]
pub fn lerp_argb(a: u32, b: u32, t: f32) -> u32 {
    let t256 = (t * 256.0) as u32;
    let inv = 256 - t256;
    let blend_ch = |shift: u32| -> u32 {
        let ca = (a >> shift) & 0xFF;
        let cb = (b >> shift) & 0xFF;
        ((ca * inv + cb * t256) >> 8) & 0xFF
    };
    (blend_ch(24) << 24) | (blend_ch(16) << 16) | (blend_ch(8) << 8) | blend_ch(0)
}
