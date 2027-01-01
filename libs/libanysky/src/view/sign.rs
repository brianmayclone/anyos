//! The name of the game as a machine: letters of brass and old copper with
//! tubes, gears, pipes and chimneys, and an airship that floats above them.
//! It hangs before the start screen and has a light of its own.

use alloc::vec::Vec;

use super::cast::*;
use super::gl::{Blend, Gl};
use super::models::Models;
use super::plates::Area;
use super::scene::Craft;
use super::shape::*;
use super::skin::*;
use super::sprites::Sprites;
use crate::math::*;

/// Left and lower border, width and height of all that belongs to it.
const LEFT: f32 = -0.12;
const LOW: f32 = -0.62;
pub const WIDE: f32 = 7.35;
pub const HIGH: f32 = 3.22;

/// So high above the world nothing throws a shadow on it.
const LIFT: f32 = 60.0;
const FAR: f32 = 17.0;

/// Where each letter begins.
const A: f32 = 0.0;
const N: f32 = 1.13;
const Y: f32 = 2.36;
const S: f32 = 3.52;
const K: f32 = 4.75;
const Y2: f32 = 5.95;

/// Tubes with a glowing number: middle, turned how far, half its length.
const TUBES: [(V3, f32, f32); 5] = [
    ([A + 0.80, 0.42, 0.06], 0.0, 0.19),
    ([N + 0.27, 0.46, 0.06], 0.0, 0.22),
    ([Y + 0.405, 0.56, 0.06], 0.36, 0.19),
    ([K + 0.27, 0.98, 0.06], 0.0, 0.23),
    ([Y2 + 0.405, 0.56, 0.06], 0.36, 0.19),
];
/// Gears: middle, radius, teeth, turns to the left or right and where it starts.
const GEARS: [(V3, f32, usize, f32, f32); 10] = [
    ([S + 0.72, 1.03, -0.02], 0.245, 16, 1.0, 0.0),
    ([S + 0.36, 0.53, -0.02], 0.285, 18, -1.0, 0.1),
    ([S + 1.05, 0.88, -0.14], 0.20, 14, -1.0, 0.0),
    ([S + 0.02, 0.86, -0.12], 0.17, 12, 1.0, 0.1),
    ([A + 1.02, 0.50, -0.10], 0.21, 14, 1.0, 0.0),
    ([A + 0.40, 0.30, 0.02], 0.115, 10, -1.0, 0.0),
    ([Y + 0.17, 0.36, -0.08], 0.19, 14, -1.0, 0.0),
    ([Y2 + 0.17, 0.36, -0.08], 0.19, 14, 1.0, 0.0),
    ([K + 0.90, 0.52, -0.08], 0.16, 12, 1.0, 0.2),
    ([N + 0.615, 0.52, -0.10], 0.15, 12, 1.0, 0.0),
];
/// The mouths of the chimneys.
const VENTS: [V3; 4] = [[A + 0.58, 1.27, 0.0], [N + 0.30, 1.34, 0.0], [S + 0.72, 1.86, 0.0], [Y2 + 0.98, 1.29, 0.0]];

fn serif(x0: f32, x1: f32, y: f32, up: bool) -> Bit {
    if up { slab(x0, y - 0.115, x1, y) } else { slab(x0, y, x1, y + 0.115) }
}

