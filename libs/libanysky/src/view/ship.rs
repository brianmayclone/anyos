//! The airship: a hull of old copper sheets with signs running over it, a
//! ship of iron on ropes below. Looks to +x. `airship` is built once,
//! `propellers` turn.

use alloc::vec::Vec;

use super::bus::{crest, HULLS};
use super::shape::*;
use super::skin::*;
use crate::math::*;
use crate::rules::ships::{Class, Ship};

/// Half the length of the hull, its radius and its height above the keel.
const LONG: f32 = 3.3;
const WIDE: f32 = 1.02;
const HIGH: f32 = 2.15;

/// Radius of the hull at this place, blunt in front, slender behind.
fn girth(x: f32) -> f32 {
    let k = x / LONG;
    let k = if k > 0.0 { k * k * k.abs() } else { k * k };
    WIDE * sqrt((1.0 - k).max(0.0))
}
/// A place on the hull, `a` from the top around to the side of +z.
fn on(x: f32, a: f32, more: f32) -> V3 {
    let r = girth(x) + more;
    [x, HIGH + cos(a) * r, sin(a) * r]
}
/// A cable through these places.
pub fn cable(s: &mut Shape, way: &[V3], r: f32, sides: usize) {
    for w in way.windows(2) {
        s.tube(w[0], w[1], r, r, sides);
    }
}
/// A cable that hangs between two places.
pub fn slack(s: &mut Shape, a: V3, b: V3, deep: f32, r: f32) {
    let way: Vec<V3> = (0..=8).map(|i| {
        let k = i as f32 / 8.0;
        let p = mix3(a, b, k);
        [p[0], p[1] - 4.0 * k * (1.0 - k) * deep, p[2]]
    }).collect();
    cable(s, &way, r, 4);
}
/// A dial on both sides at this distance from the middle.
fn clock(s: &mut Shape, x: f32, y: f32, z: f32, r: f32) {
    for side in [0.0, PI] {
        s.within(mul(&moved([x, y, 0.0]), &turned(1, side)), |s| {
            s.paint(BRASS).tube([0.0, 0.0, z - 0.12], [0.0, 0.0, z + 0.05], r * 1.08, r * 1.14, 12);
            s.paint([0.86, 0.82, 0.68, 2.3]).tube([0.0, 0.0, z + 0.05], [0.0, 0.0, z + 0.056], r * 0.92, r * 0.92, 12);
            s.paint(COAL).of(PLAIN);
            for k in 0..12 {
                s.within(turned(2, k as f32 * TAU / 12.0), |s| { s.block([0.0, r * 0.70, z + 0.058], [r * 0.06, r * 0.16, 0.006]); });
            }
            for (a, l) in [(0.5, 0.45), (-2.2, 0.66)] {
                s.within(turned(2, a), |s| { s.block([0.0, 0.0, z + 0.062], [r * 0.07, r * l, 0.006]); });
            }
        });
    }
}

/// What ships are fitted with, from bit 8 of their look on. 1 has winches, 2
/// instruments, 0 is the plain ship of the traders.
const COURIER: u32 = 3;
const FREIGHTER: u32 = 4;
const LINER: u32 = 5;
const CREAM: Paint = [0.74, 0.68, 0.52, 0.05];
const OX_RED: Paint = [0.42, 0.13, 0.10, 0.2];

/// The courier is smaller and more slender than all others.
fn build(look: u32) -> V3 {
    if look >> 8 == COURIER { [0.84, 0.72, 0.72] } else { [1.0; 3] }
}
/// Where its smoke rises.
pub fn vent(look: u32) -> V3 {
    let k = build(look);
    [-0.25 * k[0], 0.88 * k[1], 0.0]
}

/// How this ship looks, as one number for `airship`.
pub fn look(s: &Ship) -> u32 {
    let gear = match s.class { Class::Crane => 1, Class::Scout => 2, Class::Courier => COURIER, Class::Freighter => FREIGHTER, Class::Liner => LINER, Class::Ferry => 0 };
    u32::from(s.paint % 8) | u32::from(s.crest % 8) << 4 | gear << 8
}

