// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Handles of a chosen shape, and what dragging them does to its place.

use alloc::vec::Vec;

use libdocument::layout::Rect;
use libdocument::length::{INCH, POINT};
use libdocument::Length;

use crate::draw::turned;
use crate::shape::{Place, TURN};

/// Where a handle sits: -1 is left or top, 1 right or bottom, 0 between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    Size(i8, i8),
    Turn,
}

pub const GRIPS: [Grip; 9] = [
    Grip::Turn, Grip::Size(-1, -1), Grip::Size(1, -1), Grip::Size(1, 1), Grip::Size(-1, 1),
    Grip::Size(0, -1), Grip::Size(1, 0), Grip::Size(0, 1), Grip::Size(-1, 0),
];

/// No shape becomes smaller.
const LEAST: f64 = INCH as f64 / 20.;

fn centre(place: &Place) -> (f64, f64) {
    (place.area.x as f64 + place.area.w as f64 / 2., place.area.y as f64 + place.area.h as f64 / 2.)
}

/// From the slide to the turned shape, measured from its middle.
pub fn inside(place: &Place, at: (Length, Length)) -> (f64, f64) {
    let (cx, cy) = centre(place);
    let (sin, cos) = turned(place.turn);
    let (x, y) = (at.0 as f64 - cx, at.1 as f64 - cy);
    (x * cos + y * sin, y * cos - x * sin)
}

/// The place of each handle on the slide. `away` is the distance of the one for turning.
/// A line has only its two ends.
pub fn grips(place: &Place, line: bool, away: Length) -> Vec<(Grip, (Length, Length))> {
    let (cx, cy) = centre(place);
    let (sin, cos) = turned(place.turn);
    let (w, h) = (place.area.w as f64 / 2., place.area.h as f64 / 2.);
    let at = |x: f64, y: f64| ((cx + x * cos - y * sin) as Length, (cy + x * sin + y * cos) as Length);
    GRIPS.iter().filter_map(|grip| match *grip {
        Grip::Turn => (!line).then(|| (*grip, at(0., -h - away as f64))),
        Grip::Size(x, y) => {
            // The ends lie on one diagonal, flipping chooses which.
            let diagonal = if place.flip_h == place.flip_v { 1 } else { -1 };
            (!line || x * y == diagonal).then(|| (*grip, at(x as f64 * w, y as f64 * h)))
        }
    }).collect()
}

/// The place after a handle was dragged to `at`. `ratio` keeps the proportions.
pub fn resized(old: &Place, x: i8, y: i8, at: (Length, Length), ratio: bool, line: bool) -> Place {
    let (px, py) = inside(old, at);
    let (w, h) = (old.area.w as f64, old.area.h as f64);
    // The opposite side does not move.
    let (fx, fy) = (-(x as f64) * w / 2., -(y as f64) * h / 2.);
    let least = if line { 0. } else { LEAST };
    let mut new = (if x == 0 { w } else { (px - fx) * x as f64 }, if y == 0 { h } else { (py - fy) * y as f64 });
    if ratio && w > 0. && h > 0. {
        let scale = match (x, y) {
            (0, _) => new.1 / h,
            (_, 0) => new.0 / w,
            _ => (new.0 / w).max(new.1 / h),
        }.max(least / w.min(h));
        new = (w * scale, h * scale);
    }
    let (flip_x, flip_y) = (new.0 < 0. && line, new.1 < 0. && line);
    if !line {
        new = (new.0.max(least), new.1.max(least));
    }
    // The middle lies between the side that stays and the one that moves.
    let (mx, my) = (if x == 0 { 0. } else { fx + new.0 * x as f64 / 2. }, if y == 0 { 0. } else { fy + new.1 * y as f64 / 2. });
    let (sin, cos) = turned(old.turn);
    let (cx, cy) = centre(old);
    let (cx, cy) = (cx + mx * cos - my * sin, cy + mx * sin + my * cos);
    let (w, h) = (new.0.abs(), new.1.abs());
    Place {
        area: Rect { x: (cx - w / 2.) as Length, y: (cy - h / 2.) as Length, w: w as Length, h: h as Length },
        flip_h: old.flip_h != flip_x, flip_v: old.flip_v != flip_y, turn: old.turn,
    }
}

/// The angle that leads the handle for turning to `at`. It stops at every eighth of a
/// turn, and with `steps` at every 15 degrees.
pub fn angle(place: &Place, at: (Length, Length), steps: bool) -> i32 {
    let (cx, cy) = centre(place);
    let turn = libm::atan2(at.0 as f64 - cx, cy - at.1 as f64) / core::f64::consts::TAU * TURN as f64;
    let near = |step: i32| (libm::round(turn / step as f64) as i32) * step;
    let eighth = near(TURN / 8);
    let turn = if steps {
        near(TURN / 24)
    } else if (turn - eighth as f64).abs() < TURN as f64 / 120. {
        eighth
    } else {
        near(TURN / 360)
    };
    turn.rem_euclid(TURN)
}

/// Is the place on the shape? Lines need the pointer close by.
pub fn hits(place: &Place, line: bool, at: (Length, Length), reach: Length) -> bool {
    let (x, y) = inside(place, at);
    let (w, h) = (place.area.w as f64 / 2., place.area.h as f64 / 2.);
    let reach = reach.max(POINT) as f64;
    if !line {
        return x.abs() <= w + reach / 4. && y.abs() <= h + reach / 4.;
    }
    let side = if place.flip_h == place.flip_v { 1. } else { -1. };
    let (dx, dy) = (2. * w, 2. * h * side);
    let length = libm::hypot(dx, dy).max(1.);
    let along = ((x * dx + y * dy) / length).clamp(-length / 2., length / 2.);
    libm::hypot(x - dx / length * along, y - dy / length * along) <= reach
}
