//! Shapes of water wheels, belts, lifts and pipes. What stands still belongs to
//! the chunk, what moves is drawn anew for every picture.

use super::furniture::Piece;
use super::{textures, Vec, FLOATS_PER_VERTEX};
use crate::block::*;
use crate::machines::wheel::RADIUS;
use crate::math::*;
use crate::physics::Cell;

const IRON: crate::block::Id = textures::METAL;
/// Paddles of a wheel.
const PADDLES: usize = 12;

/// A box around the origin, moved out by `far` and turned around the axle.
fn board(out: &mut Vec<f32>, size: V3, far: V3, angle: f32, tile: crate::block::Id) {
    let first = out.len();
    let half = size.map(|v| v * 0.5);
    Piece::new(out, [0, 0, 0], 0).part([0, 1, 2].map(|k| 0.5 - half[k]), [0, 1, 2].map(|k| 0.5 + half[k]), tile);
    let (s, c) = sin_cos(angle);
    let turn = |x: f32, y: f32| (x * c - y * s, x * s + y * c);
    for v in out[first..].chunks_exact_mut(FLOATS_PER_VERTEX) {
        (v[0], v[1]) = turn(v[0] - 0.5 + far[0], v[1] - 0.5 + far[1]);
        v[2] += far[2] - 0.5;
        (v[6], v[7]) = turn(v[6], v[7]);
    }
}

/// A wheel around the origin with its axle along z.
pub fn wheel() -> Vec<f32> {
    let mut out = Vec::new();
    let sector = core::f32::consts::TAU / PADDLES as f32;
    // Two boxes across each other make a round axle.
    for turn in [0.0, core::f32::consts::FRAC_PI_4] {
        board(&mut out, [0.15, 0.15, 1.0], [0.0; 3], turn, IRON);
        board(&mut out, [0.34, 0.34, 0.82], [0.0; 3], turn, WOOD_LOG);
    }
    for i in 0..PADDLES {
        let angle = i as f32 * sector;
        for z in [-0.35, 0.35] {
            board(&mut out, [0.1, 0.72, 0.08], [RADIUS - 0.24, 0.0, z], angle + sector * 0.5, WOOD_PLANKS);
            if i % 2 == 0 {
                board(&mut out, [1.0, 0.09, 0.07], [0.64, 0.0, z], angle, WOOD_LOG);
            }
            // Iron where two parts of the rim meet.
            board(&mut out, [0.13, 0.12, 0.095], [RADIUS - 0.24, 0.0, z], angle, IRON);
        }
        board(&mut out, [0.42, 0.045, 0.76], [RADIUS - 0.21, 0.0, 0.0], angle, WOOD_PLANKS);
    }
    out
}

/// Frame and legs of a belt that runs away from somebody who looks north.
pub(super) fn belt(p: &mut Piece) {
    for (x, z) in [(0.08, 0.1), (0.8, 0.1), (0.08, 0.78), (0.8, 0.78)] {
        p.part([x, 0.0, z], [x + 0.12, 0.78, z + 0.12], WOOD_LOG);
    }
    p.part([0.2, 0.3, 0.13], [0.8, 0.38, 0.19], WOOD_PLANKS);
    p.part([0.2, 0.3, 0.81], [0.8, 0.38, 0.87], WOOD_PLANKS);
    for x in [0.02, 0.9] {
        p.part([x, 0.76, 0.0], [x + 0.08, 1.0, 1.0], IRON);
    }
    p.part([0.1, 0.9, 0.0], [0.9, 0.97, 1.0], textures::DARK);
    for z in [0.04, 0.36, 0.68] {
        p.part([0.1, 0.78, z], [0.9, 0.88, z + 0.1], IRON);
    }
    // Marks on the frame point ahead.
    for i in 0..4 {
        let (z, w) = (0.3 + i as f32 * 0.05, 0.012 + i as f32 * 0.018);
        for x in [0.008, 0.98] {
            p.part([x, 0.88 - w, z], [x + 0.012, 0.88 + w, z + 0.05], textures::COPPER_LIVE);
        }
    }
}

