//! Shapes of a Tokamak. Sixteen vessels around a heart are one round ring,
//! every coil loops around it, and the heart holds everything together.
//! A part without a heart is drawn as it is carried.

use super::devices::beam;
use super::furniture::Piece;
use super::textures::{self, COPPER_LIVE, DARK, GLOW, METAL, PLASMA};
use super::{push_vertex, Vec, World};
use crate::block::{self, *};
use crate::math::*;
use crate::physics::{step, Cell};
use crate::tokamak::{heart, TUBE};

/// Brighter than any light that falls on it.
const SHINES: f32 = 2.18;
/// Radius of the ring and of its tube.
const RING: f32 = 3.0;
const THICK: f32 = 0.6;
/// Radius of a coil around the tube, and of its winding.
const LOOP: f32 = 0.92;
const WINDING: f32 = 0.17;
const FULL_TURN: f32 = core::f32::consts::TAU;

/// A bent tube: around `middle` in the plane of `u` and `v`, with `n` upright
/// on it.
struct Bend {
    middle: V3,
    axes: [V3; 3],
    radius: f32,
    thick: f32,
    sides: usize,
}

impl Bend {
    /// The part from one angle to another. `tile` tells material and light of
    /// every strip, by its number and its angle around the tube.
    fn draw(&self, out: &mut Vec<f32>, [from, to]: [f32; 2], steps: usize, tile: impl Fn(usize, f32) -> (block::Id, f32)) {
        let [u, v, n] = self.axes;
        let spot = |a: f32, b: f32| {
            let ((sa, ca), (sb, cb)) = (sin_cos(a), sin_cos(b));
            let way = add(scale(u, ca), scale(v, sa));
            let normal = add(scale(way, cb), scale(n, sb));
            (add(add(self.middle, scale(way, self.radius)), scale(normal, self.thick)), normal)
        };
        for i in 0..steps {
            let a = [i, i + 1].map(|k| from + (to - from) * k as f32 / steps as f32);
            for k in 0..self.sides {
                let b = [k, k + 1].map(|k| FULL_TURN * k as f32 / self.sides as f32);
                let (id, light) = tile(i, (b[0] + b[1]) * 0.5);
                let (u0, v0, u1, v1) = textures::block_uv(id);
                let quad = [(0, 0), (1, 0), (1, 1), (0, 1)].map(|(x, y)| (spot(a[x], b[y]), x, y));
                let faces = dot(cross(sub(quad[1].0 .0, quad[0].0 .0), sub(quad[2].0 .0, quad[0].0 .0)), quad[0].0 .1) > 0.0;
                let polish = if matches!(id, METAL | COPPER_LIVE) { -0.6 } else { 0.0 };
                for j in if faces { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] } {
                    let ((p, normal), x, y) = quad[j];
                    let along = |part: usize| 0.04 + (part + k % 2) as f32 * 0.46;
                    push_vertex(out, p, (-(u0 + (u1 - u0) * along(x)), v0 + (v1 - v0) * along(y)), light, normal, polish);
                }
            }
        }
    }
}

fn middle([x, y, z]: Cell) -> V3 {
    [x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5]
}

fn angle(i: usize) -> f32 {
    let (x, z) = TUBE[i % TUBE.len()];
    atan2(z as f32, x as f32)
}

/// The angles where a part of the ring begins and ends.
fn span(i: usize) -> [f32; 2] {
    let near = |other: f32, own: f32| own + (other - own + FULL_TURN * 1.5) % FULL_TURN - FULL_TURN * 0.5;
    let own = angle(i);
    [i + TUBE.len() - 1, i + 1].map(|k| (near(angle(k), own) + own) * 0.5)
}