/// Winches and arms below the keel, on both sides of the ship.
fn winches(s: &mut Shape) {
    for x in [-1.75f32, 1.95] {
        s.paint(IRON).block([x, 0.86, 0.0], [0.16, 0.14, 2.5]);
        for z in [-1.0, 1.0] {
            s.paint(IRON).of(BRUSHED).tube([x, 0.92, 1.2 * z], [x, 1.55, 0.75 * z], 0.03, 0.03, 6);
            s.paint(BRASS).tube([x - 0.12, 0.80, 1.05 * z], [x + 0.12, 0.80, 1.05 * z], 0.13, 0.13, 12);
            s.paint(COAL).tube([x - 0.09, 0.80, 1.05 * z], [x + 0.09, 0.80, 1.05 * z], 0.145, 0.145, 10);
            s.paint([0.95, 0.70, 0.25, 2.2]).ball([x, 0.98, 1.27 * z], [0.04; 3], 6);
        }
    }
}
/// What measures the sky: a dish, a mast with cups and coils that listen.
fn instruments(s: &mut Shape) {
    s.within(mul(&moved([0.68, HIGH + girth(0.68), 0.0]), &turned(2, -0.55)), |s| {
        s.paint(IRON).post([0.0, -0.1, 0.0], 0.42, 0.045, 8);
        s.paint(COPPER).of(BRUSHED).lathe([0.0, 0.32, 0.0], &[[0.0, 0.05], [0.04, 0.24], [0.14, 0.42], [0.22, 0.50], [0.24, 0.50], [0.15, 0.40], [0.06, 0.22], [0.03, 0.0]], 16, true);
        s.paint(BRASS).post([0.0, 0.34, 0.0], 0.42, 0.014, 6);
        s.paint(GREEN_LIGHT).ball([0.0, 0.78, 0.0], [0.045; 3], 8);
    });
    s.paint(BRASS).tube([3.70, HIGH, 0.0], [4.75, HIGH + 0.10, 0.0], 0.030, 0.012, 6);
    for k in 0..3 {
        s.paint(COPPER).within(mul(&moved([3.95 + k as f32 * 0.25, HIGH + 0.02 + k as f32 * 0.025, 0.0]), &turned(2, -PI / 2.0)), |s| { s.ring([0.0; 3], 0.15 - k as f32 * 0.03, 0.016, 12); });
    }
    s.paint(GREEN_LIGHT).ball([4.78, HIGH + 0.10, 0.0], [0.04; 3], 6);
    for x in [-1.0f32, 0.15, 1.2] {
        s.within(moved([x, 0.86, 0.0]), |s| {
            s.paint(GREEN_TUBE).post([0.0, -0.05, 0.42], 0.20, 0.06, 8).post([0.0, -0.05, -0.42], 0.20, 0.06, 8);
            s.paint(BRASS).ring([0.0, -0.04, 0.42], 0.065, 0.014, 8).ring([0.0, -0.04, -0.42], 0.065, 0.014, 8);
        });
    }
}
/// Wings of cloth like those of a swift, and a lance at the bow.
fn wings(s: &mut Shape) {
    for z in [-1.0f32, 1.0] {
        let root = [[0.95, 2.05, 0.90 * z], [-0.75, 2.05, 0.94 * z]];
        let tips = [[0.62, 2.16, 1.75 * z], [-0.15, 2.28, 2.45 * z], [-1.25, 2.34, 2.95 * z], [-1.02, 2.20, 2.20 * z], [-0.98, 2.11, 1.55 * z]];
        let edge = [root[0], tips[0], tips[1], tips[2], tips[3], tips[4], root[1]];
        s.paint([0.62, 0.48, 0.26, 0.0]).of(CLOTH);
        let hub = [0.0, 2.06, 0.94 * z];
        for w in edge.windows(2) {
            s.tri([hub, w[0], w[1]], [[0.0, -z, 0.0]; 3]);
            s.tri([hub, w[1], w[0]], [[0.0, z, 0.0]; 3]);
        }
        s.paint(COPPER);
        cable(s, &edge[..4], 0.038, 6);
        cable(s, &edge[3..], 0.016, 5);
        for p in &tips {
            s.tube(hub, *p, 0.024, 0.012, 5);
        }
        s.paint(BRASS).ball(hub, [0.09; 3], 8).ball(tips[2], [0.05; 3], 6);
        s.paint(IRON).of(BRUSHED).tube([0.2, 1.25, 0.55 * z], [0.15, 2.17, 1.70 * z], 0.016, 0.016, 5);
    }
    // Bands that tell from afar who comes.
    s.within(mul(&moved([0.0, HIGH, 0.0]), &turned(2, -PI / 2.0)), |s| {
        for x in [2.15f32, 2.45] {
            s.paint(OX_RED).of(HULL).lathe([0.0; 3], &[[x - 0.09, girth(x - 0.09) + 0.006], [x + 0.09, girth(x + 0.09) + 0.006]], 20, false);
        }
    });
    s.paint(BRASS).tube([3.70, HIGH, 0.0], [4.55, HIGH, 0.0], 0.045, 0.006, 8);
    s.within(mul(&moved([3.82, HIGH, 0.0]), &turned(2, -PI / 2.0)), |s| { s.ring([0.0; 3], 0.11, 0.022, 12); });
}