/// The slats of a running belt. `part` goes from 0 to 1 for each of them.
pub fn slats(out: &mut Vec<f32>, cell: Cell, direction: u8, part: f32) {
    let mut p = Piece::new(out, cell, direction);
    for i in 0..4 {
        let z = 1.0 - (i as f32 + part) * 0.25;
        p.part([0.12, 0.97, (z - 0.05).max(0.0)], [0.88, 0.988, z], HOPPER);
    }
}

/// The housing of a lift.
pub(super) fn base(p: &mut Piece) {
    p.part([0.0, 0.0, 0.0], [1.0, 0.16, 1.0], IRON);
    p.part([0.07, 0.16, 0.07], [0.93, 0.84, 0.93], textures::DARK);
    for (x, z) in [(0.0, 0.0), (0.88, 0.0), (0.0, 0.88), (0.88, 0.88)] {
        p.part([x, 0.16, z], [x + 0.12, 0.84, z + 0.12], IRON);
    }
    p.part([0.28, 0.84, 0.28], [0.72, 0.88, 0.72], IRON);
}

/// The platform over one block of a lift with its piston. `sides` tells
/// where it ends: north, east, south, west.
pub fn platform(out: &mut Vec<f32>, cell: Cell, height: f32, sides: [bool; 4]) {
    let y = 1.0 + height;
    // A telescope of three tubes. Long parts go on in pieces, so that the
    // metal is not stretched.
    let mut p = Piece::new(out, cell, 0);
    let pieces = ((height / 0.98) as i32 + 1).min(98);
    for i in 0..pieces {
        let (low, high) = (0.86 + height * i as f32 / pieces as f32, 0.86 + height * (i + 1) as f32 / pieces as f32);
        let half = if i * 3 < pieces { 0.17 } else if i * 3 < pieces * 2 { 0.13 } else { 0.09 };
        p.part([0.5 - half, low, 0.5 - half * 0.6], [0.5 + half, high, 0.5 + half * 0.6], IRON);
        p.part([0.5 - half * 0.6, low, 0.5 - half], [0.5 + half * 0.6, high, 0.5 + half], IRON);
    }
    p.part([0.0, y - 0.06, 0.0], [1.0, y, 1.0], WOOD_PLANKS);
    p.part([0.3, y - 0.14, 0.02], [0.7, y - 0.06, 0.98], IRON);
    for (turn, _) in sides.iter().enumerate().filter(|s| *s.1) {
        let mut edge = Piece::new(p.out, cell, turn as u8);
        edge.part([0.0, y - 0.13, -0.004], [1.0, y + 0.012, 0.06], IRON);
        for x in [0.06, 0.38, 0.7] {
            edge.part([x, y - 0.1, -0.012], [x + 0.18, y - 0.03, -0.004], textures::SHIRT + 2);
        }
    }
}

/// A ram: a valve box, and the round vessel whose air pushes the water up.
pub(super) fn ram(p: &mut Piece) {
    p.part([0.04, 0.0, 0.1], [0.96, 0.1, 0.9], COBBLESTONE);
    p.part([0.08, 0.1, 0.3], [0.92, 0.36, 0.7], IRON);
    for x in [0.02, 0.9] {
        p.part([x, 0.12, 0.24], [x + 0.08, 0.42, 0.76], textures::DARK);
    }
    // Three boxes across each other look round.
    for (low, high, wide) in [(0.36, 0.44, 0.2), (0.44, 0.84, 0.27), (0.84, 0.93, 0.19)] {
        for (a, b) in [(wide, wide * 0.5), (wide * 0.8, wide * 0.8), (wide * 0.5, wide)] {
            p.part([0.4 - a, low, 0.5 - b], [0.4 + a, high, 0.5 + b], LOCO);
        }
    }
    p.part([0.12, 0.6, 0.21], [0.68, 0.64, 0.79], CABLE);
    // The valve that beats.
    p.part([0.74, 0.36, 0.42], [0.88, 0.56, 0.58], CABLE);
    p.part([0.79, 0.56, 0.47], [0.83, 0.74, 0.53], IRON);
    p.part([0.73, 0.7, 0.44], [0.89, 0.74, 0.56], textures::RED);
}