/// Strokes and windows of the letters.
fn letter(c: char) -> (Vec<Bit>, Vec<Window>) {
    match c {
        'a' => (
            Vec::from([
                bend(&[[0.21, 0.79, 0.115], [0.25, 0.89, 0.095], [0.42, 0.955, 0.085], [0.62, 0.915, 0.12], [0.77, 0.76, 0.165], [0.80, 0.55, 0.17]]),
                slab(0.63, 0.04, 0.97, 0.66),
                slab(0.63, 0.0, 1.06, 0.115),
                bend(&[[0.78, 0.60, 0.06], [0.56, 0.575, 0.085], [0.32, 0.50, 0.115], [0.175, 0.31, 0.15], [0.27, 0.14, 0.125], [0.48, 0.085, 0.085], [0.72, 0.17, 0.07]]),
            ]),
            Vec::from([Window([0.80, 0.24], [0.80, 0.60], 0.092)]),
        ),
        'n' => (
            Vec::from([
                slab(0.09, 0.0, 0.45, 1.0),
                serif(-0.02, 0.45, 1.0, true),
                serif(-0.01, 0.55, 0.0, false),
                bend(&[[0.34, 0.74, 0.07], [0.50, 0.89, 0.10], [0.70, 0.93, 0.105], [0.88, 0.83, 0.15], [0.95, 0.64, 0.18], [0.95, 0.50, 0.18]]),
                slab(0.77, 0.0, 1.13, 0.62),
                serif(0.67, 1.23, 0.0, false),
            ]),
            Vec::from([Window([0.27, 0.25], [0.27, 0.67], 0.092), Window([0.95, 0.28], [0.95, 0.58], 0.092)]),
        ),
        'y' => (
            Vec::from([
                plate(&[[0.10, 1.0], [0.46, 0.0], [0.70, 0.0], [0.52, 1.0]]),
                serif(-0.02, 0.60, 1.0, true),
                plate(&[[0.84, 1.0], [0.46, -0.10], [0.72, -0.10], [1.10, 1.0]]),
                serif(0.72, 1.20, 1.0, true),
                bend(&[[0.63, 0.06, 0.125], [0.55, -0.14, 0.115], [0.43, -0.29, 0.10], [0.28, -0.345, 0.09], [0.165, -0.29, 0.115]]),
            ]),
            Vec::from([Window([0.475, 0.38], [0.335, 0.74], 0.088)]),
        ),
        'S' => (
            Vec::from([
                bend(&[[1.00, 1.27, 0.07], [0.86, 1.42, 0.09], [0.62, 1.475, 0.105], [0.36, 1.40, 0.14], [0.22, 1.18, 0.165], [0.33, 0.95, 0.17], [0.60, 0.79, 0.175], [0.85, 0.60, 0.17], [0.94, 0.36, 0.165], [0.80, 0.14, 0.135], [0.54, 0.045, 0.105], [0.28, 0.085, 0.09], [0.12, 0.24, 0.07]]),
                plate(&[[0.92, 1.06], [1.06, 1.06], [1.06, 1.58], [0.94, 1.58]]),
                plate(&[[0.04, -0.04], [0.16, -0.04], [0.18, 0.46], [0.04, 0.46]]),
            ]),
            Vec::new(),
        ),
        _ => (
            Vec::from([
                slab(0.09, 0.0, 0.45, 1.56),
                serif(-0.03, 0.45, 1.56, true),
                serif(-0.01, 0.55, 0.0, false),
                plate(&[[0.40, 0.40], [0.52, 0.34], [1.04, 1.0], [0.84, 1.0]]),
                serif(0.66, 1.17, 1.0, true),
                plate(&[[0.50, 0.55], [0.84, 0.0], [1.16, 0.0], [0.72, 0.70]]),
                serif(0.72, 1.24, 0.0, false),
            ]),
            Vec::from([Window([0.27, 0.74], [0.27, 1.20], 0.092), Window([0.27, 0.27], [0.27, 0.44], 0.092)]),
        ),
    }
}

