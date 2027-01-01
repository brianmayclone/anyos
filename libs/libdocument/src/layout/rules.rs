// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Lines under and through letters, the same for every [`super::Paper`].

use super::measure::{Rect, Run};
use crate::format::{Look, Underline};
use crate::length::Length;

/// Lines under and through letters: their area, and whether they are broken.
pub fn lines(run: &Run, mut line: impl FnMut(Rect, Dash)) {
    let Look { underline, strike, .. } = run.look;
    let thick = (run.em / 16).max(1);
    let at = |y: Length, h: Length| Rect { x: run.x, y: run.baseline + y, w: run.width, h };
    let low = run.em / 9;
    let kind = if run.link && *underline == Underline::None { Underline::Single } else { *underline };
    match kind {
        Underline::None => {}
        Underline::Single => line(at(low, thick), Dash::Solid),
        Underline::Double => {
            line(at(low - thick / 2, thick / 3 * 2), Dash::Solid);
            line(at(low + thick, thick / 3 * 2), Dash::Solid);
        }
        Underline::Thick => line(at(low, thick * 2), Dash::Solid),
        Underline::Dotted => line(at(low, thick), Dash::Dots),
        Underline::Dashed | Underline::Wave => line(at(low, thick), Dash::Dashes),
        Underline::Words => {
            let letters: alloc::vec::Vec<char> = run.text.chars().collect();
            for (n, _) in letters.iter().enumerate().filter(|(_, c)| **c != ' ') {
                let x = run.places[n];
                let end = run.places.get(n + 1).copied().unwrap_or(run.width);
                line(Rect { x: run.x + x, w: end - x, ..at(low, thick) }, Dash::Solid);
            }
        }
    }
    if *strike {
        line(at(-(run.em / 10 * 3), thick), Dash::Solid);
    }
}

/// How a line is broken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dash {
    Solid,
    Dots,
    Dashes,
}

impl Dash {
    /// The parts of a line in units of its thickness.
    pub fn parts(self, area: Rect, mut part: impl FnMut(Rect)) {
        let (long, gap) = match self {
            Dash::Solid => return part(area),
            Dash::Dots => (area.h, area.h),
            Dash::Dashes => (area.h * 4, area.h * 2),
        };
        let step = (long + gap).max(1);
        let count = (area.w / step).clamp(0, 4000);
        (0..=count).map(|n| n * step).filter(|x| *x < area.w).for_each(|x| {
            part(Rect { x: area.x + x, w: long.min(area.w - x), ..area });
        });
    }
}