/// Tanks along the hull that lift more, and racks full of boxes and barrels.
fn freight(s: &mut Shape) {
    for z in [-1.0f32, 1.0] {
        s.within(mul(&moved([0.35, 1.36, 0.98 * z]), &turned(2, -PI / 2.0)), |s| {
            s.paint(BOILER).lathe([0.0; 3], &[[-1.45, 0.0], [-1.38, 0.14], [-1.20, 0.25], [1.20, 0.25], [1.38, 0.14], [1.45, 0.0]], 16, true);
            for x in [-1.1f32, -0.37, 0.37, 1.1] {
                s.paint(BRASS).lathe([0.0; 3], &[[x - 0.04, 0.25], [x - 0.04, 0.272], [x + 0.04, 0.272], [x + 0.04, 0.25]], 16, false).rivets([0.0, x, 0.0], 0.274, 0.020, 16);
            }
        });
        s.paint(IRON);
        for x in [-0.55, 0.35, 1.25] {
            s.tube([x, 1.10, 0.36 * z], [x, 1.28, 0.78 * z], 0.030, 0.030, 6);
        }
        // The rack, on rods from the keel.
        s.paint(IRON).block([0.05, 0.235, 0.66 * z], [2.30, 0.045, 0.50]);
        s.paint(WOOD).block([0.05, 0.28, 0.66 * z], [2.26, 0.020, 0.47]);
        for x in [-1.05, -0.32, 0.42, 1.15] {
            s.paint(IRON).of(BRUSHED).tube([x, 0.25, 0.89 * z], [x, 1.08, 0.38 * z], 0.016, 0.016, 5).tube([x, 0.25, 0.42 * z], [x, 0.36, 0.30 * z], 0.022, 0.022, 5);
        }
        s.paint(BRASS);
        cable(s, &[[-1.08, 0.38, 0.90 * z], [1.18, 0.38, 0.90 * z]], 0.010, 5);
        for i in 0..5 {
            let x = -0.86 + i as f32 * 0.455;
            let h = hash(i + if z > 0.0 { 3 } else { 19 });
            if h % 3 == 0 {
                for (k, side) in [(-0.095, 0.57), (0.095, 0.57), (0.0, 0.75)] {
                    s.paint(WOOD).lathe([x + k, 0.30, side * z], &[[0.0, 0.0], [0.0, 0.075], [0.12, 0.090], [0.24, 0.075], [0.24, 0.0]], 12, false);
                    s.paint(BRASS).ring([x + k, 0.36, side * z], 0.086, 0.008, 12).ring([x + k, 0.48, side * z], 0.086, 0.008, 12);
                }
            } else {
                let high = 0.20 + 0.06 * unit(hash(h));
                s.paint(if h % 3 == 1 { WOOD } else { DARK_WOOD }).block([x, 0.30, 0.66 * z], [0.33, high, 0.34]);
                s.paint(IRON).of(BRUSHED).block([x - 0.10, 0.30, 0.66 * z], [0.025, high + 0.006, 0.350]).block([x + 0.10, 0.30, 0.66 * z], [0.025, high + 0.006, 0.350]);
                if h % 2 == 0 {
                    s.paint(WOOD).block([x + 0.02, 0.30 + high, 0.64 * z], [0.21, 0.14, 0.22]).paint(BRASS).block([x + 0.02, 0.36 + high, 0.64 * z], [0.216, 0.018, 0.226]);
                }
            }
        }
    }
}

