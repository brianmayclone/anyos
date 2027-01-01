//! Vessels of glass in a frame of riveted straps, filled with something that
//! shines: the tank for algae, the condenser, tubes and flasks.

use alloc::vec::Vec;

use super::shape::*;
use super::ship::cable;
use super::skin::*;
use crate::math::*;

/// Cast iron with verdigris.
const OLD: Paint = [0.34, 0.41, 0.38, 0.65];
const RUST: Paint = [0.40, 0.29, 0.23, 0.55];
/// Clear glass. Behind 3 comes how much of what is behind it is covered.
pub const PANE: Paint = [0.80, 0.95, 0.88, 3.10];
pub const ALGAE: Paint = [0.30, 0.86, 0.14, 3.76];
pub const WATER: Paint = [0.22, 0.55, 0.72, 3.68];

/// Glass between two rings, held by straps. `full` from 0 to 1.
pub fn vessel(s: &mut Shape, at: V3, r: f32, high: f32, straps: usize, liquid: Paint, full: f32) {
    let m = moved(at);
    s.within(m, |s| {
        for y in [0.0, high] {
            // Two flanges on each other with bolts all around.
            s.paint(OLD).of(PATINA).lathe([0.0, y, 0.0], &[[-0.055 * r, r], [-0.055 * r, r * 1.13], [0.0, r * 1.13], [0.0, r * 1.10], [0.05 * r, r * 1.10], [0.05 * r, r * 0.97]], 14, false);
            s.paint(RUST).rivets([0.0, y + 0.06 * r, 0.0], r * 1.055, r * 0.05, 20);
        }
        s.paint(RUST).of(PATINA).lathe([0.0, high * 0.48, 0.0], &[[-0.05 * r, r], [-0.05 * r, r * 1.035], [0.05 * r, r * 1.035], [0.05 * r, r]], 16, false);
        for k in 0..straps {
            s.within(turned(1, k as f32 * TAU / straps as f32), |s| {
                s.paint(RUST).of(PATINA).block([r * 1.01, 0.0, 0.0], [r * 0.055, high, r * 0.11]);
                if s.fine {
                    s.paint(OLD);
                    let n = (high / (r * 0.2)) as usize;
                    for i in 0..n {
                        s.ball([r * 1.04, (i as f32 + 0.5) * high / n as f32, 0.0], [r * 0.018; 3], 5);
                    }
                }
            });
        }
        // First what is inside, then the glass around it.
        let top = high * full;
        s.paint(liquid).of(PLAIN).lathe([0.0; 3], &[[0.0, r * 0.93], [top, r * 0.93]], 16, false);
        s.paint([liquid[0] * 0.8 + 0.2, liquid[1] * 0.8 + 0.2, liquid[2] * 0.8 + 0.2, 3.70]).of(PLAIN).lathe([0.0; 3], &[[top, r * 0.93], [top + r * 0.02, r * 0.88], [top + r * 0.01, 0.0]], 16, false);
        s.paint(PANE).of(PLAIN).lathe([0.0; 3], &[[0.0, r * 0.985], [high, r * 0.985]], 16, false);
    });
}

/// Bubbles that rise in a vessel.
pub fn bubbles(s: &mut Shape, at: V3, r: f32, high: f32, t: f32, count: usize, paint: Paint) {
    for k in 0..count {
        let h = hash(k as u32 * 17 + 3);
        let way = fract(t * (0.22 + unit(h) * 0.2) + unit(hash(h)));
        // Most come from the middle, like in a pot.
        let a = unit(hash(h ^ 9)) * TAU + way * 1.5;
        let out = r * (0.06 + 0.5 * unit(hash(h ^ 5)) * unit(hash(h ^ 5))) * (0.6 + way);
        let size = 0.010 + 0.016 * unit(hash(h ^ 3));
        s.paint(paint).ball([at[0] + cos(a) * out, at[1] + way * high, at[2] + sin(a) * out], [size; 3], 4);
    }
}

