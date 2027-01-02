// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Lines up what is dragged with the slide and with other shapes.

use alloc::vec::Vec;

use libdocument::layout::Rect;
use libdocument::Length;

/// A line across the slide where two edges or middles meet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Guide {
    pub upright: bool,
    pub at: Length,
    pub from: Length,
    pub to: Length,
}

/// Start, middle and end along one direction.
fn marks(area: &Rect, upright: bool) -> [Length; 3] {
    let (start, size) = if upright { (area.x, area.w) } else { (area.y, area.h) };
    [start, start + size / 2, start + size]
}

fn reach_of(area: &Rect, upright: bool) -> (Length, Length) {
    if upright { (area.y, area.bottom()) } else { (area.x, area.right()) }
}

/// How far to move `area` so that one of its `which` marks meets one of another area,
/// not farther than `reach`, and the lines to show for it.
pub fn snap(area: &Rect, others: &[Rect], upright: bool, which: [bool; 3], reach: Length) -> (Length, Vec<Guide>) {
    let own = marks(area, upright);
    let pairs = || others.iter().flat_map(|o| marks(o, upright).map(|mark| (mark, o)));
    let near = own.iter().zip(which).filter(|o| o.1).flat_map(|(own, _)| pairs().map(move |(mark, _)| mark - own));
    let Some(shift) = near.filter(|d| d.abs() <= reach).min_by_key(|d| d.abs()) else { return (0, Vec::new()) };
    let mut guides: Vec<Guide> = Vec::new();
    for at in own.iter().zip(which).filter(|o| o.1).map(|o| o.0 + shift) {
        for (_, other) in pairs().filter(|p| (p.0 - at).abs() < 200) {
            let (a, b) = (reach_of(area, upright), reach_of(other, upright));
            let (from, to) = (a.0.min(b.0), a.1.max(b.1));
            match guides.iter_mut().find(|g| (g.at - at).abs() < 200) {
                Some(known) => (known.from, known.to) = (known.from.min(from), known.to.max(to)),
                None => guides.push(Guide { upright, at, from, to }),
            }
        }
    }
    (shift, guides)
}
