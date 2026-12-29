//! Two engines for the railway. The large one pulls long trains: a boiler
//! with verdigris, a glass dome full of gears in front, green lights and a
//! tender. The small one is a single stout car on four spoked wheels. Both
//! stand on rails at height 0 and look to +x.

use super::shape::*;
use super::ship::{cable, slack};
use super::skin::*;
use super::tractor::lamp;
use crate::math::*;

const GREEN_LAMP: Paint = [0.35, 1.0, 0.55, 1.95];
/// Boiler sheets, once black, now half green.
const OLD: Paint = [0.34, 0.40, 0.38, 0.75];
const LYING: f32 = -PI / 2.0;

/// Green glass over the works.
const GLASS: Paint = [0.35, 0.95, 0.60, 3.34];

fn chimney(s: &mut Shape, at: V3, h: f32, r: f32) {
    s.lathe(at, &[[0.0, r * 1.5], [h * 0.06, r * 1.5], [h * 0.1, r * 1.05], [h * 0.82, r], [h * 0.86, r * 1.3], [h * 0.97, r * 1.45], [h, r * 1.45], [h, r * 0.8]], 10, false);
}
fn hoop(s: &mut Shape, x: f32, r: f32, wide: f32) {
    s.paint(BRASS).lathe([0.0; 3], &[[x - wide, r], [x - wide, r + 0.010], [x + wide, r + 0.010], [x + wide, r]], 14, false);
    s.rivets([0.0, x, 0.0], r + 0.010, 0.012, 20);
}

/// Gears around a light, to be seen below a dome of glass.
fn works(s: &mut Shape, at: V3, r: f32) {
    s.within(moved(at), |s| {
        s.paint(IRON).post([0.0, -0.01, 0.0], 0.02, r * 1.15, 14);
        s.paint(GREEN_LIGHT).post([0.0, 0.0, 0.0], r * 0.75, r * 0.13, 8);
        for (a, h, q, n) in [(0.3f32, 0.30f32, 0.50f32, 10), (2.2, 0.18, 0.42, 9), (4.2, 0.42, 0.44, 9)] {
            s.within(mul(&moved([cos(a) * r * 0.5, h * r, sin(a) * r * 0.5]), &turned(0, PI / 2.0 + 0.25 * cos(a))), |s| { s.paint(BRASS).gear(r * q, r * 0.13, n); });
        }
        s.paint(BRASS).post([0.0, r * 0.75, 0.0], r * 0.12, r * 0.2, 8);
    });
}

/// Engine and tender as one piece, to look at.
pub fn large(fine: bool) -> Shape {
    let mut s = engine(fine);
    s.append(&tender(fine));
    s
}

pub fn tender(fine: bool) -> Shape {
    let mut shape = Shape { fine, ..Shape::default() };
    let s = &mut shape;
    s.paint(IRON).block([-1.55, 0.18, 0.0], [0.92, 0.08, 0.50]);
    s.paint(OLD).block([-1.55, 0.26, 0.0], [0.88, 0.36, 0.56]);
    s.paint(BRASS).block([-1.55, 0.60, 0.0], [0.91, 0.025, 0.59]).block([-1.55, 0.27, 0.0], [0.91, 0.02, 0.59]);
    s.paint(COAL);
    for i in 0..26 {
        let (a, b, c) = (unit(hash(i)), unit(hash(i + 100)), unit(hash(i + 200)));
        s.ball([-1.40 + a * 0.55 - 0.18, 0.62 + c * 0.05, (b - 0.5) * 0.44], [0.06 + c * 0.03, 0.05, 0.06], 5);
    }
    works(s, [-1.82, 0.63, 0.0], 0.12);
    s.paint(GLASS).cap([-1.82, 0.62, 0.0], [0.15, 0.17, 0.15], 12, 4, 0.0, 1.0);
    s.paint(COPPER).ring([-1.82, 0.63, 0.0], 0.155, 0.014, 14);
    for k in 0..4 {
        s.within(mul(&moved([-1.82, 0.62, 0.0]), &turned(1, k as f32 * PI / 4.0)), |s| {
            let way: alloc::vec::Vec<V3> = (0..=8).map(|i| { let a = i as f32 / 8.0 * PI; [cos(a) * 0.154, sin(a) * 0.174, 0.0] }).collect();
            cable(s, &way, 0.006, 4);
        });
    }
    s.paint(IRON).tube([-1.05, 0.22, 0.0], [-1.12, 0.22, 0.0], 0.02, 0.02, 5);
    shape
}