/// Draw one of these. False if it is none of them.
pub(super) fn draw(out: &mut Vec<f32>, world: &World, cell: Cell, id: block::Id) -> bool {
    let get = |[x, y, z]: Cell| world.get_block(x, y, z);
    let middle_of = |c: Cell| block::item(get(c)) == HEART;
    match id {
        VESSEL => match heart(middle_of, cell) {
            Some((at, i)) => vessel(out, middle(at), span(i), i, get(at) == HEART_ON),
            None => loose_vessel(out, cell),
        },
        COIL => {
            let below = step(cell, [0, -1, 0]);
            match heart(middle_of, below).filter(|_| get(below) == VESSEL) {
                Some((at, i)) => coil(out, middle(at), angle(i)),
                None => loose_coil(out, cell),
            }
        }
        HEART | HEART_ON => core(out, world, cell, id == HEART_ON),
        COOLER => cooler(&mut Piece::new(out, cell, 0)),
        HEATER => heater(&mut Piece::new(out, cell, 0)),
        STILL => still(&mut Piece::new(out, cell, 0)),
        CONSOLE => console(&mut Piece::new(out, cell, 0)),
        DROPS => drops(&mut Piece::new(out, cell, 0)),
        _ => return false,
    }
    true
}

const FLAT: [V3; 3] = [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]];

/// A sixteenth of the ring with a flange at its end, and a window on the
/// upper half of every second one.
fn vessel(out: &mut Vec<f32>, at: V3, [from, to]: [f32; 2], i: usize, on: bool) {
    let tube = Bend { middle: at, axes: FLAT, radius: RING, thick: THICK, sides: 14 };
    let window = i % 2 == 1;
    tube.draw(out, [from, to], 4, |n, b| {
        // From the top down the outer side.
        let pane = window && (1..3).contains(&n) && (0.1..1.75).contains(&b);
        match (pane, on) {
            (true, true) => (PLASMA, SHINES),
            (true, false) => (DARK, 1.3),
            _ => (METAL, 0.95),
        }
    });
    let ring = Bend { thick: THICK + 0.05, ..tube };
    ring.draw(out, [to - 0.022, to + 0.022], 1, |_, _| (HOPPER, 0.95));
}

/// A loop of copper in a case around the tube, with its clamp on top.
fn coil(out: &mut Vec<f32>, at: V3, angle: f32) {
    let (s, c) = sin_cos(angle);
    let (away, along) = ([c, 0.0, s], [-s, 0.0, c]);
    let foot = add(at, scale(away, RING));
    let case = Bend { middle: foot, axes: [away, [0.0, 1.0, 0.0], along], radius: LOOP, thick: WINDING, sides: 8 };
    case.draw(out, [0.0, FULL_TURN], 24, |i, _| (if i % 6 == 0 { HOPPER } else { textures::SHIRT }, 0.95));
    for side in [-1.0, 1.0] {
        let copper = Bend { middle: add(foot, scale(along, side * WINDING * 0.8)), axes: case.axes, radius: LOOP + 0.05, thick: 0.075, sides: 5 };
        copper.draw(out, [0.0, FULL_TURN], 24, |_, _| (CABLE, 0.95));
    }
    // To the column in the middle.
    let top = |far: f32, y: f32| add(add(at, scale(away, far)), [0.0, y, 0.0]);
    beam(out, top(0.3, 1.52), top(RING - LOOP * 0.55, 0.86), 0.07, 0.14, METAL);
    beam(out, top(RING - 0.24, LOOP + 0.1), top(RING + 0.24, LOOP + 0.1), 0.2, 0.18, HOPPER);
}