/// A pipe with elbows and flanges at its ends.
pub(super) fn pipe(s: &mut Shape, way: &[V3], r: f32) {
    // Corners are rounded a little.
    let mut smooth: Vec<V3> = Vec::new();
    for (i, p) in way.iter().enumerate() {
        if i == 0 || i + 1 == way.len() {
            smooth.push(*p);
            continue;
        }
        let near = |q: V3| { let d = sub(q, *p); add(*p, scale(normalize(d), (r * 2.2).min(length(d) * 0.5))) };
        let (a, b) = (near(way[i - 1]), near(way[i + 1]));
        smooth.push(a);
        smooth.push(mix3(mix3(a, b, 0.5), *p, 0.45));
        smooth.push(b);
    }
    s.paint(COPPER);
    cable(s, &smooth, r, 8);
    for p in &smooth[1..smooth.len() - 1] {
        s.ball(*p, [r; 3], 8);
    }
    s.paint(BRASS);
    for (a, b) in [(way[0], way[1]), (way[way.len() - 1], way[way.len() - 2])] {
        let d = scale(normalize(sub(b, a)), r * 0.7);
        s.tube(a, add(a, d), r * 1.5, r * 1.5, 8);
    }
}

pub(super) fn dial(s: &mut Shape, at: V3, r: f32) {
    s.within(moved(at), |s| {
        s.paint(BRASS).tube([0.0, 0.0, -0.03], [0.0, 0.0, 0.02], r, r * 1.1, 10);
        s.paint([0.80, 0.75, 0.60, 1.10]).tube([0.0, 0.0, 0.02], [0.0, 0.0, 0.024], r * 0.88, r * 0.88, 10);
        s.paint(COAL).of(PLAIN).within(turned(2, 0.8), |s| { s.block([0.0, 0.0, 0.026], [r * 0.12, r * 0.7, 0.005]); });
    });
}

fn handwheel(s: &mut Shape, at: V3, r: f32) {
    s.within(moved(at), |s| { s.paint(RUST).wheel(r, r * 0.28, 5); });
}

pub const TANK: ([f32; 3], f32, f32) = ([0.0, 0.46, -0.08], 0.60, 1.05);

