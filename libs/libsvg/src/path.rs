// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! SVG path data parser and flattener.
//!
//! Parses `d="..."` attribute strings into [`PathCmd`] lists, then flattens
//! bezier curves and arcs into line-segment polylines for rasterization.

use alloc::vec::Vec;
use alloc::vec;
use crate::types::{PathCmd, Transform, libm_sqrt, libm_sin, libm_cos, libm_ceil, libm_acos};

// ── Path-D parser ────────────────────────────────────────────────────

/// Parse an SVG `d` attribute string into path commands.
///
/// Handles all standard SVG path commands: M, m, L, l, H, h, V, v,
/// C, c, S, s, Q, q, T, t, A, a, Z, z.
pub fn parse_path_d(d: &str) -> Vec<PathCmd> {
    let mut cmds = Vec::new();
    let mut iter = PathTokens::new(d);

    let mut cx = 0.0_f32;  // current point
    let mut cy = 0.0_f32;
    let mut sx = 0.0_f32;  // subpath start (for closepath)
    let mut sy = 0.0_f32;
    let mut last_ctrl_x = 0.0_f32; // last bezier control point (for smooth curves)
    let mut last_ctrl_y = 0.0_f32;
    while let Some(cmd) = iter.next_cmd() {
        match cmd {
            b'M' | b'm' => {
                let rel = cmd == b'm';
                let mut first = true;
                while let Some((ax, ay)) = iter.next_pair() {
                    let (nx, ny) = if rel { (cx + ax, cy + ay) } else { (ax, ay) };
                    if first {
                        cmds.push(PathCmd::MoveTo(nx, ny));
                        sx = nx; sy = ny;
                        first = false;
                    } else {
                        // Subsequent coords after M are implicit LineTo
                        cmds.push(PathCmd::LineTo(nx, ny));
                    }
                    cx = nx; cy = ny;
                    last_ctrl_x = cx; last_ctrl_y = cy;
                }
            }

            b'Z' | b'z' => {
                cmds.push(PathCmd::ClosePath);
                cx = sx; cy = sy;
                last_ctrl_x = cx; last_ctrl_y = cy;
            }

            b'L' | b'l' => {
                let rel = cmd == b'l';
                while let Some((ax, ay)) = iter.next_pair() {
                    let (nx, ny) = if rel { (cx + ax, cy + ay) } else { (ax, ay) };
                    cmds.push(PathCmd::LineTo(nx, ny));
                    cx = nx; cy = ny;
                    last_ctrl_x = cx; last_ctrl_y = cy;
                }
            }

            b'H' | b'h' => {
                let rel = cmd == b'h';
                while let Some(ax) = iter.next_f32() {
                    let nx = if rel { cx + ax } else { ax };
                    cmds.push(PathCmd::LineTo(nx, cy));
                    cx = nx;
                    last_ctrl_x = cx; last_ctrl_y = cy;
                }
            }

            b'V' | b'v' => {
                let rel = cmd == b'v';
                while let Some(ay) = iter.next_f32() {
                    let ny = if rel { cy + ay } else { ay };
                    cmds.push(PathCmd::LineTo(cx, ny));
                    cy = ny;
                    last_ctrl_x = cx; last_ctrl_y = cy;
                }
            }

            b'C' | b'c' => {
                let rel = cmd == b'c';
                while let Some(vals) = iter.next_n(6) {
                    let (c1x, c1y, c2x, c2y, ex, ey) = if rel {
                        (cx+vals[0], cy+vals[1], cx+vals[2], cy+vals[3], cx+vals[4], cy+vals[5])
                    } else {
                        (vals[0], vals[1], vals[2], vals[3], vals[4], vals[5])
                    };
                    cmds.push(PathCmd::CubicTo(c1x, c1y, c2x, c2y, ex, ey));
                    last_ctrl_x = c2x; last_ctrl_y = c2y;
                    cx = ex; cy = ey;
                }
            }

            b'S' | b's' => {
                // Smooth cubic: reflect previous control point
                let rel = cmd == b's';
                while let Some(vals) = iter.next_n(4) {
                    let c1x = 2.0 * cx - last_ctrl_x;
                    let c1y = 2.0 * cy - last_ctrl_y;
                    let (c2x, c2y, ex, ey) = if rel {
                        (cx+vals[0], cy+vals[1], cx+vals[2], cy+vals[3])
                    } else {
                        (vals[0], vals[1], vals[2], vals[3])
                    };
                    cmds.push(PathCmd::CubicTo(c1x, c1y, c2x, c2y, ex, ey));
                    last_ctrl_x = c2x; last_ctrl_y = c2y;
                    cx = ex; cy = ey;
                }
            }

            b'Q' | b'q' => {
                let rel = cmd == b'q';
                while let Some(vals) = iter.next_n(4) {
                    let (qx, qy, ex, ey) = if rel {
                        (cx+vals[0], cy+vals[1], cx+vals[2], cy+vals[3])
                    } else {
                        (vals[0], vals[1], vals[2], vals[3])
                    };
                    cmds.push(PathCmd::QuadTo(qx, qy, ex, ey));
                    last_ctrl_x = qx; last_ctrl_y = qy;
                    cx = ex; cy = ey;
                }
            }

            b'T' | b't' => {
                // Smooth quadratic
                let rel = cmd == b't';
                while let Some((ax, ay)) = iter.next_pair() {
                    let qx = 2.0 * cx - last_ctrl_x;
                    let qy = 2.0 * cy - last_ctrl_y;
                    let (ex, ey) = if rel { (cx + ax, cy + ay) } else { (ax, ay) };
                    cmds.push(PathCmd::QuadTo(qx, qy, ex, ey));
                    last_ctrl_x = qx; last_ctrl_y = qy;
                    cx = ex; cy = ey;
                }
            }

            b'A' | b'a' => {
                let rel = cmd == b'a';
                while let Some((rx, ry)) = iter.next_pair() {
                    let Some(x_rot) = iter.next_f32() else { break };
                    let Some(large) = iter.next_flag() else { break };
                    let Some(sweep) = iter.next_flag() else { break };
                    let Some((x, y)) = iter.next_pair() else { break };
                    let (ex, ey) = if rel { (cx + x, cy + y) } else { (x, y) };
                    cmds.push(PathCmd::ArcTo {
                        rx, ry, x_rot, large, sweep, x: ex, y: ey,
                    });
                    last_ctrl_x = ex; last_ctrl_y = ey;
                    cx = ex; cy = ey;
                }
            }

            _ => {
                // Unknown command — skip
            }
        }
    }
    cmds
}