/// Two decks of cabins instead of engines, and boats at the sides.
fn saloon(s: &mut Shape) {
    let deck = |s: &mut Shape, x0: f32, x1: f32, y: f32, wide: f32| {
        let (mid, long) = ((x0 + x1) / 2.0, x1 - x0);
        s.paint(CREAM).block([mid, y, 0.0], [long, 0.24, wide]);
        s.paint(OX_RED).block([mid, y, 0.0], [long + 0.012, 0.055, wide + 0.012]);
        s.paint(COPPER).block([mid, y + 0.24, 0.0], [long + 0.10, 0.025, wide + 0.10]);
        let count = (long / 0.165) as usize;
        for i in 0..count {
            let x = x0 + (i as f32 + 0.5) * long / count as f32;
            s.paint(BRASS).block([x, y + 0.075, 0.0], [0.115, 0.135, wide + 0.016]);
            s.paint(WINDOW).block([x, y + 0.088, 0.0], [0.088, 0.108, wide + 0.024]);
        }
        // A round end with windows looks ahead.
        s.paint(WINDOW).block([x1, y + 0.088, 0.0], [0.020, 0.108, wide * 0.72]).paint(BRASS).block([x1 + 0.004, y + 0.085, 0.0], [0.020, 0.114, 0.018]);
    };
    deck(s, -1.18, 1.20, 0.42, 0.50);
    deck(s, 0.02, 1.02, 0.685, 0.38);
    // The sun deck behind: rail, benches, a cloth against the sun.
    for z in [-0.25f32, 0.25] {
        s.paint(BRASS);
        cable(s, &[[-1.18, 0.79, z], [-0.02, 0.79, z]], 0.008, 5);
        for i in 0..7 {
            s.post([-1.16 + i as f32 * 0.185, 0.685, z], 0.105, 0.006, 4);
        }
        for i in 0..3 {
            s.paint(WOOD).block([-1.00 + i as f32 * 0.24, 0.685, z * 0.55], [0.15, 0.05, 0.10]);
        }
    }
    s.paint(OX_RED).of(CLOTH).taper([-0.80, 0.93, 0.0], [0.72, 0.030, 0.46], 0.86);
    for (x, z) in [(-1.12, -0.19), (-1.12, 0.19), (-0.48, -0.19), (-0.48, 0.19)] {
        s.paint(BRASS).post([x, 0.685, z], 0.25, 0.008, 5);
    }
    s.paint(IRON).of(BRUSHED).lathe([-0.25, 0.68, 0.0], &[[0.0, 0.11], [0.04, 0.085], [0.15, 0.080], [0.18, 0.10], [0.20, 0.10], [0.20, 0.06]], 12, false);
    for z in [-1.0f32, 1.0] {
        for x in [-0.95f32, -0.05, 0.85] {
            s.within(moved([x, 0.66, 0.60 * z]), |s| {
                s.within(sized([1.0, 0.55, 0.50]), |s| { s.paint(WOOD).cap([0.0; 3], [0.33, 0.20, 0.20], 14, 4, -1.0, 0.0); });
                s.paint(CREAM).of(CLOTH).within(sized([1.0, 0.25, 0.50]), |s| { s.cap([0.0; 3], [0.32, 0.20, 0.19], 14, 3, 0.0, 1.0); });
                s.paint(COAL).tube([-0.22, 0.02, 0.0], [-0.22, 0.44, -0.20 * z], 0.007, 0.007, 4).tube([0.22, 0.02, 0.0], [0.22, 0.44, -0.20 * z], 0.007, 0.007, 4);
            });
        }
        // Lights along the keel.
        for i in 0..9 {
            s.paint(LAMP).ball([-1.95 + i as f32 * 0.46, 1.00, 0.41 * z], [0.024; 3], 6);
        }
    }
}
/// Ropes to a building below the ship, or empty hooks.
pub fn ropes(s: &mut Shape, size: Option<[i32; 2]>) {
    for x in [-1.75f32, 1.95] {
        for z in [-1.0f32, 1.0] {
            let from = [x, 0.70, 1.05 * z];
            let to = size.map_or([x, 0.0, 1.05 * z], |[w, h]| [x.signum() * w as f32 * 0.46, HUNG + 0.12, z * h as f32 * 0.46]);
            s.paint(COAL).tube(from, to, 0.012, 0.012, 4).paint(STEEL).ball(to, [0.05, 0.07, 0.05], 6);
        }
    }
}
/// The floor of what a crane ship carries lies so deep below it.
pub const HUNG: f32 = -3.2;