pub fn engine(fine: bool) -> Shape {
    let mut shape = Shape { fine, ..Shape::default() };
    let s = &mut shape;
    const Y: f32 = 0.60;
    const R: f32 = 0.235;
    s.within(mul(&moved([0.0, Y, 0.0]), &turned(2, LYING)), |s| {
        s.paint(OLD).of(PATINA).lathe([0.0; 3], &[[-0.70, 0.0], [-0.70, R + 0.02], [-0.20, R + 0.02], [-0.15, R], [0.62, R - 0.005]], 16, false);
        s.paint(IRON).lathe([0.0; 3], &[[0.62, R - 0.005], [0.62, R + 0.012], [1.08, R + 0.012], [1.08, R - 0.03]], 16, false);
        for x in [-0.45, -0.15, 0.12, 0.38, 0.64] {
            hoop(s, x, R + if x < -0.2 { 0.02 } else { 0.0 }, 0.014);
        }
        // The eye: a glass dome over gears with a lamp in the middle.
        s.paint(IRON).lathe([0.0; 3], &[[1.095, R], [1.095, 0.0]], 16, false);
        for k in 0..3 {
            s.within(turned(1, k as f32 * TAU / 3.0), |s| { s.paint(GREEN_LIGHT).post([0.17, 1.10, 0.0], 0.05, 0.022, 8); });
        }
        s.paint(COPPER).lathe([0.0; 3], &[[1.02, R + 0.012], [1.02, R + 0.035], [1.10, R + 0.035], [1.12, R + 0.01], [1.12, R - 0.02]], 16, false).paint(BRASS).rivets([0.0, 1.06, 0.0], R + 0.035, 0.016, 24);
        s.paint(GLASS).cap([0.0, 1.10, 0.0], [R - 0.01, 0.15, R - 0.01], 14, 4, 0.0, 0.82);
        s.paint(COPPER);
        for k in 0..6 {
            s.within(turned(1, k as f32 * TAU / 6.0), |s| {
                let at = |i: usize| { let a = i as f32 / 6.0 * 1.25; [cos(a) * (R - 0.005), 1.10 + sin(a) * 0.155, 0.0] };
                let way: alloc::vec::Vec<V3> = (0..=6).map(at).collect();
                cable(s, &way, 0.009, 5);
            });
        }
        s.lathe([0.0; 3], &[[1.22, 0.085], [1.24, 0.095], [1.30, 0.085], [1.30, 0.06]], 12, false);
        s.paint(GREEN_LAMP).cap([0.0, 1.28, 0.0], [0.065, 0.03, 0.065], 10, 2, 0.0, 1.0);
    });
    for (a, r, n) in [(0.9f32, 0.075f32, 11), (2.6, 0.060, 9), (4.4, 0.068, 10)] {
        s.within(mul(&moved([1.185, Y + cos(a) * 0.12, sin(a) * 0.12]), &turned(1, PI / 2.0)), |s| { s.paint(BRASS).gear(r, 0.02, n); });
    }
    // On its back: chimney, glass dome, steam dome, a bunch of pipes.
    s.paint(IRON);
    chimney(s, [0.84, Y + R - 0.02, 0.0], 0.34, 0.068);
    lamp(s, [1.0, Y + R + 0.13, 0.0], 0.055, GREEN_LAMP);
    s.paint(IRON).of(BRUSHED).block([0.98, Y + R, 0.0], [0.07, 0.09, 0.07]);
    s.paint(COPPER).lathe([0.40, Y + R - 0.05, 0.0], &[[0.0, 0.20], [0.08, 0.20], [0.085, 0.185], [0.10, 0.18]], 14, false).paint(BRASS).rivets([0.40, Y + R, 0.0], 0.20, 0.012, 18);
    works(s, [0.40, Y + R + 0.06, 0.0], 0.135);
    s.paint(GLASS).cap([0.40, Y + R + 0.05, 0.0], [0.17, 0.16, 0.17], 14, 4, 0.0, 1.0);
    s.paint(COPPER);
    for k in 0..5 {
        s.within(mul(&moved([0.40, Y + R + 0.05, 0.0]), &turned(1, k as f32 * TAU / 10.0)), |s| {
            let way: alloc::vec::Vec<V3> = (0..=10).map(|i| { let a = i as f32 / 10.0 * PI; [cos(a) * 0.174, sin(a) * 0.164, 0.0] }).collect();
            cable(s, &way, 0.007, 4);
        });
    }
    s.ring([0.40, Y + R + 0.12, 0.0], 0.157, 0.007, 14).paint(BRASS).post([0.40, Y + R + 0.20, 0.0], 0.05, 0.02, 8);
    s.paint(OLD).of(PATINA).lathe([0.10, Y + R - 0.04, 0.0], &[[0.0, 0.105], [0.03, 0.105], [0.035, 0.09], [0.15, 0.09], [0.19, 0.06], [0.21, 0.02], [0.25, 0.0]], 12, false);
    s.paint(BRASS).lathe([0.64, Y + R + 0.05, 0.0], &[[0.0, 0.050], [0.01, 0.045], [0.05, 0.028], [0.08, 0.012], [0.09, 0.0]], 10, false).tube([0.64, Y + R - 0.02, -0.055], [0.64, Y + R + 0.15, -0.055], 0.007, 0.007, 4).tube([0.64, Y + R - 0.02, 0.055], [0.64, Y + R + 0.15, 0.055], 0.007, 0.007, 4).tube([0.64, Y + R + 0.15, -0.055], [0.64, Y + R + 0.15, 0.055], 0.007, 0.007, 4);
    s.within(mul(&moved([-0.30, Y + R + 0.08, 0.0]), &turned(2, LYING)), |s| {
        s.paint(BOILER).lathe([0.0; 3], &[[-0.24, 0.0], [-0.22, 0.07], [-0.10, 0.075], [-0.10, 0.09], [-0.04, 0.09], [-0.04, 0.07], [0.08, 0.07], [0.08, 0.10], [0.16, 0.10], [0.20, 0.05], [0.22, 0.0]], 12, false);
    });
    s.paint(COPPER);
    for (x, z, h, r) in [(-0.44f32, 0.05f32, 0.36f32, 0.030f32), (-0.24, -0.06, 0.42, 0.036), (-0.14, 0.07, 0.34, 0.026), (-0.05, -0.06, 0.28, 0.022)] {
        chimney(s, [x, Y + R + 0.02, z], h, r);
    }
    for (x, z) in [(-0.02, 0.10), (0.03, 0.05), (-0.34, 0.10)] {
        s.paint(BRASS).post([x, Y + R - 0.01, z], 0.05, 0.026, 8).paint(GREEN_LIGHT).post([x, Y + R + 0.04, z], 0.12, 0.018, 8).paint(BRASS).post([x, Y + R + 0.16, z], 0.025, 0.026, 8);
    }
    // Sides: running board, pipes, tubes of light, cylinders.
    s.paint(IRON).block([0.12, 0.40, 0.0], [1.95, 0.03, 0.62]).block([0.10, 0.20, 0.0], [2.0, 0.12, 0.16]);
    for z in [-1.0f32, 1.0] {
        s.paint(BRASS).block([0.12, 0.425, 0.31 * z], [1.95, 0.012, 0.014]);
        s.paint(COPPER);
        cable(s, &[[1.0, 0.70, 0.235 * z], [0.55, 0.74, 0.225 * z], [0.20, 0.70, 0.245 * z], [-0.10, 0.66, 0.255 * z], [-0.60, 0.66, 0.265 * z]], 0.010, 6);
        cable(s, &[[0.60, 0.52, 0.245 * z], [0.44, 0.56, 0.245 * z], [0.10, 0.56, 0.245 * z], [0.02, 0.60, 0.25 * z], [-0.6, 0.60, 0.265 * z]], 0.012, 6);
        for y in [0.475, 0.335] {
            let (a, b) = (-0.20, 0.10);
            s.paint(GREEN_LIGHT).tube([a, y, 0.285 * z], [b, y, 0.285 * z], 0.026, 0.026, 8);
            s.paint(COPPER).tube([a - 0.09, y, 0.285 * z], [a, y, 0.285 * z], 0.034, 0.034, 8).tube([b, y, 0.285 * z], [b + 0.09, y, 0.285 * z], 0.034, 0.034, 8);
            s.paint(BRASS);
            for x in [a, -0.05, b] {
                s.tube([x - 0.01, y, 0.285 * z], [x + 0.01, y, 0.285 * z], 0.040, 0.040, 8);
            }
        }
        s.within(mul(&moved([0.70, 0.0, 0.32 * z]), &turned(2, LYING)), |s| {
            s.paint(OLD).of(PATINA).lathe([-0.215, 0.0, 0.0], &[[-0.17, 0.0], [-0.17, 0.095], [0.17, 0.095], [0.17, 0.0]], 12, false);
            s.lathe([-0.37, 0.0, 0.0], &[[-0.15, 0.0], [-0.15, 0.060], [0.15, 0.060], [0.15, 0.0]], 12, false);
            s.paint(BRASS).lathe([-0.215, 0.17, 0.0], &[[0.0, 0.105], [0.02, 0.105], [0.03, 0.06], [0.06, 0.03], [0.06, 0.0]], 12, false);
            s.lathe([-0.37, 0.15, 0.0], &[[0.0, 0.068], [0.02, 0.068], [0.04, 0.02], [0.08, 0.0]], 10, false);
        });
        s.paint(IRON).tube([0.76, 0.42, 0.28 * z], [0.74, 0.62, 0.20 * z], 0.055, 0.045, 8);
        s.paint(IRON).of(BRUSHED);
        for k in 0..2 {
            let d = k as f32 * 0.09;
            s.tube([0.98 + d, 0.42, 0.27 * z], [1.18 + d, 0.24, 0.27 * z], 0.010, 0.010, 4);
        }
        for k in 0..4 {
            let f = k as f32 / 4.0;
            s.block([1.05 + f * 0.17, 0.385 - f * 0.17, 0.27 * z], [0.10, 0.010, 0.09]);
        }
        lamp(s, [1.22, 0.37, 0.20 * z], 0.040, GREEN_LAMP);
        s.paint(IRON).of(BRUSHED).tube([1.30, 0.235, 0.20 * z], [1.42, 0.235, 0.20 * z], 0.024, 0.024, 8).tube([1.42, 0.235, 0.20 * z], [1.435, 0.235, 0.20 * z], 0.058, 0.058, 12);
    }
    // Beam and cow catcher.
    s.paint(BOILER).block([1.26, 0.19, 0.0], [0.09, 0.09, 0.62]);
    s.paint(BRASS);
    for i in 0..9 {
        s.ball([1.308, 0.265, -0.28 + i as f32 * 0.07], [0.010; 3], 5);
    }
    s.paint(IRON).of(BRUSHED);
    for i in 0..13 {
        let z = -0.30 + i as f32 * 0.05;
        s.tube([1.29, 0.19, z * 0.95], [1.46 - z.abs() * 0.35, 0.035, z * 0.98], 0.012, 0.014, 4);
    }
    s.tube([1.46, 0.035, 0.0], [1.355, 0.035, 0.30], 0.014, 0.014, 5).tube([1.46, 0.035, 0.0], [1.355, 0.035, -0.30], 0.014, 0.014, 5);
    // Cab.
    s.paint(OLD).block([-0.86, 0.38, 0.0], [0.36, 0.44, 0.60]);
    s.paint(SHEET_ROOF).within(moved([-0.86, 0.82, 0.0]), |s| {
        s.within(turned(1, PI / 2.0), |s| { s.within(turned(2, 0.0), |s| { s.gable([0.0; 3], [0.68, 0.10, 0.50]); }); });
    });
    for x in [-0.95, -0.80] {
        s.paint(BRASS).block([x, 0.58, 0.0], [0.115, 0.185, 0.612]);
        s.paint([0.55, 1.0, 0.65, 2.95]).block([x, 0.595, 0.0], [0.09, 0.155, 0.620]);
    }
    s.paint(BRASS).tube([-0.78, 0.48, -0.31], [-0.78, 0.48, 0.31], 0.04, 0.04, 10);
    shape
}