/// A pipe with an arm to every joined side, in the order of `SIDES`.
pub(super) fn pipe(p: &mut Piece, joined: [bool; 6]) {
    const R: f32 = 0.12;
    const FLANGE: f32 = 0.17;
    let mut joined = joined;
    if !joined.contains(&true) {
        // Alone it lies along the ground.
        for (i, s) in crate::physics::SIDES.iter().enumerate() {
            joined[i] = s[0] != 0;
        }
    }
    let round = |p: &mut Piece, axis: usize, low: f32, high: f32, r: f32| {
        for (a, b) in [(r, r * 0.45), (r * 0.76, r * 0.76), (r * 0.45, r)] {
            let (mut from, mut to) = ([0.5 - a; 3], [0.5 + a; 3]);
            let other = if axis == 2 { 0 } else { 2 };
            (from[other], to[other]) = (0.5 - b, 0.5 + b);
            (from[axis], to[axis]) = (low, high);
            p.part(from, to, PIPE);
        }
    };
    for (s, _) in crate::physics::SIDES.iter().zip(joined).filter(|j| j.1) {
        let axis = (0..3).find(|k| s[*k] != 0).unwrap_or(0);
        let (low, high, end) = if s[axis] > 0 { (0.5, 1.0, [0.94, 1.0]) } else { (0.0, 0.5, [0.0, 0.06]) };
        round(p, axis, low, high, R);
        round(p, axis, end[0], end[1], FLANGE);
    }
    p.part([0.5 - 0.13; 3], [0.5 + 0.13; 3], PIPE);
    // A foot, unless it goes down.
    if !crate::physics::SIDES.iter().zip(joined).any(|(s, j)| j && s[1] < 0) {
        p.part([0.44, 0.0, 0.44], [0.56, 0.38, 0.56], IRON);
        p.part([0.34, 0.0, 0.34], [0.66, 0.05, 0.66], IRON);
    }
}

/// A village fountain: a stone trough and a post with a spout.
pub(super) fn fountain(p: &mut Piece) {
    p.part([0.0, 0.0, 0.0], [1.0, 0.14, 1.0], COBBLESTONE);
    for (low, high) in [([0.0, 0.14, 0.0], [1.0, 0.56, 0.12]), ([0.0, 0.14, 0.88], [1.0, 0.56, 1.0]), ([0.0, 0.14, 0.12], [0.12, 0.56, 0.88]), ([0.88, 0.14, 0.12], [1.0, 0.56, 0.88])] {
        p.part(low, high, COBBLESTONE);
    }
    p.part([0.36, 0.14, 0.64], [0.64, 1.02, 0.9], SANDSTONE);
    p.part([0.32, 1.02, 0.6], [0.68, 1.1, 0.94], COBBLESTONE);
    p.part([0.46, 0.84, 0.4], [0.54, 0.91, 0.66], CABLE);
    p.part([0.46, 0.78, 0.4], [0.54, 0.86, 0.46], CABLE);
}

/// The water in a fountain that runs. `part` goes round from 0 to 1.
pub fn splash(out: &mut Vec<f32>, cell: Cell, part: f32) {
    let mut p = Piece::new(out, cell, 0);
    let wave = sin_cos(part * core::f32::consts::TAU).0;
    p.shape([0.12, 0.3, 0.12], [0.88, 0.47 + wave * 0.006, 0.88], WATER, -0.8, 1.2);
    let thin = 0.026 + wave * 0.004;
    p.shape([0.5 - thin, 0.46, 0.43 - thin], [0.5 + thin, 0.8, 0.43 + thin], WATER, -0.8, 1.6);
    // Rings run out from where it falls.
    for i in 0..2 {
        let t = (part * 2.0 + i as f32 * 0.5) % 1.0;
        let r = 0.05 + t * 0.2;
        let y = 0.476 + (1.0 - t) * 0.012;
        for (low, high) in [([0.5 - r, 0.47, 0.43 - r], [0.5 + r, y, 0.445 - r]), ([0.5 - r, 0.47, 0.415 + r], [0.5 + r, y, 0.43 + r]), ([0.5 - r, 0.47, 0.43 - r], [0.515 - r, y, 0.43 + r]), ([0.485 + r, 0.47, 0.43 - r], [0.5 + r, y, 0.43 + r])] {
            p.shape(low, high, WATER, -0.8, 1.9);
        }
    }
}