pub fn airship(look: u32, how: Detail) -> Shape {
    let mut shape = Shape::new(how);
    let s = &mut shape;
    let hull: Paint = HULLS[look as usize % HULLS.len()];
    let lying = mul(&moved([0.0, HIGH, 0.0]), &turned(2, -PI / 2.0));
    s.within(lying, |s| {
        let skin: Vec<[f32; 2]> = (0..=24).map(|i| { let x = -cos(i as f32 / 24.0 * PI) * LONG * 0.985; [x, girth(x)] }).collect();
        s.paint(hull).of(HULL).lathe([0.0; 3], &skin, 20, true);
        // Ribs with heads on both edges.
        for x in [-2.45f32, -1.75, -0.95, -0.1, 0.8, 1.75] {
            let (a, b) = (girth(x - 0.07), girth(x + 0.07));
            s.paint(COPPER).lathe([0.0; 3], &[[x - 0.07, a], [x - 0.07, a + 0.035], [x + 0.07, b + 0.035], [x + 0.07, b]], 20, false);
            s.paint(BRASS).rivets([0.0, x - 0.045, 0.0], a + 0.037, 0.024, 36).rivets([0.0, x + 0.045, 0.0], b + 0.037, 0.024, 36);
        }
        // Bow and stern of beaten copper.
        s.paint(COPPER).of(BRUSHED).lathe([0.0; 3], &[[2.92, girth(2.92) + 0.01], [2.92, girth(2.92) + 0.07], [3.0, girth(2.92) + 0.07], [3.05, 0.46], [3.30, 0.34], [3.52, 0.14], [3.58, 0.10], [3.70, 0.09], [3.74, 0.0]], 16, false);
        s.paint(BRASS).rivets([0.0, 2.96, 0.0], girth(2.92) + 0.07, 0.03, 24);
        s.paint(COPPER).of(BRUSHED).lathe([0.0; 3], &[[-3.95, 0.0], [-3.86, 0.10], [-3.45, 0.30], [-3.06, girth(-3.0) + 0.05], [-2.96, girth(-2.96) + 0.05], [-2.96, girth(-2.96)]], 16, true);
    });
    // Rails from bow to stern, strong ones at the sides.
    for k in 0..16 {
        let a = k as f32 * TAU / 16.0;
        let strong = k % 8 == 4;
        let way: Vec<V3> = (0..=16).map(|i| on(mix(-2.95, 2.92, i as f32 / 16.0), a, if strong { 0.03 } else { 0.0 })).collect();
        s.paint(if strong { COPPER } else { BRASS });
        cable(s, &way, if strong { 0.05 } else { 0.012 }, if strong { 6 } else { 3 });
    }
    // Little towers on its back, with flags.
    for (x, k) in [(1.25f32, 1.0f32), (0.1, 0.85), (-1.45, 0.8)] {
        s.within(mul(&moved([x, HIGH + girth(x) - 0.03, 0.0]), &sized([k; 3])), |s| {
            s.paint(COPPER).lathe([0.0; 3], &[[0.0, 0.30], [0.05, 0.30], [0.08, 0.24], [0.10, 0.20]], 10, false);
            s.paint([0.45, 1.0, 0.6, 2.75]).post([0.0, 0.10, 0.0], 0.17, 0.155, 10);
            s.paint(IRON).of(BRUSHED);
            for i in 0..8 {
                let a = i as f32 * TAU / 8.0;
                s.post([cos(a) * 0.17, 0.10, sin(a) * 0.17], 0.18, 0.012, 4);
            }
            s.paint(COPPER).lathe([0.0, 0.27, 0.0], &[[0.0, 0.25], [0.03, 0.25], [0.09, 0.16], [0.13, 0.10], [0.20, 0.07], [0.24, 0.05], [0.26, 0.015], [0.72, 0.008]], 10, false);
            s.paint(BRASS).ball([0.0, 0.55, 0.0], [0.03; 3], 6);
            let wave = |i: usize| [-0.012 - i as f32 * 0.075, 0.95 - i as f32 * 0.012, 0.03 * sin(i as f32 * 1.7)];
            s.paint([0.62, 0.48, 0.26, 0.0]).of(CLOTH);
            for i in 0..5 {
                let (p, q, h) = (wave(i), wave(i + 1), 0.09);
                let (a, b) = (h * (1.0 - i as f32 * 0.12), h * (1.0 - (i + 1) as f32 * 0.12));
                let c = [[p[0], p[1] - a, p[2]], [q[0], q[1] - b, q[2]], [q[0], q[1] + b, q[2]], [p[0], p[1] + a, p[2]]];
                s.quad(c).quad([c[1], c[0], c[3], c[2]]);
            }
        });
    }
    if look >> 4 & 7 > 0 {
        for side in [0.0, PI] {
            // Flat on the hull, which leans back above its middle.
            s.within(mul(&turned(1, side), &mul(&moved([if side == 0.0 { 1.28 } else { -1.28 }, HIGH + 0.10, girth(1.28) - 0.005]), &mul(&turned(0, -0.10), &sized([0.86; 3])))), |s| crest(s, look >> 4 & 7));
        }
    }
    match look >> 8 {
        1 => winches(s),
        2 => instruments(s),
        COURIER => wings(s),
        FREIGHTER => freight(s),
        LINER => saloon(s),
        _ => {}
    }
    clock(s, -0.55, HIGH + 0.18, girth(-0.55) - 0.02, 0.21);
    // Fins like those of a fish.
    for k in 0..4 {
        s.within(mul(&moved([0.0, HIGH, 0.0]), &turned(0, k as f32 * PI / 2.0 + PI / 4.0)), |s| {
            let (a, b) = ([-1.95, 0.62, 0.0], [-3.0, 0.16, 0.0]);
            let way = [a, [-2.55, 1.02, 0.0], [-3.15, 1.30, 0.0], [-3.72, 1.36, 0.0], [-3.45, 0.92, 0.0], [-3.42, 0.55, 0.0], b];
            s.paint(IRON).of(HULL);
            for i in 1..6 {
                let (p, q) = (way[i], way[i + 1]);
                s.tri([a, q, p], [[0.0, 0.0, 1.0]; 3]);
                s.tri([a, p, q], [[0.0, 0.0, -1.0]; 3]);
            }
            s.paint(COPPER);
            cable(s, &way, 0.028, 5);
            for i in 2..5 {
                s.tube([-2.4, 0.5, 0.0], way[i], 0.018, 0.010, 4);
            }
        });
    }
    // The keel below the hull.
    s.paint(IRON).block([-0.1, 1.05, 0.0], [4.3, 0.10, 0.72]);
    s.paint(COPPER).block([-0.1, 1.13, 0.0], [4.4, 0.05, 0.80]).block([-0.1, 1.02, 0.0], [4.34, 0.035, 0.78]);
    for i in 0..15 {
        let x = -2.15 + i as f32 * 0.294;
        for z in [-0.395, 0.395] {
            s.paint(BRASS).ball([x, 1.10, z], [0.018; 3], 5);
        }
    }
    s.paint(IRON).of(BRUSHED);
    for (x, u) in [(-1.7f32, -1.2f32), (-0.7, -0.6), (0.4, 0.4), (1.4, 1.1)] {
        for z in [-1.0, 1.0] {
            s.tube([x, 1.05, 0.30 * z], [u, 0.42, 0.24 * z], 0.028, 0.028, 6);
        }
    }
    s.paint(DARK_WOOD).of(PLAIN);
    for (x, u) in [(-2.1f32, -1.35f32), (-1.3, -1.0), (0.9, 0.8), (2.0, 1.35)] {
        for z in [-1.0, 1.0] {
            s.tube([x, 1.08, 0.36 * z], [u, 0.42, 0.29 * z], 0.008, 0.008, 3);
            s.tube([x + 0.25, 1.08, 0.36 * z], [u, 0.42, 0.29 * z], 0.008, 0.008, 3);
        }
    }
    // Cables full of light.
    s.paint(GREEN_LIGHT);
    for z in [-1.0, 1.0] {
        let around = |x0: f32, x1: f32, a0: f32, a1: f32| -> Vec<V3> { (0..=10).map(|i| { let k = i as f32 / 10.0; on(mix(x0, x1, k), z * mix(a0, a1, k * k), 0.03) }).collect() };
        cable(s, &around(1.45, 2.2, 1.75, 2.75), 0.016, 5);
        cable(s, &around(2.75, 1.9, 1.35, 2.9), 0.016, 5);
        cable(s, &around(-2.6, -1.9, 1.6, 2.6), 0.013, 5);
        slack(s, [-0.9, 1.03, 0.30 * z], [0.1, 1.03, 0.30 * z], 0.16, 0.012);
        slack(s, [0.1, 1.03, 0.30 * z], [0.95, 1.03, 0.30 * z], 0.12, 0.012);
    }
    // The ship below: hull, deck house, engines.
    s.within(mul(&moved([0.05, 0.22, 0.0]), &sized([1.0, 0.72, 0.86])), |s| {
        s.within(turned(2, -PI / 2.0), |s| {
            s.paint(IRON).lathe([0.0; 3], &[[-1.62, 0.0], [-1.58, 0.16], [-1.40, 0.28], [-0.9, 0.36], [0.0, 0.38], [0.9, 0.36], [1.32, 0.30], [1.5, 0.27]], 14, true);
            s.paint(BRASS);
            for x in [-1.2f32, -0.6, 0.0, 0.6, 1.15] {
                let r = 0.385 - x * x * 0.045;
                s.lathe([0.0; 3], &[[x - 0.03, r], [x - 0.03, r + 0.02], [x + 0.03, r + 0.02], [x + 0.03, r]], 14, false);
            }
            // Its eye.
            s.lathe([0.0; 3], &[[1.42, 0.31], [1.56, 0.31], [1.60, 0.24], [1.56, 0.20]], 14, false).rivets([0.0, 1.57, 0.0], 0.275, 0.03, 12);
            s.paint(GREEN_LIGHT).cap([0.0, 1.52, 0.0], [0.20, 0.10, 0.20], 12, 3, 0.0, 1.0);
        });
    });
    s.paint(COPPER).block([0.0, 0.36, 0.0], [2.75, 0.045, 0.66]);
    s.paint(WOOD).block([0.0, 0.40, 0.0], [2.65, 0.02, 0.60]);
    for z in [-0.32, 0.32] {
        s.paint(BRASS);
        cable(s, &[[-1.35, 0.55, z], [1.35, 0.55, z]], 0.010, 5);
        for i in 0..14 {
            s.post([-1.35 + i as f32 * 0.2077, 0.40, z], 0.15, 0.007, 4);
        }
        for i in 0..7 {
            let x = -0.95 + i as f32 * 0.30;
            s.within(moved([x, 0.24, z.signum() * 0.315]), |s| {
                s.paint(BRASS).tube([0.0, 0.0, -0.02], [0.0, 0.0, 0.02], 0.06, 0.06, 10);
                s.paint(if i < 4 { WINDOW } else { [0.35, 1.0, 0.55, 2.95] }).tube([0.0, 0.0, -0.026], [0.0, 0.0, 0.026], 0.042, 0.042, 10);
            });
        }
    }
    if look >> 8 != LINER {
        engines(s);
    }
    // The lamp that hangs in front.
    s.paint(IRON).of(BRUSHED).lathe([1.55, 0.80, 0.0], &[[0.0, 0.17], [0.02, 0.17], [0.10, 0.06], [0.16, 0.03], [0.24, 0.02]], 12, false);
    s.paint(GREEN_LIGHT).ball([1.55, 0.80, 0.0], [0.07, 0.05, 0.07], 8);
    if build(look) == [1.0; 3] {
        return shape;
    }
    let mut small = Shape::new(how);
    small.within(sized(build(look)), |s| s.append(&shape));
    small
}

