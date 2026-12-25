// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! The outline of a stroked line (SVG 2, 13.5).
//!
//! Every segment, corner and end becomes a polygon of its own. All of them turn
//! the same way, so that the non-zero rule fills their union.

use alloc::vec;
use alloc::vec::Vec;

use crate::types::{libm_ceil, libm_cos, libm_sin, libm_sqrt, LineCap, LineJoin, Style};

type Point = (f32, f32);

struct Pen<'a> {
    half: f32,
    style: &'a Style,
    /// Steps of a half circle.
    steps: usize,
    out: Vec<Vec<Point>>,
}

/// `lines` and the result are in the coordinate system of the shape, which the
/// picture shows `scale` times as large.
pub fn outline(lines: &[Vec<Point>], style: &Style, width: f32, scale: f32) -> Vec<Vec<Point>> {
    let half = width * 0.5;
    let steps = (libm_ceil(libm_sqrt(half * scale) * 4.0) as usize).clamp(4, 48);
    let mut pen = Pen { half, style, steps, out: Vec::new() };
    for line in lines {
        let Some(&first) = line.first() else { continue };
        let closed = line.len() > 2 && line.last() == Some(&first);
        let mut points: Vec<Point> = Vec::with_capacity(line.len());
        for &point in line {
            // Steps too short to see have no direction to trust.
            if points.last().is_none_or(|&last| distance(last, point) * scale > 0.002) { points.push(point); }
        }
        if let (true, Some(last)) = (closed && points.len() > 1, points.last_mut()) { *last = first; }
        if points.len() < 2 {
            // A line without a length still shows its ends.
            if line.len() > 1 { pen.dot(first, (1.0, 0.0)); }
        } else if style.stroke_dash.is_empty() {
            pen.line(&points, closed);
        } else {
            pen.dashes(&points, closed);
        }
    }
    pen.out
}

fn direction(a: Point, b: Point) -> Point {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length = libm_sqrt(dx * dx + dy * dy);
    if length > 0.0 { (dx / length, dy / length) } else { (0.0, 0.0) }
}

