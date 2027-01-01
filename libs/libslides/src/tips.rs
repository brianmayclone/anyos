// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Arrow heads and other ends of lines.

use alloc::vec::Vec;

use libpdfwrite::{Path, Segment};

use crate::outline::{ellipse, polygon};
use crate::shape::{Line, Tip};

/// The line, shortened below its ends, and the ends. True is filled, false is stroked.
pub fn with(path: &Path, line: &Line, width: f64) -> (Path, Vec<(Path, bool)>) {
    let mut path = path.clone();
    let mut tips = Vec::new();
    if (line.start, line.end) == (Tip::None, Tip::None) || path.iter().any(|s| matches!(s, Segment::Close)) {
        return (path, tips);
    }
    let size = (width * 3.5).max(5.);
    let begin = match path.get(1) {
        Some(Segment::Line(p)) => Some(*p),
        Some(Segment::Curve(c)) => Some(c[0]),
        _ => None,
    };
    if let (Some(Segment::Move(at)), Some(from)) = (path.first_mut(), begin) {
        tips.extend(tip(line.start, at, from, size));
    }
    let before = path.len().checked_sub(2).and_then(|n| match path[n] {
        Segment::Move(p) | Segment::Line(p) => Some(p),
        Segment::Curve(c) => Some(c[2]),
        Segment::Close => None,
    });
    match (path.last_mut(), before) {
        (Some(Segment::Line(at)), Some(from)) => tips.extend(tip(line.end, at, from, size)),
        (Some(Segment::Curve([_, from, at])), _) => tips.extend(tip(line.end, at, *from, size)),
        _ => {}
    }
    (path, tips)
}

/// The end at `at` of a line that comes from `from`. Moves `at` back below it.
fn tip(kind: Tip, at: &mut [f64; 2], from: [f64; 2], size: f64) -> Option<(Path, bool)> {
    let (dx, dy) = (at[0] - from[0], at[1] - from[1]);
    let length = libm::hypot(dx, dy);
    if kind == Tip::None || length < 1e-6 {
        return None;
    }
    let (dx, dy, end) = (dx / length, dy / length, *at);
    // Along the line and across it, in sizes.
    let place = |along: f64, across: f64| [end[0] + (dx * along - dy * across) * size, end[1] + (dy * along + dx * across) * size];
    let back: f64 = match kind {
        Tip::Triangle => 0.9,
        Tip::Stealth => 0.7,
        _ => 0.,
    };
    *at = place(-back.min(length / size), 0.);
    Some(match kind {
        Tip::Triangle => (polygon(&[end, place(-1., 0.5), place(-1., -0.5)]), true),
        Tip::Stealth => (polygon(&[end, place(-1., 0.5), place(-0.7, 0.), place(-1., -0.5)]), true),
        Tip::Diamond => (polygon(&[place(0.5, 0.), place(0., 0.5), place(-0.5, 0.), place(0., -0.5)]), true),
        Tip::Circle => (ellipse(end[0], end[1], size / 2., size / 2.), true),
        _ => (alloc::vec![Segment::Move(place(-1., 0.55)), Segment::Line(end), Segment::Line(place(-1., -0.55))], false),
    })
}