/// A pipe through these places with collars at both ends.
fn pipe(s: &mut Shape, way: &[V3], r: f32, paint: Paint) {
    s.paint(paint);
    for (i, w) in way.windows(2).enumerate() {
        s.tube(w[0], w[1], r, r, 8);
        if i > 0 {
            s.ball(w[0], [r * 1.02; 3], 8);
        }
    }
    s.paint(BRASS);
    for (a, b) in [(way[0], way[1]), (way[way.len() - 1], way[way.len() - 2])] {
        let d = normalize(sub(b, a));
        s.tube(sub(a, scale(d, 0.01)), add(a, scale(d, 0.045)), r * 1.45, r * 1.45, 10);
    }
}
/// Round corners between straight lines.
fn round(way: &[V3], r: f32) -> Vec<V3> {
    let mut out = Vec::from([way[0]]);
    for w in way.windows(3) {
        let (a, b) = (add(w[1], scale(normalize(sub(w[0], w[1])), r)), add(w[1], scale(normalize(sub(w[2], w[1])), r)));
        for i in 0..=5 {
            let t = i as f32 / 5.0;
            out.push(mix3(mix3(a, w[1], t), mix3(w[1], b, t), t));
        }
    }
    out.push(way[way.len() - 1]);
    out
}
fn gauge(s: &mut Shape, at: V3, r: f32) {
    s.within(moved(at), |s| {
        s.paint(BRASS).tube([0.0, 0.0, -0.03], [0.0, 0.0, 0.035], r * 1.05, r, 16);
        s.within(turned(0, PI / 2.0), |s| { s.ring([0.0, 0.035, 0.0], r * 0.93, r * 0.14, 16); });
        s.paint([0.74, 0.68, 0.53, 0.0]).of(PLAIN).tube([0.0, 0.0, 0.035], [0.0, 0.0, 0.039], r * 0.84, r * 0.84, 16);
        s.paint(COAL).of(PLAIN);
        for k in 0..9 {
            s.within(turned(2, PI * (0.75 - 1.5 * k as f32 / 8.0)), |s| { s.block([0.0, r * 0.56, 0.041], [r * 0.07, r * 0.20, 0.004]); });
        }
    });
}
/// A valve with a red wheel that looks to the front.
fn valve(s: &mut Shape, at: V3, r: f32) {
    s.within(moved(at), |s| {
        s.paint(BRASS).tube([0.0, 0.0, -0.10], [0.0, 0.0, 0.02], r * 0.28, r * 0.24, 8);
        s.paint([0.52, 0.13, 0.09, 0.45]).wheel(r, r * 0.24, 5);
    });
}
fn chimney(s: &mut Shape, mouth: V3, low: f32) {
    let h = mouth[1] - low;
    s.paint(COPPER).lathe([mouth[0], low, mouth[2]], &[[0.0, 0.085], [0.035, 0.085], [0.04, 0.052], [h * 0.70, 0.046]], 14, false);
    s.paint(BRASS).lathe([mouth[0], low, mouth[2]], &[[h * 0.66, 0.046], [h * 0.68, 0.070], [h * 0.76, 0.074], [h * 0.80, 0.056], [h * 0.92, 0.060], [h, 0.072], [h, 0.050], [h * 0.9, 0.044]], 14, false);
    s.paint(COAL).lathe([mouth[0], low, mouth[2]], &[[h * 0.92, 0.046], [h * 0.92, 0.0]], 14, false);
}