/// Where algae grow: one large vessel with lamps in it, pipes all around, a
/// gangway and a ladder.
pub fn algae(s: &mut Shape) {
    let (at, r, high) = TANK;
    let (x, z) = (at[0], at[2]);
    // The bowl below on four feet.
    s.paint(OLD).of(PATINA).lathe([x, 0.12, z], &[[0.0, 0.0], [0.02, r * 0.45], [0.10, r * 0.78], [0.22, r * 0.96], [0.32, r]], 16, true);
    for k in 0..4 {
        s.within(mul(&moved([x, 0.0, z]), &turned(1, PI / 4.0 + k as f32 * PI / 2.0)), |s| {
            s.paint(IRON).tube([r * 1.02, 0.10, 0.0], [r * 0.90, 0.42, 0.0], 0.05, 0.035, 6).block([r * 1.03, 0.10, 0.0], [0.14, 0.03, 0.14]);
        });
    }
    // Lamps on rods inside. They must stand before the liquid that covers them.
    for (a, y, long, light) in [(0.6f32, 0.42f32, 0.40f32, [0.75, 1.0, 0.35, 1.95]), (2.4, 0.16, 0.34, [1.0, 0.72, 0.25, 1.98]), (4.3, 0.30, 0.44, [0.60, 1.0, 0.40, 1.95])] {
        let p = [x + cos(a) * r * 0.58, at[1] + y, z + sin(a) * r * 0.58];
        s.paint(COPPER).tube([p[0], p[1] + long, p[2]], [p[0], at[1] + high, p[2]], 0.012, 0.012, 5);
        s.paint(BRASS).post([p[0], p[1] - 0.04, p[2]], 0.05, 0.035, 8).post([p[0], p[1] + long, p[2]], 0.06, 0.035, 8);
        s.paint(light).post(p, long, 0.026, 8);
    }
    vessel(s, at, r, high, 6, ALGAE, 0.80);
    // The dome with hatch, pipes and dials.
    let top = at[1] + high + 0.03;
    s.paint(OLD).of(PATINA).lathe([x, top, z], &[[0.0, r * 1.02], [0.06, r * 0.98], [0.18, r * 0.78], [0.26, r * 0.45], [0.29, r * 0.26], [0.29, 0.0]], 16, true);
    s.paint(COPPER).lathe([x, top + 0.26, z], &[[0.0, 0.17], [0.05, 0.17], [0.06, 0.12], [0.24, 0.115], [0.25, 0.145], [0.30, 0.145], [0.30, 0.09]], 12, false).paint(BRASS).rivets([x, top + 0.31, z], 0.145, 0.02, 10);
    s.within(mul(&moved([x + 0.26, top + 0.17, z + 0.18]), &turned(2, -0.55)), |s| {
        s.paint(OLD).of(PATINA).lathe([0.0; 3], &[[0.0, 0.12], [0.05, 0.12], [0.06, 0.10], [0.07, 0.0]], 12, false).paint(BRASS).rivets([0.0, 0.055, 0.0], 0.095, 0.016, 8);
    });
    pipe(s, &[[x - 0.28, top + 0.12, z + 0.10], [x - 0.28, top + 0.34, z + 0.10], [x - 0.74, top + 0.34, z + 0.10], [x - 0.74, 0.62, z + 0.10], [x - 0.74, 0.12, z + 0.10]], 0.050);
    pipe(s, &[[x + 0.20, top + 0.16, z - 0.25], [x + 0.20, top + 0.30, z - 0.25], [x + 0.72, top + 0.30, z - 0.25], [x + 0.72, 0.12, z - 0.25]], 0.036);
    pipe(s, &[[x - r * 0.72, 0.62, z + r * 0.76], [x - r * 0.95, 0.62, z + r * 1.05], [x - r * 0.95, 0.12, z + r * 1.05]], 0.058);
    pipe(s, &[[x + r * 0.72, 0.62, z + r * 0.76], [x + r * 0.95, 0.62, z + r * 1.05], [x + r * 0.95, 0.12, z + r * 1.05]], 0.058);
    pipe(s, &[[x - 0.14, 0.22, z + r * 0.72], [x - 0.14, 0.17, z + r * 1.15], [x - 0.14, 0.12, z + r * 1.2]], 0.045);
    pipe(s, &[[x + 0.12, 0.22, z + r * 0.72], [x + 0.12, 0.17, z + r * 1.15], [x + 0.12, 0.12, z + r * 1.2]], 0.045);
    dial(s, [x - 0.16, top + 0.22, z + 0.36], 0.075);
    s.paint(BRASS).post([x - 0.16, top + 0.10, z + 0.34], 0.06, 0.018, 6);
    for (dx, y, q) in [(0.72, 0.98, 0.060), (0.72, 0.80, 0.070)] {
        dial(s, [x + dx, y, z - 0.18], q);
    }
    handwheel(s, [x - r * 0.95, 0.40, z + r * 1.05 + 0.08], 0.062);
    handwheel(s, [x + r * 0.95, 0.40, z + r * 1.05 + 0.08], 0.062);
    // The gangway at its left side, the ladder at the right one.
    let deck = at[1] + high * 0.62;
    s.paint(IRON).block([x - 0.80, deck, z - 0.10], [0.30, 0.025, 1.05]);
    s.of(BRUSHED);
    for k in 0..4 {
        s.tube([x - 0.93, deck, z - 0.60 + k as f32 * 0.335], [x - 0.93, deck + 0.24, z - 0.60 + k as f32 * 0.335], 0.011, 0.011, 5);
    }
    for y in [0.13, 0.24] {
        s.tube([x - 0.93, deck + y, z - 0.60], [x - 0.93, deck + y, z + 0.405], 0.010, 0.010, 5);
    }
    for dz in [-0.45, 0.30] {
        cable(s, &[[x - 0.64, deck - 0.30, z + dz * 0.6], [x - 0.68, deck - 0.12, z + dz], [x - 0.86, deck, z + dz]], 0.016, 5);
        s.tube([x - 0.92, 0.10, z + dz], [x - 0.92, deck, z + dz], 0.018, 0.018, 5);
    }
    let (foot, head) = ([x + 0.90, 0.10, z + 0.12], [x + 0.70, top + 0.02, z + 0.12]);
    for dz in [-0.085, 0.085] {
        s.tube([foot[0], foot[1], foot[2] + dz], [head[0], head[1], head[2] + dz], 0.012, 0.012, 5);
    }
    for k in 1..12 {
        let p = mix3(foot, head, k as f32 / 12.0);
        s.tube([p[0], p[1], p[2] - 0.085], [p[0], p[1], p[2] + 0.085], 0.007, 0.007, 4);
    }
    // Small vessels in front, one with a coil above it.
    for (dx, dz, q, h, paint) in [(-0.80, 0.72, 0.085, 0.20, ALGAE), (-0.55, 0.84, 0.065, 0.16, ALGAE), (0.82, 0.74, 0.090, 0.22, ALGAE)] {
        flask(s, [x + dx, 0.12, z + dz], q, h, paint);
    }
    s.paint(COPPER);
    for k in 0..5 {
        s.ring([x - 0.80, 0.50 + k as f32 * 0.035, z + 0.72], 0.055, 0.014, 10);
    }
    s.tube([x - 0.80, 0.40, z + 0.72], [x - 0.80, 0.80, z + 0.72], 0.012, 0.012, 5);
}