/// Deck house, funnel and kettles on the deck.
fn engines(s: &mut Shape) {
    s.paint(IRON).block([-0.72, 0.42, 0.0], [0.72, 0.30, 0.42]);
    s.paint(COPPER).block([-0.72, 0.72, 0.0], [0.82, 0.03, 0.50]);
    s.paint(IRON).block([-0.80, 0.75, 0.0], [0.44, 0.20, 0.34]);
    s.paint(COPPER).block([-0.80, 0.95, 0.0], [0.54, 0.03, 0.42]);
    for (x, y, d) in [(-0.93, 0.50, 0.44), (-0.72, 0.50, 0.44), (-0.51, 0.50, 0.44), (-0.90, 0.80, 0.36), (-0.70, 0.80, 0.36)] {
        s.paint(BRASS).block([x, y - 0.015, 0.0], [0.135, 0.15, d - 0.005]);
        s.paint(WINDOW).block([x, y, 0.0], [0.10, 0.12, d + 0.005]);
    }
    s.paint(IRON).of(BRUSHED).lathe([-0.25, 0.42, 0.0], &[[0.0, 0.11], [0.06, 0.09], [0.36, 0.075], [0.40, 0.10], [0.44, 0.10], [0.44, 0.06]], 10, false);
    s.paint(BRASS).lathe([0.95, 0.42, 0.0], &[[0.0, 0.17], [0.05, 0.17], [0.08, 0.13], [0.20, 0.15], [0.28, 0.12], [0.33, 0.05], [0.38, 0.05], [0.42, 0.02], [0.52, 0.0]], 12, true);
    s.paint(COPPER).within(mul(&moved([0.35, 0.56, 0.0]), &turned(2, -PI / 2.0)), |s| { s.lathe([0.0; 3], &[[-0.34, 0.0], [-0.30, 0.13], [0.30, 0.13], [0.34, 0.0]], 12, false); });
    s.paint(BRASS).tube([0.12, 0.56, 0.0], [0.12, 0.86, 0.0], 0.03, 0.03, 6).tube([0.55, 0.62, 0.0], [0.55, 0.80, 0.16], 0.03, 0.03, 6);
    s.paint(BRASS).ball([0.35, 0.95, 0.0], [0.13, 0.15, 0.13], 10);
    s.paint(GREEN_TUBE).post([0.35, 0.76, 0.0], 0.06, 0.07, 8);
}