/// All that stands still.
fn body(how: Detail) -> Shape {
    let mut shape = Shape::new(how);
    let s = &mut shape;
    let mesh = if how.fine { 0.022 } else { 0.075 };
    let green: Paint = [0.235, 0.435, 0.365, 0.42];
    let black: Paint = [0.20, 0.185, 0.175, 0.72];
    for (c, x) in [('a', A), ('n', N), ('y', Y), ('S', S), ('k', K), ('y', Y2)] {
        let (bits, windows) = letter(c);
        let (panel, skin) = if c == 'S' { (black, PLATE) } else { (green, PATINA) };
        s.within(moved([x, 0.0, 0.0]), |s| Cast { bits: &bits, windows: &windows, panel, skin }.pour(s, mesh));
    }
    for (at, turn, half) in TUBES {
        s.within(mul(&moved(at), &turned(2, turn)), |s| {
            for side in [-1.0f32, 1.0] {
                s.within(if side > 0.0 { ONE } else { turned(2, PI) }, |s| {
                    s.paint(BRASS).lathe([0.0, half - 0.055, 0.0], &[[0.0, 0.074], [0.016, 0.080], [0.032, 0.074], [0.036, 0.056], [0.07, 0.050], [0.075, 0.026], [0.10, 0.024]], 14, false);
                });
            }
            s.paint([1.0, 0.62, 0.30, 3.12]).tube([0.0, 0.055 - half, 0.0], [0.0, half - 0.055, 0.0], 0.068, 0.068, 14);
        });
    }
    // Pipes in the windows without a tube, with a valve before them.
    for (x, lo, hi) in [(N + 0.95, 0.20, 0.66), (K + 0.27, 0.19, 0.52)] {
        pipe(s, &[[x, lo, 0.05], [x, hi, 0.05]], 0.034, COPPER);
        valve(s, [x, (lo + hi) / 2.0, 0.17], 0.088);
    }
    for (mouth, low) in VENTS.into_iter().zip([1.0, 0.98, 1.55, 0.98]) {
        chimney(s, mouth, low);
    }
    gauge(s, [A + 0.21, 0.79, FRONT], 0.088);
    gauge(s, [S + 0.235, 1.19, FRONT], 0.112);
    gauge(s, [K + 0.925, 0.84, FRONT], 0.058);
    for x in [Y, Y2] {
        s.paint(COPPER).tube([x + 0.165, -0.29, 0.1], [x + 0.165, -0.29, FRONT + 0.03], 0.07, 0.06, 12);
        s.paint(BRASS).ball([x + 0.165, -0.29, FRONT + 0.03], [0.036, 0.036, 0.03], 10);
        // A glowing pipe at its right side.
        let side = [[x + 0.99, 0.80, 0.0], [x + 1.14, 0.80, 0.0], [x + 0.90, 0.10, 0.0], [x + 0.70, 0.10, 0.0]];
        pipe(s, &round(&side, 0.08), 0.030, COPPER);
        let (a, b) = (mix3(side[1], side[2], 0.28), mix3(side[1], side[2], 0.72));
        s.paint(BRASS).tube(mix3(a, b, -0.09), a, 0.044, 0.044, 10).tube(b, mix3(b, a, -0.09), 0.044, 0.044, 10);
        s.paint([1.0, 0.50, 0.16, 1.80]).tube(a, b, 0.021, 0.021, 8);
        s.paint([1.0, 0.70, 0.40, 3.16]).tube(a, b, 0.040, 0.040, 10);
    }
    // Between the letters, below and above.
    pipe(s, &round(&[[A + 0.52, 0.02, 0.0], [A + 0.52, -0.16, 0.0], [N + 0.27, -0.16, 0.0], [N + 0.27, 0.0, 0.0]], 0.08), 0.040, COPPER);
    pipe(s, &round(&[[S + 0.62, -0.03, 0.0], [S + 0.62, -0.18, 0.0], [K + 0.27, -0.18, 0.0], [K + 0.27, 0.0, 0.0]], 0.08), 0.040, COPPER);
    pipe(s, &round(&[[K + 0.92, 0.98, 0.0], [K + 0.92, 1.16, 0.0], [Y2 + 0.28, 1.16, 0.0], [Y2 + 0.28, 0.98, 0.0]], 0.08), 0.040, COPPER);
    pipe(s, &round(&[[S + 0.10, 1.32, 0.0], [S - 0.08, 1.32, 0.0], [S - 0.08, 1.04, 0.0], [S + 0.12, 1.04, 0.0]], 0.07), 0.034, COPPER);
    s.paint([1.0, 0.50, 0.16, 1.80]).tube([S + 0.95, -0.18, 0.0], [S + 1.25, -0.18, 0.0], 0.044, 0.044, 10);
    s.paint(BRASS).tube([S + 0.90, -0.18, 0.0], [S + 0.95, -0.18, 0.0], 0.056, 0.056, 10).tube([S + 1.25, -0.18, 0.0], [S + 1.30, -0.18, 0.0], 0.056, 0.056, 10);
    // A pipe runs down the S as its spine.
    let spine = [[0.21, 1.02], [0.34, 0.925], [0.60, 0.80], [0.84, 0.62], [0.93, 0.38], [0.84, 0.19]].map(|p| [S + p[0], p[1], FRONT + 0.005]);
    pipe(s, &round(&spine, 0.06), 0.030, COPPER);
    valve(s, [S + 0.60, 0.80, FRONT + 0.10], 0.095);
    // The stand of a wheel on the n and one at the k.
    s.paint(BRASS).post([N + 0.78, 0.98, 0.0], 0.16, 0.024, 8);
    s.within(mul(&moved([N + 0.78, 1.16, 0.0]), &turned(0, PI / 2.0 - 0.35)), |s| { s.paint([0.52, 0.13, 0.09, 0.45]).wheel(0.10, 0.026, 6); });
    shape
}