/// A jar with a brass foot and lid.
pub fn flask(s: &mut Shape, at: V3, r: f32, high: f32, liquid: Paint) {
    s.paint(BRASS).lathe(at, &[[0.0, r * 1.25], [0.03, r * 1.25], [0.04, r * 1.05], [0.05, r]], 10, false);
    s.lathe([at[0], at[1] + high + 0.04, at[2]], &[[0.0, r], [0.0, r * 1.12], [0.03, r * 1.12], [0.06, r * 0.5], [0.08, r * 0.3], [0.08, 0.0]], 10, false);
    s.paint(liquid).of(PLAIN).lathe(at, &[[0.04, r * 0.90], [high * 0.75, r * 0.90], [high * 0.76, 0.0]], 10, false);
    s.paint(PANE).of(PLAIN).lathe(at, &[[0.04, r], [high + 0.04, r]], 10, false);
}

/// Water out of the clouds: a funnel of cloth above a vessel with a coil.
pub fn condenser(s: &mut Shape) {
    s.paint(OLD).of(PATINA).lathe([0.0, 0.10, 0.0], &[[0.0, 0.56], [0.05, 0.56], [0.08, 0.48], [0.14, 0.47]], 16, false);
    s.paint(COPPER);
    for k in 0..7 {
        s.ring([0.0, 0.32 + k as f32 * 0.075, 0.0], 0.24, 0.022, 14);
    }
    s.tube([0.24, 0.20, 0.0], [0.24, 0.95, 0.0], 0.020, 0.020, 6);
    vessel(s, [0.0, 0.26, 0.0], 0.45, 0.62, 6, WATER, 0.72);
    s.paint(OLD).of(PATINA).lathe([0.0, 0.91, 0.0], &[[0.0, 0.46], [0.05, 0.42], [0.13, 0.22], [0.16, 0.15], [0.28, 0.14]], 16, true);
    s.paint(IRON);
    for k in 0..3 {
        s.within(turned(1, k as f32 * TAU / 3.0 + 0.5), |s| { s.tube([0.85, 0.1, 0.0], [0.45, 1.75, 0.0], 0.04, 0.03, 5); });
    }
    for (y, r) in [(1.25, 0.62), (1.45, 0.72), (1.65, 0.82)] {
        s.paint(COPPER).ring([0.0, y, 0.0], r, 0.030, 20);
    }
    s.paint(CANVAS).tube([0.0, 1.0, 0.0], [0.0, 1.85, 0.0], 0.14, 0.9, 14);
    pipe(s, &[[0.40, 0.40, 0.25], [0.66, 0.40, 0.45], [0.66, 0.12, 0.45]], 0.050);
    handwheel(s, [0.53, 0.40, 0.44], 0.055);
    dial(s, [-0.30, 0.56, 0.44], 0.075);
    flask(s, [-0.70, 0.12, 0.62], 0.10, 0.22, WATER);
}