pub fn large_moving(s: &mut Shape, roll: f32) {
    engine_moving(s, roll);
    tender_moving(s, roll);
}

pub fn tender_moving(s: &mut Shape, roll: f32) {
    small_wheels(s, roll, &[(-1.28, 0.08), (-1.48, 0.08), (-1.68, 0.08), (-1.86, 0.08)]);
}
fn small_wheels(s: &mut Shape, roll: f32, list: &[(f32, f32)]) {
    for z in [-0.20, 0.20] {
        for &(x, r) in list {
            s.within(mul(&moved([x, r, z]), &turned(2, -roll / r)), |s| { s.paint(COPPER).of(BRUSHED).wheel(r, 0.035, 8); });
        }
    }
}

/// Wheels and rods of the large engine.
pub fn engine_moving(s: &mut Shape, roll: f32) {
    small_wheels(s, roll, &[(0.94, 0.10), (-0.80, 0.09)]);
    const R: f32 = 0.155;
    let turn = roll / R;
    for z in [-1.0f32, 1.0] {
        for i in 0..4 {
            s.within(mul(&moved([-0.42 + i as f32 * 0.325, R, 0.20 * z]), &turned(2, -turn)), |s| {
                s.paint(COPPER).of(BRUSHED).wheel(R, 0.045, 12);
                s.paint(IRON).of(BRUSHED).block([0.0, -R * 0.78, 0.0], [R * 0.9, R * 0.34, 0.03]);
            });
        }
        // Rods that join the wheels, half a turn apart on both sides.
        let a = -turn + if z > 0.0 { 0.0 } else { PI / 2.0 };
        let (dx, dy) = (cos(a) * 0.075, sin(a) * 0.075);
        s.paint(STEEL).tube([-0.42 + dx, R + dy, 0.245 * z], [0.555 + dx, R + dy, 0.245 * z], 0.014, 0.014, 5);
        let cross = 0.50 + dx * 0.9;
        s.tube([-0.095 + dx, R + dy, 0.27 * z], [cross, 0.215, 0.285 * z], 0.015, 0.012, 5).tube([cross, 0.215, 0.285 * z], [0.56, 0.215, 0.30 * z], 0.010, 0.010, 5);
        s.paint(BRASS);
        for i in 0..4 {
            s.ball([-0.42 + i as f32 * 0.325 + dx, R + dy, 0.25 * z], [0.022, 0.022, 0.018], 6);
        }
    }
}