/// The ways of the wire in a tube, for each number.
fn number(n: usize) -> &'static [P] {
    const ALL: [&[P]; 10] = [
        &[[0.0, 1.0], [0.75, 0.7], [0.75, -0.7], [0.0, -1.0], [-0.75, -0.7], [-0.75, 0.7], [0.0, 1.0]],
        &[[-0.45, 0.6], [0.1, 1.0], [0.1, -1.0]],
        &[[-0.7, 0.6], [-0.2, 1.0], [0.45, 0.9], [0.7, 0.45], [0.3, -0.1], [-0.7, -1.0], [0.75, -1.0]],
        &[[-0.7, 1.0], [0.7, 1.0], [0.0, 0.2], [0.6, -0.05], [0.7, -0.55], [0.2, -1.0], [-0.65, -0.8]],
        &[[0.35, -1.0], [0.35, 1.0], [-0.75, -0.35], [0.8, -0.35]],
        &[[0.65, 1.0], [-0.55, 1.0], [-0.65, 0.1], [0.2, 0.2], [0.7, -0.3], [0.4, -0.9], [-0.65, -0.95]],
        &[[0.5, 1.0], [-0.4, 0.4], [-0.7, -0.4], [-0.2, -1.0], [0.5, -0.85], [0.65, -0.3], [0.1, 0.05], [-0.6, -0.25]],
        &[[-0.7, 1.0], [0.75, 1.0], [-0.1, -1.0]],
        &[[0.0, 0.1], [0.6, 0.5], [0.3, 1.0], [-0.3, 1.0], [-0.6, 0.5], [0.0, 0.1], [0.7, -0.45], [0.3, -1.0], [-0.3, -1.0], [-0.7, -0.45], [0.0, 0.1]],
        &[[0.6, 0.25], [-0.1, -0.05], [-0.65, 0.3], [-0.5, 0.85], [0.2, 1.0], [0.7, 0.4], [0.4, -0.4], [-0.5, -1.0]],
    ];
    ALL[n % 10]
}
/// Brightness of a tube, that now and then is not quite steady.
fn flicker(i: usize, t: f32) -> f32 {
    let h = unit(hash2(i as i32, floor(t * 14.0) as i32, 5));
    let calm = unit(hash2(i as i32, floor(t * 0.7) as i32, 9)) < 0.86;
    if calm { 0.95 + 0.05 * h } else { 0.35 + 0.65 * h }
}

