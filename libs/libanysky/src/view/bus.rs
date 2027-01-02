//! The steam omnibus: a kettle in front, two decks behind it, open above. And
//! the yard it belongs to. Looks to +x like all that drives.

use super::buildings::{door, hall, lantern, stack, windows};
use super::shape::*;
use super::skin::*;
use crate::math::*;
use crate::rules::ships::PAINTS;

const RED: Paint = [0.44, 0.13, 0.10, 0.25];
const CREAM: Paint = [0.74, 0.68, 0.52, 0.05];
const WHEEL: [f32; 2] = [0.15, 0.17];
const AXLES: [(f32, usize); 2] = [(0.42, 0), (-0.36, 1)];

pub fn omnibus(how: Detail) -> Shape {
    let mut shape = Shape::new(how);
    let s = &mut shape;
    // Frame, kettle and chimney.
    s.paint(IRON).block([0.0, 0.15, 0.0], [1.22, 0.04, 0.24]);
    s.within(mul(&moved([0.44, 0.29, 0.0]), &turned(2, -PI / 2.0)), |s| {
        s.paint(IRON).post([0.0, -0.13, 0.0], 0.29, 0.098, 14);
        s.paint(BRASS).ring([0.0, -0.10, 0.0], 0.10, 0.010, 14).ring([0.0, 0.03, 0.0], 0.10, 0.010, 14).ring([0.0, 0.16, 0.0], 0.098, 0.014, 14).ball([0.0, 0.16, 0.0], [0.07, 0.02, 0.07], 10);
    });
    s.paint(IRON).tube([0.52, 0.37, 0.0], [0.52, 0.70, 0.0], 0.028, 0.034, 8).paint(COPPER).ring([0.52, 0.70, 0.0], 0.038, 0.012, 10);
    s.paint(BRASS).dome([0.40, 0.37, 0.0], [0.045, 0.06, 0.045], 8).ball([0.63, 0.33, 0.0], [0.03; 3], 8);
    s.paint([1.0, 0.86, 0.55, 2.4]).ball([0.655, 0.33, 0.0], [0.02; 3], 6);
    // Lower deck behind glass.
    s.paint(RED).block([-0.20, 0.19, 0.0], [0.84, 0.14, 0.34]);
    s.paint(WINDOW).block([-0.20, 0.33, 0.0], [0.80, 0.13, 0.31]);
    s.paint(BRASS).block([-0.20, 0.325, 0.0], [0.85, 0.012, 0.35]);
    for i in 0..7 {
        for z in [-0.165, 0.165] {
            s.paint(CREAM).block([-0.61 + i as f32 * 0.137, 0.33, z], [0.022, 0.14, 0.016]);
        }
    }
    s.paint(CREAM).block([-0.18, 0.465, 0.0], [0.92, 0.03, 0.37]);
    // Upper deck: a rail, benches, a roof of cloth on thin posts.
    s.paint(RED).block([-0.20, 0.495, 0.172], [0.86, 0.085, 0.014]).block([-0.20, 0.495, -0.172], [0.86, 0.085, 0.014]).block([0.225, 0.495, 0.0], [0.014, 0.085, 0.34]);
    s.paint(BRASS).block([-0.20, 0.58, 0.172], [0.87, 0.012, 0.02]).block([-0.20, 0.58, -0.172], [0.87, 0.012, 0.02]).block([0.225, 0.58, 0.0], [0.02, 0.012, 0.35]);
    for i in 0..4 {
        s.paint(WOOD).block([-0.50 + i as f32 * 0.19, 0.495, 0.0], [0.05, 0.055, 0.28]).block([-0.53 + i as f32 * 0.19, 0.55, 0.0], [0.012, 0.07, 0.28]);
    }
    for (x, z) in [(-0.60, -0.165), (-0.60, 0.165), (0.21, -0.165), (0.21, 0.165)] {
        s.paint(BRASS).post([x, 0.50, z], 0.36, 0.007, 5);
    }
    s.paint([0.60, 0.50, 0.33, 0.0]).of(CLOTH).taper([-0.195, 0.855, 0.0], [0.90, 0.045, 0.40], 0.86);
    // Its name on both sides, stairs at the back.
    s.paint(BRASS).of(BRUSHED).block([-0.20, 0.235, 0.0], [0.42, 0.055, 0.352]);
    s.paint(COAL).of(PLAIN);
    for i in 0..7 {
        s.block([-0.35 + i as f32 * 0.05, 0.25, 0.0], [0.026, 0.024, 0.358]);
    }
    for i in 0..5 {
        s.paint(IRON).block([-0.64 - i as f32 * 0.008, 0.20 + i as f32 * 0.058, -0.12 + i as f32 * 0.055], [0.07, 0.014, 0.07]);
    }
    s.paint(BRASS).tube([-0.68, 0.22, -0.15], [-0.70, 0.62, 0.14], 0.007, 0.007, 4);
    for (i, (x, z)) in [(-0.47f32, 0.07f32), (-0.28, -0.07), (0.10, 0.06)].into_iter().enumerate() {
        s.within(mul(&moved([x, 0.46, z]), &sized([0.78; 3])), |s| super::actors::person(s, 1 + i as u8 % 2, 71 + i as u32 * 13, 0.0));
    }
    shape
}