pub fn small(fine: bool) -> Shape {
    let mut shape = Shape { fine, ..Shape::default() };
    let s = &mut shape;
    const TEAL: Paint = [0.24, 0.42, 0.38, 0.75];
    const Y: f32 = 0.56;
    // Frame and steps.
    s.paint(IRON).block([0.0, 0.20, 0.0], [1.25, 0.07, 0.34]);
    s.paint(BRASS).block([0.0, 0.27, 0.0], [1.32, 0.035, 0.56]).block([-0.05, 0.215, 0.0], [0.62, 0.025, 0.66]);
    // The barrel: dark inside, a roof of old copper over it.
    s.within(mul(&moved([0.0, Y, 0.0]), &turned(2, LYING)), |s| {
        s.paint(TEAL).of(HULL).lathe([0.0; 3], &[[-0.66, 0.0], [-0.66, 0.20], [-0.56, 0.25], [0.32, 0.25]], 14, true);
        s.paint(BRASS).lathe([0.0; 3], &[[-0.67, 0.18], [-0.70, 0.22], [-0.64, 0.255], [-0.58, 0.262], [-0.58, 0.25]], 14, false);
        // Teeth at its end.
        for k in 0..14 {
            s.within(turned(1, k as f32 * TAU / 14.0), |s| { s.paint(COPPER).of(BRUSHED).tube([0.225, -0.65, 0.0], [0.275, -0.76, 0.0], 0.030, 0.0, 5); });
        }
        for x in [-0.44f32, -0.17, 0.10, 0.32] {
            s.paint(COPPER).of(BRUSHED).lathe([0.0; 3], &[[x - 0.028, 0.25], [x - 0.028, 0.278], [x + 0.028, 0.278], [x + 0.028, 0.25]], 14, false);
            s.paint(BRASS).rivets([0.0, x, 0.0], 0.279, 0.013, 20);
        }
    });
    s.paint(TEAL).of(HULL).block([-0.10, 0.30, 0.0], [0.98, 0.20, 0.46]);
    // Cab with round windows and a roof like a cap.
    s.paint(TEAL).of(HULL).lathe([0.47, 0.30, 0.0], &[[0.0, 0.25], [0.08, 0.235], [0.42, 0.215], [0.44, 0.24]], 14, true);
    s.paint(VERDIGRIS).lathe([0.45, 0.735, 0.0], &[[0.0, 0.0], [0.0, 0.325], [0.025, 0.325], [0.06, 0.27], [0.11, 0.18], [0.14, 0.08], [0.145, 0.0]], 16, true);
    s.paint(BRASS).ring([0.45, 0.745, 0.0], 0.325, 0.014, 18);
    for a in [-1.35f32, -0.45, 0.45, 1.35] {
        s.within(mul(&moved([0.47, 0.53, 0.0]), &turned(1, a)), |s| {
            s.within(turned(2, LYING), |s| { s.within(sized([1.3, 1.0, 1.0]), |s| {
                s.paint(BRASS).lathe([0.0; 3], &[[0.20, 0.098], [0.245, 0.098], [0.25, 0.080], [0.235, 0.072]], 12, false).rivets([0.0, 0.246, 0.0], 0.089, 0.011, 12);
                s.paint([0.50, 0.95, 0.55, 2.8]).post([0.0, 0.20, 0.0], 0.036, 0.075, 12);
            }); });
        });
    }
    // Green tubes in its sides and a wheel of brass between them.
    for z in [-1.0f32, 1.0] {
        for x in [-0.36, -0.10, 0.02] {
            s.paint(BRASS).post([x, 0.44, 0.262 * z], 0.035, 0.026, 8).paint(GREEN_LIGHT).post([x, 0.475, 0.262 * z], 0.13, 0.018, 8).paint(BRASS).post([x, 0.605, 0.262 * z], 0.035, 0.026, 8).post([x, 0.64, 0.255 * z], 0.05, 0.010, 6);
        }
        s.within(moved([-0.24, 0.58, 0.268 * z]), |s| { s.paint(COPPER).of(BRUSHED).gear(0.075, 0.025, 8); s.block([0.0, -0.17, 0.0], [0.03, 0.10, 0.02]); });
        s.paint(COPPER);
        cable(s, &[[-0.55, 0.70, 0.225 * z], [0.22, 0.70, 0.225 * z]], 0.018, 7);
        cable(s, &[[-0.55, 0.44, 0.285 * z], [0.30, 0.44, 0.285 * z], [0.52, 0.45, 0.285 * z], [0.72, 0.40, 0.16 * z]], 0.013, 6);
        slack(s, [-0.50, 0.43, 0.29 * z], [-0.12, 0.43, 0.29 * z], 0.09, 0.013);
        s.paint(BRASS);
        for x in [-0.44, -0.17, 0.10] {
            s.tube([x - 0.045, 0.70, 0.225 * z], [x + 0.045, 0.70, 0.225 * z], 0.030, 0.030, 8);
        }
    }
    // On the roof: pipes, whistles, a lamp.
    s.within(mul(&moved([-0.13, 0.94, 0.0]), &turned(2, LYING)), |s| {
        s.paint(COPPER).of(BRUSHED).lathe([0.0; 3], &[[-0.17, 0.0], [-0.16, 0.05], [-0.08, 0.052], [-0.08, 0.065], [-0.04, 0.065], [-0.04, 0.052], [0.04, 0.052], [0.04, 0.065], [0.08, 0.065], [0.08, 0.05], [0.15, 0.045], [0.16, 0.0]], 12, false);
    });
    s.paint(IRON).of(BRUSHED).post([-0.22, 0.80, 0.0], 0.12, 0.020, 6).post([-0.05, 0.80, 0.0], 0.12, 0.020, 6);
    s.paint(COPPER);
    cable(s, &[[-0.50, 0.80, 0.0], [-0.50, 0.88, 0.0], [-0.58, 0.90, 0.0], [-0.60, 0.98, 0.0]], 0.022, 7);
    cable(s, &[[0.10, 0.80, 0.0], [0.10, 0.90, 0.0], [0.27, 0.92, 0.0], [0.30, 0.82, 0.0]], 0.014, 7);
    for (x, y, k) in [(-0.60f32, 0.98f32, 1.0f32), (0.36, 0.86, 0.85)] {
        s.within(mul(&moved([x, y, 0.0]), &sized([k; 3])), |s| {
            s.paint(BRASS).lathe([0.0; 3], &[[0.0, 0.02], [0.03, 0.045], [0.05, 0.045]], 10, false).paint(GREEN_LIGHT).post([0.0, 0.05, 0.0], 0.04, 0.036, 8);
            s.paint(BRASS).lathe([0.0, 0.09, 0.0], &[[0.0, 0.05], [0.02, 0.05], [0.05, 0.03], [0.07, 0.03], [0.09, 0.008], [0.16, 0.0]], 10, false);
        });
    }
    s.paint(IRON).post([-0.36, 0.80, 0.0], 0.10, 0.045, 10).paint(BRASS).ring([-0.36, 0.90, 0.0], 0.045, 0.010, 10);
    s.within(mul(&moved([0.62, 0.83, 0.0]), &turned(2, -0.9)), |s| {
        s.paint(BRASS).lathe([0.0; 3], &[[-0.02, 0.055], [0.025, 0.055], [0.03, 0.04]], 12, false).paint(GREEN_LAMP).dome([0.0, 0.015, 0.0], [0.042, 0.025, 0.042], 10);
    });
    // Bow: lamp, buffer beam, blades.
    s.within(mul(&moved([0.74, 0.40, 0.0]), &turned(2, LYING)), |s| { s.paint(COPPER).of(BRUSHED).lathe([0.0; 3], &[[-0.10, 0.07], [-0.02, 0.095], [0.05, 0.095], [0.06, 0.07]], 12, false); });
    lamp(s, [0.80, 0.40, 0.0], 0.060, GREEN_LAMP);
    s.paint(BRASS).block([0.70, 0.27, 0.0], [0.16, 0.04, 0.46]);
    s.paint(IRON).of(BRUSHED);
    for i in 0..7 {
        let z = -0.21 + i as f32 * 0.07;
        s.tube([0.79, 0.27, z], [0.75, 0.13, z * 0.8], 0.014, 0.008, 4).tube([0.79, 0.27, z], [0.80, 0.35, z], 0.012, 0.006, 4);
    }
    shape
}