// ── Path tokenizer ───────────────────────────────────────────────────

struct PathTokens<'a> {
    data: &'a [u8],
    pos: usize,
    pending_cmd: Option<u8>,
}

impl<'a> PathTokens<'a> {
    fn new(d: &'a str) -> Self {
        PathTokens { data: d.as_bytes(), pos: 0, pending_cmd: None }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.data.len()
            && matches!(self.data[self.pos], b' '|b'\t'|b'\n'|b'\r'|b',')
        {
            self.pos += 1;
        }
    }

    fn next_cmd(&mut self) -> Option<u8> {
        self.skip_ws();
        if let Some(c) = self.pending_cmd.take() {
            return Some(c);
        }
        if self.pos >= self.data.len() { return None; }
        let b = self.data[self.pos];
        if b.is_ascii_alphabetic() {
            self.pos += 1;
            Some(b)
        } else {
            None
        }
    }

    fn peek_f32(&self) -> bool {
        let mut p = self.pos;
        while p < self.data.len() && matches!(self.data[p], b' '|b'\t'|b'\n'|b'\r'|b',') {
            p += 1;
        }
        if p >= self.data.len() { return false; }
        let b = self.data[p];
        b.is_ascii_digit() || b == b'-' || b == b'+' || b == b'.'
    }