/// Free places on the upper deck, beside those who always ride along.
pub const SEATS: [V3; 5] = [[-0.09, 0.46, 0.07], [0.10, 0.46, -0.07], [-0.28, 0.46, 0.08], [-0.47, 0.46, -0.08], [-0.09, 0.46, -0.08]];

/// Its wheels.
pub fn moving(s: &mut Shape, roll: f32) {
    for (x, k) in AXLES {
        let r = WHEEL[k];
        for z in [-0.165, 0.165] {
            s.within(mul(&moved([x, r, z]), &turned(2, -roll / r)), |s| { s.paint(BRASS).wheel(r, 0.03, 10); });
        }
    }
}

/// The yard of the omnibus with a stop in front.
pub fn yard(s: &mut Shape) {
    hall(s, [-0.35, 0.1, -0.2], [2.0, 1.05, 1.25], BRICK, DARK_WOOD);
    s.paint(COPPER_ROOF).gable([-0.35, 1.15, -0.2], [2.2, 0.55, 1.5]);
    for x in [-0.85, 0.15] {
        s.paint(RED).block([x, 0.1, 0.43], [0.74, 0.86, 0.05]).paint(BRASS).block([x, 0.38, 0.46], [0.74, 0.03, 0.03]).block([x, 0.78, 0.46], [0.74, 0.03, 0.03]);
        s.paint(WINDOW).block([x - 0.17, 0.55, 0.45], [0.24, 0.17, 0.05]).block([x + 0.17, 0.55, 0.45], [0.24, 0.17, 0.05]);
    }
    windows(s, 3, [-1.36, 0.45, -0.2], 2, 0.5, [0.24, 0.34]);
    stack(s, [-1.05, 1.35, -0.45], 0.6, 0.08, BRICK);
    super::council::clock(s, 0, [-0.35, 1.32, 0.56], 0.16);
    // Where one waits: roof, bench and a sign.
    for z in [-0.55, 0.45] {
        s.paint(IRON).post([1.30, 0.1, z], 0.95, 0.025, 6);
    }
    s.paint(COPPER).block([1.10, 1.05, -0.05], [0.72, 0.03, 1.25]);
    s.paint(WOOD).block([1.12, 0.28, -0.05], [0.2, 0.03, 0.8]).block([1.12, 0.1, -0.35], [0.16, 0.18, 0.04]).block([1.12, 0.1, 0.25], [0.16, 0.18, 0.04]);
    s.paint(IRON).post([1.32, 0.1, 0.78], 1.15, 0.022, 6);
    s.paint(BRASS).tube([1.32, 1.3, 0.76], [1.32, 1.3, 0.80], 0.17, 0.17, 14).paint(CREAM).tube([1.32, 1.3, 0.755], [1.32, 1.3, 0.805], 0.135, 0.135, 14);
    s.paint(RED).block([1.32, 1.275, 0.78], [0.2, 0.05, 0.056]);
    door(s, 0, [0.62, 0.1, 0.43]);
    lantern(s, [1.3, 0.1, -0.82]);
}