pub fn small_moving(s: &mut Shape, roll: f32) {
    const R: f32 = 0.185;
    for z in [-0.29, 0.29] {
        for x in [-0.42, 0.42] {
            s.within(mul(&moved([x, R, z]), &turned(2, -roll / R)), |s| {
                s.paint(STEEL).within(turned(0, PI / 2.0), |s| { s.lathe([0.0; 3], &[[-0.030, R * 0.76], [-0.034, R], [0.034, R], [0.030, R * 0.76], [-0.030, R * 0.76]], 14, false); });
                s.paint(COPPER).of(BRUSHED);
                for k in 0..8 {
                    s.within(turned(2, k as f32 * TAU / 8.0), |s| { s.taper([0.0, 0.03, 0.0], [0.040, R * 0.65, 0.024], 0.7); });
                }
                s.paint(BRASS).tube([0.0, 0.0, -0.05], [0.0, 0.0, 0.05], 0.040, 0.040, 8).tube([0.0, 0.0, -0.065], [0.0, 0.0, 0.065], 0.022, 0.022, 8);
                s.paint(IRON).of(BRUSHED);
                for k in 0..4 {
                    s.within(turned(2, k as f32 * PI / 2.0 + 0.4), |s| { s.block([0.0, R * 0.80, 0.0], [0.035, R * 0.22, 0.076]); });
                }
            });
        }
    }
}