/// All that moves.
fn moving(s: &mut Shape, t: f32) {
    for (at, r, teeth, way, start) in GEARS {
        s.within(mul(&moved(at), &turned(2, start + way * t * 0.085 / r)), |s| {
            s.paint(if teeth % 4 == 0 { COPPER } else { BRASS }).of(BRUSHED).gear(r, 0.06, teeth);
        });
    }
    for (i, (at, turn, _)) in TUBES.into_iter().enumerate() {
        // Each number stands for some seconds.
        let n = hash2(i as i32, floor(t / 4.0 + i as f32 * 0.37) as i32, 3) as usize % 10;
        let light = flicker(i, t);
        s.within(mul(&moved(at), &turned(2, turn)), |s| {
            s.paint([1.0, 0.46 * light + 0.05, 0.13 * light + 0.03, 1.2 + 0.55 * light]);
            for w in number(n).windows(2) {
                let place = |p: P| [p[0] * 0.046, p[1] * 0.100, 0.0];
                s.tube(place(w[0]), place(w[1]), 0.0085, 0.0085, 5);
            }
        });
    }
    // Needles that tremble.
    for (i, (at, r)) in [([A + 0.21, 0.79], 0.088), ([S + 0.235, 1.19], 0.112), ([K + 0.925, 0.84], 0.058)].into_iter().enumerate() {
        let a = -0.5 + 0.7 * sin(t * 0.31 + i as f32 * 2.0) + 0.05 * sin(t * 9.0 + i as f32);
        s.within(mul(&moved([at[0], at[1], FRONT + 0.046]), &turned(2, a)), |s| {
            s.paint([0.60, 0.10, 0.06, 0.2]).block([0.0, -r * 0.15, 0.0], [r * 0.09, r * 0.80, 0.005]);
        });
    }
}

/// Programs and pictures it is drawn with.
pub(super) struct Tools {
    pub solid: u32,
    pub puff: u32,
    pub dots: u32,
    pub puffs_page: u32,
    pub plate_page: u32,
    pub shade_page: u32,
}

#[derive(Default)]
pub struct Sign {
    /// Built for the plain light or not, mesh, corners without and of glass.
    body: Option<(bool, u32, i32, i32)>,
    moving: Option<u32>,
    clouds: Option<u32>,
}

impl Sign {
    /// Into this area of a picture of this size.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw(&mut self, gl: &mut dyn Gl, by: &Tools, models: &mut Models, simple: bool, a: Area, size: [f32; 2], t: f32) {
        // Without a graphics card everything is a little more angular.
        let dot = if simple { 0.022 } else { 0.005 };
        let (simple_body, mesh, count, clear) = match self.body {
            Some(b) if b.0 == simple => b,
            old => {
                let mut s = body(Detail { fine: !simple, dot });
                if simple {
                    // Clear glass would hide the numbers there.
                    s.v = s.v.chunks_exact(3 * FLOATS).filter(|t| t[9] < 3.0).flatten().copied().collect();
                }
                let count = s.sort_glass();
                (simple, gl.mesh(old.map(|b| b.1), &s.v, false), count, s.count() - count)
            }
        };
        self.body = Some((simple_body, mesh, count, clear));

        // It sways a little, as if it hung on ropes.
        let mid = [LEFT + WIDE / 2.0, LIFT + LOW + HIGH / 2.0, 0.0];
        let (turn, tilt) = (0.13 * sin(t * 0.23), 0.045 + 0.03 * sin(t * 0.31));
        let eye = add(mid, [sin(turn) * FAR, sin(tilt) * FAR, cos(turn) * FAR]);
        // As large as the area allows, then to its place, before everything else.
        let k = (a.w / WIDE).min(a.h / HIGH);
        let fov = 2.0 * atan2(size[1] / k / 2.0, FAR);
        let mut place = ONE;
        (place[12], place[13]) = ((a.x + a.w / 2.0) / size[0] * 2.0 - 1.0, 1.0 - (a.y + a.h / 2.0) / size[1] * 2.0);
        (place[10], place[14]) = (0.01, -0.985);
        let view = mul(&place, &mul(&perspective(fov, size[0] / size[1], 8.0, 40.0), &look(eye, mid)));
        let face = { let f = normalize(sub(mid, eye)); let r = normalize(cross(f, [0.0, 1.0, 0.0])); (r, cross(r, f)) };
        let lifted = |p: V3| add(p, [0.0, LIFT, 0.0]);

        // A dark cloud behind it, so that it stands out from the town.
        let mut dark = Sprites::default();
        for i in 0..7 {
            dark.card(face, lifted([0.55 + i as f32 * 1.0, 0.55, -0.8]), [3.4, 2.9], super::letters::DOT, [0.0, 0.012, 0.016, 0.42]);
        }
        self.sprites(gl, by.dots, by.plate_page, Blend::Over, &view, &dark);

