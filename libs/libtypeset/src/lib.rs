// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Pages of `libdocument` with the fonts of the system. [`Fonts`] measures for the
//! layout, [`Screen`] draws pages into pixels, [`pdf`] makes a file for the printer.
//! All of them use the same faces, so what is printed is what the window showed.
#![cfg_attr(not(any(test, feature = "host")), no_std)]
extern crate alloc;

mod fonts;
mod pdf;
mod pictures;
mod screen;

pub use fonts::{Family, Fonts, System};
pub use pdf::pdf;
pub use pictures::{Bitmap, Pictures};
pub use screen::Screen;

use libdocument::layout::{Rect, Run};
use libdocument::{Colour, Length, Look, Underline};

const LINK: u32 = 0x0B57D0;

/// The colour of letters. Links have their own unless the document says otherwise.
fn ink(run: &Run) -> u32 {
    match run.look.colour {
        Colour::Rgb(colour) => colour,
        Colour::Auto if run.link => LINK,
        // Automatic letters stay legible on a dark ground.
        Colour::Auto => match run.look.ground {
            Colour::Rgb(ground) if bright(ground) < 110 => 0xFFFFFF,
            _ => 0,
        },
    }
}

fn bright(colour: u32) -> u32 {
    ((colour >> 16 & 255) * 299 + (colour >> 8 & 255) * 587 + (colour & 255) * 114) / 1000
}

/// Lines under and through letters: their area, and whether they are broken.
fn lines(run: &Run, mut line: impl FnMut(Rect, Dash)) {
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

#[derive(Clone, Copy, PartialEq)]
enum Dash {
    Solid,
    Dots,
    Dashes,
}

impl Dash {
    /// The parts of a line in units of its thickness.
    fn parts(self, area: Rect, mut part: impl FnMut(Rect)) {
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