/// Where steam leaves: place, dark or not, size.
pub const LARGE_VENTS: [(V3, bool, f32); 4] = [([0.84, 1.15, 0.0], true, 0.9), ([-0.24, 1.26, -0.06], false, 0.5), ([-0.44, 1.20, 0.05], false, 0.4), ([0.10, 1.05, 0.0], false, 0.3)];
pub const SMALL_VENTS: [(V3, bool, f32); 2] = [([-0.36, 0.92, 0.0], false, 0.5), ([-0.60, 1.10, 0.0], false, 0.3)];

/// One field of track along x, 0.05 high.
pub fn track(s: &mut Shape, seed: u32) {
    s.paint([0.36, 0.35, 0.33, 0.0]).of(ROUGH).taper([0.0; 3], [1.0, 0.03, 0.86], 0.96);
    for i in 0..5 {
        let k = unit(hash(seed + i)) * 0.03;
        s.paint(DARK_WOOD).block([-0.4 + i as f32 * 0.2, 0.012, k - 0.015], [0.085, 0.028, 0.66]);
        for z in [-0.20, 0.20] {
            s.paint(IRON).of(BRUSHED).block([-0.4 + i as f32 * 0.2, 0.035, z], [0.05, 0.012, 0.07]);
        }
    }
    for z in [-0.20, 0.20] {
        s.paint(STEEL).block([0.0, 0.03, z], [1.0, 0.014, 0.05]).block([0.0, 0.04, z], [1.0, 0.026, 0.02]).block([0.0, 0.062, z], [1.0, 0.012, 0.034]);
    }
}