/// The hull of an airship in the colour its owner chose. The first four are
/// also those of the traders.
pub(super) const HULLS: [Paint; PAINTS as usize] = [
    HULL_SKIN, [0.50, 0.33, 0.25, 0.8], [0.42, 0.46, 0.44, 0.8], [0.56, 0.44, 0.27, 0.8],
    [0.46, 0.15, 0.12, 0.7], [0.14, 0.27, 0.33, 0.7], [0.17, 0.33, 0.22, 0.7], [0.15, 0.14, 0.16, 0.75],
];

/// The sign on a round shield, about 1 wide, towards +z. 1 to 7.
pub(super) fn crest(s: &mut Shape, n: u32) {
    s.paint(BRASS).tube([0.0, 0.0, -0.05], [0.0, 0.0, 0.0], 0.56, 0.56, 24);
    s.paint(COAL).of(PLAIN).tube([0.0; 3], [0.0, 0.0, 0.015], 0.48, 0.48, 24);
    s.paint([0.95, 0.76, 0.36, 1.1]).of(PLAIN);
    let bar = |s: &mut Shape, a: [f32; 2], b: [f32; 2], w: f32| {
        let (d, m) = ([b[0] - a[0], b[1] - a[1]], [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]);
        let long = sqrt(d[0] * d[0] + d[1] * d[1]);
        s.within(mul(&moved([m[0], m[1], 0.0]), &turned(2, atan2(d[1], d[0]))), |s| { s.block([0.0, -w / 2.0, 0.025], [long, w, 0.03]); });
    };
    match n {
        1 => {
            // A gear.
            s.tube([0.0, 0.0, 0.0], [0.0, 0.0, 0.04], 0.24, 0.24, 16);
            for k in 0..8 {
                s.within(turned(2, k as f32 * PI / 4.0), |s| { s.block([0.0, 0.2, 0.02], [0.13, 0.16, 0.04]); });
            }
            s.paint(COAL).of(PLAIN).tube([0.0, 0.0, 0.03], [0.0, 0.0, 0.05], 0.11, 0.11, 12);
        }
        2 => {
            // A star with five points.
            let at = |k: i32| { let a = PI / 2.0 + k as f32 * TAU / 5.0; [cos(a) * 0.38, sin(a) * 0.38] };
            for k in 0..5 {
                bar(s, at(k), at(k + 2), 0.07);
            }
        }
        3 => {
            // Lightning.
            bar(s, [0.12, 0.36], [-0.13, 0.02], 0.10);
            bar(s, [-0.16, 0.05], [0.16, 0.05], 0.09);
            bar(s, [0.13, 0.03], [-0.10, -0.36], 0.10);
        }
        4 => {
            // An anchor.
            bar(s, [0.0, 0.26], [0.0, -0.32], 0.07);
            bar(s, [-0.16, 0.14], [0.16, 0.14], 0.06);
            for k in 0..8 {
                let at = |k: i32| { let a = PI * (1.12 + k as f32 * 0.095); [cos(a) * 0.29, sin(a) * 0.29 - 0.03] };
                bar(s, at(k), at(k + 1), 0.065);
            }
            s.tube([0.0, 0.31, 0.0], [0.0, 0.0 + 0.31, 0.04], 0.07, 0.07, 10);
        }
        5 => {
            // The sun.
            s.tube([0.0; 3], [0.0, 0.0, 0.04], 0.17, 0.17, 16);
            for k in 0..12 {
                let a = k as f32 * TAU / 12.0;
                bar(s, [cos(a) * 0.23, sin(a) * 0.23], [cos(a) * 0.38, sin(a) * 0.38], 0.05);
            }
        }
        6 => {
            // A pair of wings.
            for x in [-1.0, 1.0] {
                for k in 0..4 {
                    let k = k as f32;
                    bar(s, [x * 0.05, -0.12 + k * 0.05], [x * (0.38 - 0.03 * k), 0.02 + k * 0.10], 0.06);
                }
            }
            bar(s, [0.0, 0.20], [0.0, -0.26], 0.09);
        }
        _ => {
            // An eye, as LOTSE has.
            for y in [-1.0, 1.0] {
                for k in 0..6 {
                    let at = |k: i32| { let x = k as f32 / 3.0 - 1.0; [x * 0.38, y * 0.20 * (1.0 - x * x)] };
                    bar(s, at(k), at(k + 1), 0.05);
                }
            }
            s.paint(GREEN_LIGHT).tube([0.0; 3], [0.0, 0.0, 0.045], 0.11, 0.11, 12);
        }
    }
}