/// The column in the middle with its winding, and pipes to the ring.
fn core(out: &mut Vec<f32>, world: &World, cell: Cell, on: bool) {
    let at = middle(cell);
    let complete = TUBE.iter().any(|(x, z)| world.get_block(cell[0] + x, cell[1], cell[2] + z) == VESSEL);
    let high = if complete { 7 } else { 3 };
    for i in 0..high {
        let y = -0.36 + i as f32 * 0.29;
        let turn = Bend { middle: add(at, [0.0, y, 0.0]), axes: FLAT, radius: 0.27, thick: 0.15, sides: 8 };
        turn.draw(out, [0.0, FULL_TURN], 12, |_, _| if i % 2 == 1 && on { (COPPER_LIVE, SHINES * 0.7) } else { (CABLE, 0.95) });
    }
    let top = if complete { 2.1 } else { 0.94 };
    let mut p = Piece::new(out, cell, 0);
    p.part([0.1, 0.0, 0.1], [0.9, 0.08, 0.9], DARK);
    p.part([0.24, 0.05, 0.24], [0.76, top, 0.76], DARK);
    p.part([0.14, top, 0.14], [0.86, top + 0.1, 0.86], METAL);
    p.shape([0.42, top + 0.1, 0.42], [0.58, top + 0.2, 0.58], if on { PLASMA } else { GLOW }, 0.0, SHINES);
    if complete {
        for i in 0..4 {
            let (s, c) = sin_cos(angle(i * 4 + 1));
            let spot = |far: f32| add(at, [c * far, -0.3, s * far]);
            beam(out, spot(0.3), spot(RING - THICK * 0.8), 0.09, 0.18, METAL);
        }
    }
}

/// A short straight piece of tube on two feet.
fn loose_vessel(out: &mut Vec<f32>, cell: Cell) {
    let mut p = Piece::new(out, cell, 0);
    for (a, b) in [(0.42, 0.2), (0.32, 0.34), (0.2, 0.42)] {
        p.part([0.04, 0.5 - a, 0.5 - b], [0.96, 0.5 + a, 0.5 + b], METAL);
    }
    for x in [0.0, 0.92] {
        for (a, b) in [(0.47, 0.24), (0.36, 0.38), (0.24, 0.47)] {
            p.part([x, 0.5 - a, 0.5 - b], [x + 0.08, 0.5 + a, 0.5 + b], HOPPER);
        }
        p.part([x, 0.0, 0.2], [x + 0.08, 0.2, 0.8], DARK);
    }
    p.part([0.3, 0.9, 0.36], [0.7, 0.935, 0.64], DARK);
}

fn loose_coil(out: &mut Vec<f32>, cell: Cell) {
    let axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let case = Bend { middle: middle(cell), axes, radius: 0.36, thick: 0.13, sides: 8 };
    case.draw(out, [0.0, FULL_TURN], 18, |i, _| (if i % 6 == 0 { HOPPER } else { textures::SHIRT }, 0.95));
    for side in [-0.1, 0.1] {
        Bend { middle: add(case.middle, [0.0, 0.0, side]), axes, radius: 0.39, thick: 0.06, sides: 5 }.draw(out, [0.0, FULL_TURN], 18, |_, _| (CABLE, 0.95));
    }
}

/// A white tank with frost on its neck and a motor beside it.
fn cooler(p: &mut Piece) {
    p.part([0.03, 0.0, 0.03], [0.97, 0.1, 0.97], DARK);
    for (a, b) in [(0.36, 0.2), (0.3, 0.3), (0.2, 0.36)] {
        p.part([0.42 - a, 0.1, 0.5 - b], [0.42 + a, 1.1, 0.5 + b], SNOW);
        p.part([0.42 - a - 0.015, 0.3, 0.5 - b - 0.015], [0.42 + a + 0.015, 0.36, 0.5 + b + 0.015], textures::SHIRT);
        p.part([0.42 - a - 0.015, 0.86, 0.5 - b - 0.015], [0.42 + a + 0.015, 0.92, 0.5 + b + 0.015], textures::SHIRT);
    }
    p.part([0.24, 1.1, 0.32], [0.6, 1.2, 0.68], METAL);
    p.part([0.34, 1.2, 0.42], [0.5, 1.36, 0.58], SNOW);
    p.part([0.8, 0.1, 0.24], [0.96, 0.6, 0.76], HOPPER);
    for i in 0..4 {
        let y = 0.16 + i as f32 * 0.1;
        p.part([0.95, y, 0.28], [0.98, y + 0.05, 0.72], DARK);
    }
}