/// The screws at its stern and sides.
pub fn propellers(s: &mut Shape, look: u32, t: f32) {
    s.within(sized(build(look)), |s| screws(s, t));
}
fn screws(s: &mut Shape, t: f32) {
    let screw = |s: &mut Shape, r: f32| {
        s.paint(BRASS).ball([0.0; 3], [r * 0.22, r * 0.15, r * 0.15], 8);
        for k in 0..4 {
            s.within(turned(0, k as f32 * PI / 2.0), |s| { s.within(mul(&moved([0.0, r * 0.1, 0.0]), &turned(1, 0.6)), |s| { s.paint(BRASS).taper([0.0, 0.0, 0.0], [0.018, r * 0.9, r * 0.24], 1.7); }); });
        }
    };
    s.within(mul(&moved([-1.72, 0.22, 0.0]), &turned(0, t * 8.0)), |s| screw(s, 0.30));
    for z in [-1.0, 1.0] {
        s.paint(IRON).of(BRUSHED).tube([-1.35, 0.92, 0.0], [-1.35, 0.92, 0.62 * z], 0.03, 0.03, 6);
        s.paint(COPPER).tube([-1.60, 0.92, 0.66 * z], [-1.18, 0.92, 0.66 * z], 0.06, 0.09, 8);
        s.within(mul(&moved([-1.66, 0.92, 0.66 * z]), &turned(0, t * 9.0 * z)), |s| screw(s, 0.28));
    }
}