impl Pen<'_> {
    fn push(&mut self, mut polygon: Vec<Point>) {
        let (ox, oy) = polygon[0];
        let mut area = 0.0;
        for pair in polygon.windows(2) {
            area += (pair[0].0 - ox) * (pair[1].1 - oy) - (pair[1].0 - ox) * (pair[0].1 - oy);
        }
        if area < 0.0 { polygon.reverse(); }
        self.out.push(polygon);
    }

    /// `points` has no two equal neighbours. A closed line ends where it began.
    fn line(&mut self, points: &[Point], closed: bool) {
        let half = self.half;
        let mut before: Option<Point> = None;
        let last = points.len() - 1;
        for (at, pair) in points.windows(2).enumerate() {
            let (a, b) = (pair[0], pair[1]);
            let to = direction(a, b);
            let (nx, ny) = (-to.1 * half, to.0 * half);
            self.push(vec![(a.0 + nx, a.1 + ny), (b.0 + nx, b.1 + ny), (b.0 - nx, b.1 - ny), (a.0 - nx, a.1 - ny)]);
            match before {
                Some(from) => self.corner(a, from, to),
                None if closed => self.corner(a, direction(points[last - 1], points[last]), to),
                None => self.end(a, (-to.0, -to.1)),
            }
            before = Some(to);
        }
        if let (false, Some(to)) = (closed, before) {
            self.end(points[last], to);
        }
    }

    fn corner(&mut self, at: Point, from: Point, to: Point) {
        let turn = from.0 * to.1 - from.1 * to.0;
        let ahead = from.0 * to.0 + from.1 * to.1;
        if turn == 0.0 && ahead > 0.0 { return; }
        // The gap opens on the outer side.
        let side = if turn > 0.0 { -self.half } else { self.half };
        let a = (-from.1 * side, from.0 * side);
        let b = (-to.1 * side, to.0 * side);
        let mut polygon = vec![at, (at.0 + a.0, at.1 + a.1)];
        match self.style.stroke_linejoin {
            // Between short pieces of a curve every join looks the same.
            LineJoin::Round if ahead < 0.95 => {
                let middle = direction((0.0, 0.0), if ahead > -0.999 { (a.0 + b.0, a.1 + b.1) } else { from });
                self.arc(&mut polygon, at, a, middle);
                self.arc(&mut polygon, at, (middle.0 * self.half, middle.1 * self.half), direction((0.0, 0.0), b));
            }
            LineJoin::Miter if 2.0 <= self.style.stroke_miterlimit * self.style.stroke_miterlimit * (1.0 + ahead) => {
                let share = 1.0 / (1.0 + ahead);
                polygon.push((at.0 + (a.0 + b.0) * share, at.1 + (a.1 + b.1) * share));
            }
            _ => {}
        }
        polygon.push((at.0 + b.0, at.1 + b.1));
        self.push(polygon);
    }

    /// Points on the circle from `start` to the direction `end`, at most a
    /// quarter of it away.
    fn arc(&self, polygon: &mut Vec<Point>, at: Point, start: Point, end: Point) {
        let u = (start.0 / self.half, start.1 / self.half);
        let cos = u.0 * end.0 + u.1 * end.1;
        // The share of a half circle, close enough to choose the steps.
        let share = (1.0 - cos.clamp(-1.0, 1.0)) * 0.5;
        let steps = (libm_ceil(libm_sqrt(share) * self.steps as f32) as usize).max(1);
        for step in 1..=steps {
            // Points on the chord, moved out to the circle.
            let t = step as f32 / steps as f32;
            let chord = (u.0 + (end.0 - u.0) * t, u.1 + (end.1 - u.1) * t);
            let out = direction((0.0, 0.0), chord);
            polygon.push((at.0 + out.0 * self.half, at.1 + out.1 * self.half));
        }
    }

    /// The end of an open line that goes towards `to`.
    fn end(&mut self, at: Point, to: Point) {
        let half = self.half;
        let (nx, ny) = (-to.1 * half, to.0 * half);
        let (fx, fy) = (to.0 * half, to.1 * half);
        match self.style.stroke_linecap {
            LineCap::Butt => {}
            LineCap::Square => self.push(vec![
                (at.0 + nx, at.1 + ny), (at.0 + nx + fx, at.1 + ny + fy),
                (at.0 - nx + fx, at.1 - ny + fy), (at.0 - nx, at.1 - ny),
            ]),
            LineCap::Round => {
                let steps = self.steps;
                let polygon = (0..=steps).map(|step| {
                    let angle = core::f32::consts::PI * step as f32 / steps as f32;
                    let (c, s) = (libm_cos(angle), libm_sin(angle));
                    (at.0 + nx * c + fx * s, at.1 + ny * c + fy * s)
                }).collect();
                self.push(polygon);
            }
        }
    }

    fn dot(&mut self, at: Point, to: Point) {
        self.end(at, to);
        self.end(at, (-to.0, -to.1));
    }

    fn dashes(&mut self, points: &[Point], closed: bool) {
        let pattern = self.style.stroke_dash.clone();
        let whole: f32 = pattern.iter().sum();
        let length: f32 = points.windows(2).map(|pair| distance(pair[0], pair[1])).sum();
        // More dashes than anyone can see are a solid line.
        if !(whole > 0.0) || !whole.is_finite() || length / whole * pattern.len() as f32 > 20_000.0 {
            return self.line(points, closed);
        }
        let offset = self.style.stroke_dashoffset % whole;
        let mut left = if offset < 0.0 { offset + whole } else { offset };
        let mut index = 0;
        while left >= pattern[index] && left > 0.0 {
            left -= pattern[index];
            index = (index + 1) % pattern.len();
        }
        let mut rest = pattern[index] - left;
        let starts_drawn = index % 2 == 0;
        let mut pieces: Vec<Vec<Point>> = Vec::new();
        let mut piece = if starts_drawn { vec![points[0]] } else { Vec::new() };
        for pair in points.windows(2) {
            let to = direction(pair[0], pair[1]);
            let mut gone = 0.0;
            let segment = distance(pair[0], pair[1]);
            while gone + rest < segment {
                gone += rest;
                let at = (pair[0].0 + to.0 * gone, pair[0].1 + to.1 * gone);
                if index % 2 == 0 {
                    if piece.last() != Some(&at) { piece.push(at); }
                    if piece.len() < 2 { self.dot(at, to); } else { pieces.push(core::mem::take(&mut piece)); }
                    piece.clear();
                } else {
                    piece = vec![at];
                }
                index = (index + 1) % pattern.len();
                rest = pattern[index];
            }
            rest -= segment - gone;
            if index % 2 == 0 && piece.last() != Some(&pair[1]) { piece.push(pair[1]); }
        }
        if piece.len() > 1 {
            // Around the start of a closed line the last dash goes on.
            match pieces.first_mut() {
                Some(first) if closed && starts_drawn => {
                    piece.extend_from_slice(&first[1..]);
                    *first = piece;
                }
                _ => pieces.push(piece),
            }
        }
        for piece in pieces { self.line(&piece, false); }
    }
}

fn distance(a: Point, b: Point) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    libm_sqrt(dx * dx + dy * dy)
}