/// A box that shoots waves into the ring through a bundle of pipes.
fn heater(p: &mut Piece) {
    p.part([0.04, 0.0, 0.04], [0.96, 0.1, 0.96], DARK);
    p.part([0.08, 0.1, 0.1], [0.92, 0.7, 0.9], textures::SHIRT + 2);
    p.part([0.05, 0.7, 0.07], [0.95, 0.78, 0.93], METAL);
    for i in 0..5 {
        let x = 0.14 + i as f32 * 0.155;
        p.part([x, 0.78, 0.2], [x + 0.1, 1.02, 0.8], COPPER_LIVE);
        p.part([x + 0.02, 0.2, 0.895], [x + 0.08, 0.58, 0.915], DARK);
    }
    p.part([0.1, 1.02, 0.4], [0.9, 1.08, 0.6], METAL);
    p.shape([0.44, 0.6, 0.9], [0.56, 0.66, 0.92], GLOW, 0.0, SHINES);
}

/// Three columns of glass and copper over a kettle.
fn still(p: &mut Piece) {
    p.part([0.04, 0.0, 0.04], [0.96, 0.12, 0.96], DARK);
    p.part([0.12, 0.12, 0.14], [0.88, 0.42, 0.86], CABLE);
    for (i, high) in [1.0, 1.3, 1.14].into_iter().enumerate() {
        let x = 0.16 + i as f32 * 0.25;
        p.part([x, 0.42, 0.4], [x + 0.18, high, 0.58], METAL);
        for k in 0..4 {
            let y = 0.5 + k as f32 * (high - 0.56) / 4.0;
            p.part([x - 0.02, y, 0.38], [x + 0.2, y + 0.04, 0.6], CABLE);
        }
        p.part([x + 0.05, high, 0.45], [x + 0.13, high + 0.08, 0.53], CABLE);
    }
    p.part([0.21, 1.1, 0.47], [0.79, 1.16, 0.51], CABLE);
    p.shape([0.4, 0.2, 0.855], [0.6, 0.36, 0.87], textures::SHIRT, 0.0, 1.6);
}

/// The panel of the ring: a sloping desk with three long sliders.
fn console(p: &mut Piece) {
    p.part([0.03, 0.0, 0.12], [0.97, 0.66, 0.88], textures::SHIRT + 4);
    p.part([0.0, 0.66, 0.06], [1.0, 0.72, 0.94], METAL);
    p.part([0.0, 0.72, 0.06], [1.0, 1.2, 0.28], HOPPER);
    p.shape([0.08, 0.8, 0.28], [0.92, 1.12, 0.295], PLASMA, 0.0, 1.5);
    p.part([0.3, 0.88, 0.295], [0.7, 1.04, 0.3], DARK);
    for i in 0..3 {
        let x = 0.2 + i as f32 * 0.26;
        p.part([x, 0.72, 0.4], [x + 0.06, 0.735, 0.86], DARK);
        p.part([x - 0.03, 0.72, 0.48 + i as f32 * 0.1], [x + 0.09, 0.8, 0.55 + i as f32 * 0.1], METAL);
    }
}

/// A flask with something clear in it.
fn drops(p: &mut Piece) {
    for (a, b) in [(0.26, 0.14), (0.2, 0.2), (0.14, 0.26)] {
        p.part([0.5 - a, 0.06, 0.5 - b], [0.5 + a, 0.46, 0.5 + b], SNOW);
        p.shape([0.5 - a - 0.01, 0.12, 0.5 - b - 0.01], [0.5 + a + 0.01, 0.36, 0.5 + b + 0.01], textures::SHIRT, 0.0, 1.4);
    }
    p.part([0.42, 0.46, 0.42], [0.58, 0.7, 0.58], SNOW);
    p.part([0.4, 0.7, 0.4], [0.6, 0.8, 0.6], DARK);
}