    fn next_f32(&mut self) -> Option<f32> {
        self.skip_ws();
        if self.pos >= self.data.len() { return None; }
        let b = self.data[self.pos];
        // If we hit an alphabetic, it's a new command
        if b.is_ascii_alphabetic() {
            self.pending_cmd = Some(b);
            self.pos += 1;
            return None;
        }
        // Parse number
        let start = self.pos;
        if matches!(b, b'-' | b'+') { self.pos += 1; }
        let mut seen_dot = false;
        while self.pos < self.data.len() {
            let b = self.data[self.pos];
            if b.is_ascii_digit() {
                self.pos += 1;
            } else if b == b'.' && !seen_dot {
                seen_dot = true;
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos < self.data.len() && matches!(self.data[self.pos], b'e'|b'E') {
            self.pos += 1;
            if self.pos < self.data.len() && matches!(self.data[self.pos], b'+'|b'-') {
                self.pos += 1;
            }
            while self.pos < self.data.len() && self.data[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        if self.pos == start { return None; }
        core::str::from_utf8(&self.data[start..self.pos])
            .ok()
            .and_then(|s| s.parse().ok())
    }

    // Arc flags are individual terminals. Neither a separator between the
    // flags nor one before the x coordinate is required by SVG path syntax.
    fn next_flag(&mut self) -> Option<bool> {
        self.skip_ws();
        let flag = match self.data.get(self.pos)? {
            b'0' => false,
            b'1' => true,
            _ => return None,
        };
        self.pos += 1;
        Some(flag)
    }

    fn next_pair(&mut self) -> Option<(f32, f32)> {
        if !self.peek_f32() { return None; }
        let x = self.next_f32()?;
        let y = self.next_f32()?;
        Some((x, y))
    }

    fn next_n(&mut self, n: usize) -> Option<Vec<f32>> {
        if !self.peek_f32() { return None; }
        let mut vals = Vec::with_capacity(n);
        for _ in 0..n {
            vals.push(self.next_f32()?);
        }
        Some(vals)
    }
}

// ── Path flattening ──────────────────────────────────────────────────

/// Flatten a list of [`PathCmd`]s into connected polylines.
///
/// Each polyline is a `Vec<(f32, f32)>` in pixel space.  The transform
/// `xform` is applied to every point.  Arc and bezier commands are
/// recursively subdivided until flat enough (tolerance in pixels).
pub fn flatten(cmds: &[PathCmd], xform: &Transform, scale: f32) -> Vec<Vec<(f32, f32)>> {
    let tolerance = 0.25 / scale; // half-pixel tolerance before scaling
    let mut polys: Vec<Vec<(f32, f32)>> = Vec::new();
    let mut current: Vec<(f32, f32)> = Vec::new();
    let mut cx = 0.0_f32;
    let mut cy = 0.0_f32;
    let mut start_x = 0.0_f32;
    let mut start_y = 0.0_f32;

    for cmd in cmds {
        match *cmd {
            PathCmd::MoveTo(x, y) => {
                if current.len() > 1 {
                    polys.push(core::mem::take(&mut current));
                } else {
                    current.clear();
                }
                cx = x; cy = y;
                start_x = x; start_y = y;
                let p = apply_and_scale(xform, x, y, scale);
                current.push(p);
            }

            PathCmd::LineTo(x, y) => {
                cx = x; cy = y;
                let p = apply_and_scale(xform, x, y, scale);
                current.push(p);
            }

            PathCmd::CubicTo(c1x, c1y, c2x, c2y, ex, ey) => {
                let p0 = (cx, cy);
                let p1 = (c1x, c1y);
                let p2 = (c2x, c2y);
                let p3 = (ex, ey);
                flatten_cubic(p0, p1, p2, p3, &mut current, xform, scale, tolerance, 0);
                cx = ex; cy = ey;
            }

            PathCmd::QuadTo(qx, qy, ex, ey) => {
                // Elevate quadratic to cubic
                let c1x = cx + (qx - cx) * (2.0 / 3.0);
                let c1y = cy + (qy - cy) * (2.0 / 3.0);
                let c2x = ex + (qx - ex) * (2.0 / 3.0);
                let c2y = ey + (qy - ey) * (2.0 / 3.0);
                let p0 = (cx, cy);
                let p3 = (ex, ey);
                flatten_cubic(p0, (c1x,c1y), (c2x,c2y), p3, &mut current, xform, scale, tolerance, 0);
                cx = ex; cy = ey;
            }

            PathCmd::ArcTo { rx, ry, x_rot, large, sweep, x, y } => {
                flatten_arc(cx, cy, rx, ry, x_rot, large, sweep, x, y,
                            &mut current, xform, scale);
                cx = x; cy = y;
            }

            PathCmd::ClosePath => {
                if (cx - start_x).abs() > 0.01 || (cy - start_y).abs() > 0.01 {
                    let p = apply_and_scale(xform, start_x, start_y, scale);
                    current.push(p);
                }
                if current.len() > 1 {
                    let closed = current.clone();
                    polys.push(closed);
                }
                current.clear();
                cx = start_x; cy = start_y;
                let p = apply_and_scale(xform, cx, cy, scale);
                current.push(p);
            }
        }
    }

    if current.len() > 1 {
        polys.push(current);
    }

    polys
}

#[inline]
fn apply_and_scale(xform: &Transform, x: f32, y: f32, _scale: f32) -> (f32, f32) {
    xform.apply(x, y)
}

// ── Cubic bezier flattening ──────────────────────────────────────────

const MAX_BEZIER_DEPTH: u32 = 10;

fn flatten_cubic(
    p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), p3: (f32, f32),
    out: &mut Vec<(f32, f32)>,
    xform: &Transform, scale: f32, tolerance: f32, depth: u32,
) {
    if depth >= MAX_BEZIER_DEPTH || is_flat_cubic(p0, p1, p2, p3, tolerance) {
        out.push(apply_and_scale(xform, p3.0, p3.1, scale));
        return;
    }
    // de Casteljau subdivision at t=0.5
    let m01 = mid(p0, p1);
    let m12 = mid(p1, p2);
    let m23 = mid(p2, p3);
    let m012 = mid(m01, m12);
    let m123 = mid(m12, m23);
    let m0123 = mid(m012, m123);
    flatten_cubic(p0, m01, m012, m0123, out, xform, scale, tolerance, depth + 1);
    flatten_cubic(m0123, m123, m23, p3, out, xform, scale, tolerance, depth + 1);
}

fn is_flat_cubic(p0: (f32,f32), p1: (f32,f32), p2: (f32,f32), p3: (f32,f32), tol: f32) -> bool {
    // Test if control points are within `tol` of the chord
    let dx = p3.0 - p0.0;
    let dy = p3.1 - p0.1;
    let d_sq = dx*dx + dy*dy;
    if d_sq < 1e-6 {
        let d1 = (p1.0-p0.0).abs().max((p1.1-p0.1).abs());
        let d2 = (p2.0-p0.0).abs().max((p2.1-p0.1).abs());
        return d1 < tol && d2 < tol;
    }
    let inv_d = 1.0 / d_sq.max(1e-10);
    let cross1 = ((p1.0-p0.0)*dy - (p1.1-p0.1)*dx) * inv_d;
    let cross2 = ((p2.0-p0.0)*dy - (p2.1-p0.1)*dx) * inv_d;
    (cross1*cross1 + cross2*cross2) < tol * tol * inv_d
}

#[inline] fn mid(a: (f32,f32), b: (f32,f32)) -> (f32,f32) {
    ((a.0+b.0)*0.5, (a.1+b.1)*0.5)
}

// ── Elliptical arc flattening ─────────────────────────────────────────

fn flatten_arc(
    x1: f32, y1: f32, rx: f32, ry: f32, x_rot_deg: f32,
    large_arc: bool, sweep: bool,
    x2: f32, y2: f32,
    out: &mut Vec<(f32, f32)>,
    xform: &Transform, scale: f32,
) {
    if x1 == x2 && y1 == y2 { return; }
    if rx == 0.0 || ry == 0.0 {
        out.push(apply_and_scale(xform, x2, y2, scale));
        return;
    }

    let phi = x_rot_deg.to_radians();
    let (sin_phi, cos_phi) = (libm_sin(phi), libm_cos(phi));

    // Midpoint method (SVG spec section F.6.5)
    let dx2 = (x1 - x2) * 0.5;
    let dy2 = (y1 - y2) * 0.5;
    let x1p =  cos_phi * dx2 + sin_phi * dy2;
    let y1p = -sin_phi * dx2 + cos_phi * dy2;

    let mut rx = rx.abs();
    let mut ry = ry.abs();
    // Work in unit-circle coordinates. An absolute cutoff on the
    // fourth-power denominator changes the arc when a group is scaled.
    let nx = x1p / rx;
    let ny = y1p / ry;
    let lambda = nx * nx + ny * ny;
    if lambda == 0.0 || !lambda.is_finite() {
        out.push(apply_and_scale(xform, x2, y2, scale));
        return;
    }
    let factor = if lambda > 1.0 {
        // The corrected radii put both endpoints on a diameter.
        let s = libm_sqrt(lambda);
        rx *= s;
        ry *= s;
        0.0
    } else {
        let sign = if large_arc == sweep { -1.0 } else { 1.0 };
        sign * libm_sqrt((1.0 - lambda) / lambda)
    };
    let cxp = factor * rx * ny;
    let cyp = -factor * ry * nx;

    let cx = cos_phi * cxp - sin_phi * cyp + (x1 + x2) * 0.5;
    let cy = sin_phi * cxp + cos_phi * cyp + (y1 + y2) * 0.5;

    let ux = (x1p - cxp) / rx;
    let uy = (y1p - cyp) / ry;
    let vx = (-x1p - cxp) / rx;
    let vy = (-y1p - cyp) / ry;

    let theta1 = angle(1.0, 0.0, ux, uy);
    let mut d_theta = angle(ux, uy, vx, vy);

    if !sweep && d_theta > 0.0 {
        d_theta -= 2.0 * core::f32::consts::PI;
    } else if sweep && d_theta < 0.0 {
        d_theta += 2.0 * core::f32::consts::PI;
    }

    // Approximate arcs densely enough for small UI icons.  A single chord per
    // quarter circle turns magnifiers, clocks, and circular logos into angular
    // shapes; browsers keep the chord error well below a device pixel.
    let n_segs = arc_segment_count(d_theta, rx, ry, device_scale(xform));
    let dt = d_theta / n_segs as f32;
    let mut theta = theta1;
    for _ in 1..n_segs {
        theta += dt;
        let px = cos_phi * rx * libm_cos(theta) - sin_phi * ry * libm_sin(theta) + cx;
        let py = sin_phi * rx * libm_cos(theta) + cos_phi * ry * libm_sin(theta) + cy;
        out.push(apply_and_scale(xform, px, py, scale));
    }
    // Preserve the exact junction with the following segment.
    out.push(apply_and_scale(xform, x2, y2, scale));
}

// Bound the largest stretch by the maximum row sum of MᵀM. The
// matrix already includes viewBox and all enclosing transforms.
fn device_scale(xform: &Transform) -> f32 {
    let [a, b, c, d, _, _] = xform.0;
    libm_sqrt((a*a + b*b).max(c*c + d*d) + (a*c + b*d).abs())
}

fn arc_segment_count(d_theta: f32, rx: f32, ry: f32, scale: f32) -> u32 {
    let sweep = d_theta.abs();
    if sweep < 1e-6 {
        return 1;
    }

    let per_quarter = libm_ceil(sweep / (core::f32::consts::PI * 0.125)) as u32;
    let radius_px = rx.abs().max(ry.abs()) * scale.abs();
    let error_limited = if radius_px > 0.25 {
        let cos_arg = (1.0 - 0.25 / radius_px).max(-1.0).min(1.0);
        // Even if cos_arg rounds to 1, use the whole segment budget.
        // A fixed minimum angle visibly facets circles at high zoom.
        let max_step = (2.0 * libm_acos(cos_arg)).max(sweep / 256.0);
        libm_ceil(sweep / max_step) as u32
    } else {
        1
    };

    per_quarter.max(error_limited).max(1).min(256)
}

fn angle(ux: f32, uy: f32, vx: f32, vy: f32) -> f32 {
    crate::types::libm_atan2(ux * vy - uy * vx, ux * vx + uy * vy)
}

// ── Rect → polygon ───────────────────────────────────────────────────

/// Convert a rounded rectangle to a flat polyline in the picture. Every corner
/// is a quarter of an ellipse, as smooth as the picture is large.
pub fn rect_to_poly(x: f32, y: f32, w: f32, h: f32, rx: f32, ry: f32, xform: &Transform) -> Vec<(f32, f32)> {
    let rx = rx.min(w * 0.5);
    let ry = ry.min(h * 0.5);
    if !(rx > 0.0 && ry > 0.0) {
        return [(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y)]
            .map(|(x, y)| xform.apply(x, y)).to_vec();
    }
    let quarter = core::f32::consts::FRAC_PI_2;
    let steps = (arc_segment_count(quarter, rx, ry, device_scale(xform)) as usize).clamp(2, 64);
    let mut points = Vec::with_capacity(4 * (steps + 1) + 1);
    // Centres from the upper right corner on, clockwise.
    let corners = [(x + w - rx, y + ry), (x + w - rx, y + h - ry), (x + rx, y + h - ry), (x + rx, y + ry)];
    for (turn, (cx, cy)) in corners.into_iter().enumerate() {
        for step in 0..=steps {
            let angle = quarter * (turn as f32 - 1.0 + step as f32 / steps as f32);
            points.push(xform.apply(cx + rx * libm_cos(angle), cy + ry * libm_sin(angle)));
        }
    }
    points.push(points[0]);
    points
}

/// Convert a circle to a flat polygon.
pub fn circle_to_poly(cx: f32, cy: f32, r: f32, xform: &Transform, scale: f32) -> Vec<(f32, f32)> {
    ellipse_to_poly(cx, cy, r, r, xform, scale)
}

/// Convert an ellipse to a flat polygon.
pub fn ellipse_to_poly(cx: f32, cy: f32, rx: f32, ry: f32, xform: &Transform, scale: f32) -> Vec<(f32, f32)> {
    let stretch = device_scale(xform);
    // Retain icon sampling density without oversampling a reduced group.
    let radius = rx.max(ry) * scale.abs().min(stretch);
    let n = (libm_ceil(radius * core::f32::consts::TAU) as usize)
        .max(arc_segment_count(core::f32::consts::TAU, rx, ry, stretch) as usize)
        .min(256);
    let mut pts = Vec::with_capacity(n + 1);
    for i in 0..n {
        let angle = 2.0 * core::f32::consts::PI * i as f32 / n as f32;
        let x = cx + rx * libm_cos(angle);
        let y = cy + ry * libm_sin(angle);
        pts.push(apply_and_scale(xform, x, y, scale));
    }
    pts.push(pts[0]);
    pts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounded_corners_follow_an_ellipse_at_every_size() {
        for (size, scale) in [(1.0, 200.0), (24.0, 5.0), (300.0, 1.0)] {
            let (rx, ry) = (size * 0.25, size * 0.125);
            let xform = Transform([scale, 0.0, 0.0, scale, 0.0, 0.0]);
            let points = rect_to_poly(0.0, 0.0, size, size, rx, ry, &xform);
            assert!(points.len() > 24 && points.first() == points.last(), "{}", points.len());
            for &(x, y) in &points {
                let (x, y) = (x / scale, y / scale);
                let out = |v: f32, r: f32| ((r - v).max(v - (size - r)).max(0.0) / r).powi(2);
                assert!(out(x, rx) + out(y, ry) <= 1.001, "{x} {y}");
            }
        }
        assert_eq!(rect_to_poly(1.0, 1.0, 2.0, 2.0, 0.0, 1.0, &Transform::identity()).len(), 5);
    }

    #[test]
    fn arc_flags_are_single_digits_even_without_separators() {
        let compact = parse_path_d("M1 1A2 2 0 013 4 5 5 0 109 10a6 6 0 11.5-.25Z");
        let spaced = parse_path_d("M1 1A2 2 0 0 1 3 4 5 5 0 1 0 9 10a6 6 0 1 1 .5 -.25Z");
        assert_eq!(compact.len(), 5);
        assert!(matches!(compact[1], PathCmd::ArcTo { large: false, sweep: true, x: 3., y: 4., .. }));
        assert!(matches!(compact[2], PathCmd::ArcTo { large: true, sweep: false, x: 9., y: 10., .. }));
        assert!(matches!(compact[3], PathCmd::ArcTo { large: true, sweep: true, x: 9.5, y: 9.75, .. }));
        let raster = |commands: &[PathCmd]| flatten(commands, &Transform::identity(), 1.);
        assert_eq!(raster(&compact), raster(&spaced));
    }

    #[test]
    fn malformed_arc_flags_do_not_become_boolean_numbers() {
        for invalid in ["M0 0A1 1 0 2 0 5 0", "M0 0a1 1 0 0 -1 3 0"] {
            assert_eq!(parse_path_d(invalid).len(), 1);
        }
    }

    #[test]
    fn steep_arcs_keep_their_quadrant_and_endpoint() {
        for x in [-1.0, -0.01, 0.01, 1.0] {
            for y in [-16.0f32, -1.0, 0.1, 1.0, 16.0] {
                assert!((angle(1., 0., x, y) - y.atan2(x)).abs() < 0.00002);
            }
        }
        let mut points = Vec::new();
        flatten_arc(0., 20., 20., 20., 0., false, false, 20., 0.,
            &mut points, &Transform::identity(), 1.);
        assert_eq!(points.last(), Some(&(20., 0.)));
        assert!(points.iter().all(|&(x,y)| (x*x + y*y - 400.).abs() < 1.));
    }

    #[test]
    fn arc_stretch_tracks_the_transform_across_scales() {
        for value in [f32::from_bits(1), f32::MIN_POSITIVE, 1e-18, 1e-6, 1., 1e10, f32::MAX] {
            assert!((libm_sqrt(value) / value.sqrt() - 1.).abs() < 2e-7);
        }
        let transform = Transform([0., -100., 50., 0., 10., 20.]);
        let pts = ellipse_to_poly(0., 0., 1., 1., &transform, 1.);
        assert_eq!(pts.first(), pts.last());
        assert!(pts.len() > 40);
        let mut arc = Vec::new();
        flatten_arc(-1., 0., 0.00001, 0.00001, 0., false, true, 1., 0.,
            &mut arc, &transform, 1.);
        assert_eq!(arc.last(), Some(&(10., -80.)));
        for (x, y) in arc {
            let r2 = ((x - 10.) / 50.).powi(2) + ((y - 20.) / 100.).powi(2);
            assert!((r2 - 1.).abs() < 0.001);
        }
    }

    #[test]
    fn subdivision_uses_the_screen_radius_and_full_segment_budget() {
        let turn = core::f32::consts::TAU;
        assert_eq!(arc_segment_count(turn, 4000., 4000., 1.), 256);
        assert_eq!(arc_segment_count(turn, 1e12, 1e12, 1.), 256);
        let half = arc_segment_count(turn / 2., 4000., 4000., 1.);
        assert!(half >= 141 && half <= 142, "half-circle segments: {half}");
        let reduced = Transform([0.001, 0., 0., 0.001, 0., 0.]);
        let small = circle_to_poly(0., 0., 10000., &reduced, 1.);
        let direct = circle_to_poly(0., 0., 10., &Transform::identity(), 1.);
        assert_eq!(small.len(), direct.len());
        assert_eq!(small.first(), small.last());
        assert!(small.len() < 70);
    }

    #[test]
    fn arc_flattening_uses_multiple_segments_per_quarter_circle() {
        let quarter = core::f32::consts::PI * 0.5;
        assert!(arc_segment_count(quarter, 8.0, 8.0, 1.0) >= 4);
        assert!(arc_segment_count(quarter, 64.0, 64.0, 1.0) > 4);
    }

    #[test]
    fn google_search_icon_arc_path_keeps_curves_detailed() {
        let cmds = parse_path_d(
            "M9.5 3a6.5 6.5 0 0 1 5.2 10.4l4.45 4.45-1.4 1.4-4.45-4.45A6.5 6.5 0 1 1 9.5 3m0 2a4.5 4.5 0 1 0 0 9 4.5 4.5 0 0 0 0-9",
        );
        let polys = flatten(&cmds, &Transform::identity(), 1.0);
        let point_count: usize = polys.iter().map(Vec::len).sum();
        assert!(point_count >= 32, "point_count={point_count}");
    }
}