        let p = by.solid;
        gl.state(Blend::Off, true, true, true);
        gl.bind(0, by.shade_page);
        let dim = if simple { 0.42 } else { 1.0 };
        let still = [0.0, LIFT, 0.0, 1.0];
        for (name, value) in [
            ("uView", &view[..]), ("uEye", &eye), ("uPlace", &still), ("uTurn", &[1.0, 0.0]), ("uRise", &[0.0]), ("uShade", &[0.0]), ("uLie", &[0.0]), ("uDim", &[1.0]),
            ("uSun", &normalize([-0.42, 0.62, 0.66])), ("uSunColor", &scale([2.5, 1.95, 1.30], dim)), ("uNight", &[0.75]),
            ("uSky", &if simple { [0.50, 0.50, 0.52] } else { [0.27, 0.30, 0.31] }), ("uFog", &[0.150, 0.140, 0.125]), ("uTop", &[0.055, 0.085, 0.095]), ("uWet", &[0.0]),
            ("uFine", &[105.0 / k / FAR / 1.6]),
        ] {
            gl.set(p, name, value);
        }
        gl.draw(p, mesh, 0, count);
        let mut s = Shape::new(Detail { fine: false, dot });
        moving(&mut s, t);
        let id = gl.mesh(self.moving, &s.v, true);
        self.moving = Some(id);
        gl.draw(p, id, 0, s.count());

        // The airship, on its way around over the first letters.
        let ship = [1.55 + 0.10 * sin(t * 0.17), 1.47 + 0.05 * sin(t * 0.6), 0.0];
        let (turn, small) = (0.22 + 0.10 * sin(t * 0.21), 0.245);
        let (c, n) = (cos(turn) * small, -sin(turn) * small);
        let craft = models.craft(gl, Craft::Ship(0), if simple { 0.07 } else { 0.01 });
        gl.set(p, "uPlace", &[ship[0], ship[1] + LIFT, 0.0, small]);
        gl.set(p, "uTurn", &[c, n]);
        gl.draw(p, craft.id, 0, craft.count);
        gl.state(Blend::Over, true, false, true);
        gl.draw(p, craft.id, craft.count, craft.clear);
        gl.set(p, "uPlace", &still);
        gl.set(p, "uTurn", &[1.0, 0.0]);
        gl.draw(p, mesh, count, clear);

        let mut smoke = Sprites::default();
        for (i, v) in VENTS.into_iter().enumerate() {
            smoke.puffs(face, lifted(v), t * 0.8 + i as f32 * 1.7, false, 0.30, [0.80, 0.76, 0.70]);
        }
        self.sprites(gl, by.puff, by.puffs_page, Blend::Over, &view, &smoke);
        let mut shine = Sprites::default();
        for (i, (at, _, _)) in TUBES.into_iter().enumerate() {
            let light = flicker(i, t);
            shine.dot(face, lifted(add(at, [0.0, 0.0, 0.2])), 0.42, [1.0, 0.42, 0.10, 0.42 * light]);
            shine.dot(face, lifted(add(at, [0.0, 0.0, 0.2])), 1.05, [1.0, 0.34, 0.07, 0.20 * light]);
        }
        for at in [[Y + 1.02, 0.45, 0.1], [Y2 + 1.02, 0.45, 0.1], [S + 1.10, -0.18, 0.1]] {
            shine.dot(face, lifted(at), 0.60, [1.0, 0.42, 0.10, 0.34]);
        }
        self.sprites(gl, by.dots, by.plate_page, Blend::Glow, &view, &shine);
    }

    fn sprites(&mut self, gl: &mut dyn Gl, program: u32, page: u32, blend: Blend, view: &M4, s: &Sprites) {
        let id = gl.mesh(self.clouds, &s.0, true);
        self.clouds = Some(id);
        gl.bind(0, page);
        gl.set(program, "uView", view);
        gl.set(program, "uMask", &[0.0]);
        gl.state(blend, true, false, false);
        gl.draw(program, id, 0, s.count());
    }
}
