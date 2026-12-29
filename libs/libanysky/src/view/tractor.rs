//! The steam tractor: a riveted boiler with copper pipes and open gears, a
//! flywheel at its side, large tyres with cleats, a seat below a hood. It
//! pulls a trailer. Looks to +x.

use super::shape::*;
use super::ship::cable;
use super::skin::*;
use super::vehicles;
use crate::math::*;
use crate::rules::Good;

const BACK: f32 = 0.20;
const FRONT: f32 = 0.125;

/// A headlight that looks to +x.
pub fn lamp(s: &mut Shape, at: V3, r: f32, light: Paint) {
    s.within(mul(&moved(at), &turned(2, -PI / 2.0)), |s| {
        s.paint(BRASS).lathe([0.0; 3], &[[-r * 1.1, 0.0], [-r * 0.9, r * 0.6], [-r * 0.1, r], [r * 0.25, r * 1.12], [r * 0.3, r * 0.9]], 10, true);
        s.paint(light).cap([0.0, r * 0.15, 0.0], [r * 0.9, r * 0.3, r * 0.9], 10, 2, 0.0, 1.0);
    });
}

/// All that does not turn.
pub fn tractor(fine: bool) -> Shape {
    let mut shape = Shape { fine, ..Shape::default() };
    let s = &mut shape;
    s.paint(IRON).block([0.20, 0.13, 0.0], [0.78, 0.06, 0.15]);
    s.within(mul(&moved([0.0, 0.31, 0.0]), &turned(2, -PI / 2.0)), |s| {
        s.paint(IRON).lathe([0.0; 3], &[[0.10, 0.0], [0.10, 0.115], [0.44, 0.115], [0.44, 0.135], [0.56, 0.135], [0.56, 0.12], [0.575, 0.105], [0.585, 0.0]], 14, false);
        for x in [0.17f32, 0.31, 0.43] {
            s.paint(BRASS).lathe([0.0; 3], &[[x - 0.012, 0.115], [x - 0.012, 0.121], [x + 0.012, 0.121], [x + 0.012, 0.115]], 14, false);
        }
        s.paint(STEEL).rivets([0.0, 0.565, 0.0], 0.122, 0.014, 16).rivets([0.0, 0.46, 0.0], 0.137, 0.013, 16).rivets([0.0, 0.54, 0.0], 0.137, 0.013, 16);
        s.paint(BRASS).ring([0.0, 0.60, 0.0], 0.035, 0.007, 10).post([0.0, 0.58, 0.0], 0.03, 0.012, 6);
    });
    // The hinges of the door in front.
    s.paint(IRON).of(BRUSHED).block([0.588, 0.345, 0.03], [0.01, 0.016, 0.14]).block([0.588, 0.265, 0.03], [0.01, 0.016, 0.14]);
    // Chimney, dome, whistles.
    s.paint(IRON).lathe([0.50, 0.42, 0.0], &[[0.0, 0.065], [0.03, 0.065], [0.035, 0.050], [0.24, 0.042], [0.25, 0.052], [0.27, 0.062], [0.275, 0.062], [0.275, 0.035]], 12, false);
    s.paint(STEEL).rivets([0.50, 0.455, 0.0], 0.055, 0.010, 10);
    s.paint(BRASS).lathe([0.19, 0.41, 0.0], &[[0.0, 0.066], [0.02, 0.066], [0.025, 0.055], [0.09, 0.055], [0.12, 0.045], [0.14, 0.02], [0.17, 0.014], [0.185, 0.0]], 12, false);
    s.paint(COPPER).post([0.32, 0.41, 0.03], 0.10, 0.013, 6).post([0.37, 0.41, -0.02], 0.05, 0.010, 6).post([0.40, 0.41, 0.03], 0.04, 0.010, 6);
    s.paint(BRASS).post([0.57, 0.43, 0.05], 0.03, 0.006, 5).within(mul(&moved([0.57, 0.48, 0.05]), &turned(2, -PI / 2.0)), |s| {
        s.post([0.0; 3], 0.012, 0.024, 10).paint([0.86, 0.82, 0.68, 2.2]).post([0.0, 0.012, 0.0], 0.002, 0.020, 10);
    });
    for z in [-1.0, 1.0] {
        // Copper pipes with brass sleeves along both sides.
        s.paint(COPPER);
        cable(s, &[[0.52, 0.17, 0.14 * z], [0.52, 0.37, 0.15 * z], [0.48, 0.405, 0.14 * z], [0.20, 0.405, 0.14 * z], [0.17, 0.37, 0.15 * z], [0.17, 0.30, 0.15 * z]], 0.013, 7);
        cable(s, &[[0.52, 0.19, 0.14 * z], [0.30, 0.17, 0.15 * z]], 0.013, 7);
        s.paint(BRASS);
        for p in [[0.52, 0.28, 0.145 * z], [0.52, 0.37, 0.15 * z], [0.35, 0.405, 0.14 * z], [0.17, 0.35, 0.15 * z], [0.52, 0.19, 0.14 * z], [0.30, 0.17, 0.15 * z]] {
            s.ball(p, [0.019; 3], 7);
        }
        lamp(s, [0.60, 0.34, 0.165 * z], 0.030, [1.0, 0.82, 0.50, 2.95]);
        s.paint(COPPER).tube([0.585, 0.19, 0.13 * z], [0.59, 0.32, 0.165 * z], 0.008, 0.008, 5);
        // Mudguards of brown sheet over the large wheels.
        s.paint(BOILER);
        for i in 0..7 {
            let at = |i: usize| { let a = 0.25 + i as f32 * 0.38; [cos(a) * (BACK + 0.035), sin(a) * (BACK + 0.035) + BACK] };
            let (p, q) = (at(i), at(i + 1));
            let c = |p: [f32; 2], z: f32| [p[0], p[1], z];
            let (n, f) = (0.105 * z, 0.235 * z);
            let (n, f) = if z > 0.0 { (n, f) } else { (f, n) };
            s.quad([c(p, f), c(p, n), c(q, n), c(q, f)]).quad([c(p, n), c(p, f), c(q, f), c(q, n)]);
        }
        s.paint(BRASS).tube([0.05, 0.40, 0.09 * z], [0.02, 0.73, 0.12 * z], 0.007, 0.007, 5).tube([-0.19, 0.40, 0.10 * z], [-0.19, 0.72, 0.12 * z], 0.007, 0.007, 5);
        s.paint(IRON).block([0.02, 0.10, 0.12 * z], [0.12, 0.012, 0.08]);
    }
    s.paint(IRON).tube([0.47, FRONT, -0.17], [0.47, FRONT, 0.17], 0.016, 0.016, 6).tube([0.0, BACK, -0.17], [0.0, BACK, 0.17], 0.024, 0.024, 6);
    s.paint(IRON).block([0.47, 0.13, 0.0], [0.10, 0.10, 0.11]);
    // The box behind the boiler with warm slits, seat, wheel, hood.
    s.paint(IRON).block([0.08, 0.18, 0.0], [0.17, 0.24, 0.21]);
    for i in 0..4 {
        s.paint(FIRE).block([0.10, 0.31 + i as f32 * 0.020, 0.0], [0.08, 0.009, 0.216]);
    }
    s.paint(LEATHER).block([-0.10, 0.31, 0.0], [0.14, 0.05, 0.16]);
    s.within(mul(&moved([-0.17, 0.34, 0.0]), &turned(2, 0.16)), |s| { s.paint(LEATHER).block([0.0; 3], [0.035, 0.16, 0.16]).tube([0.0, 0.16, -0.08], [0.0, 0.16, 0.08], 0.02, 0.02, 8); });
    s.paint(DARK_WOOD).block([-0.09, 0.22, 0.0], [0.24, 0.09, 0.19]);
    s.paint(BRASS).tube([0.02, 0.40, 0.0], [-0.03, 0.47, 0.0], 0.006, 0.006, 5).within(mul(&moved([-0.03, 0.475, 0.0]), &turned(2, 0.65)), |s| { s.ring([0.0; 3], 0.045, 0.006, 12); });
    s.paint([0.42, 0.36, 0.28, 0.0]).of(CLOTH);
    for i in 0..5 {
        let at = |i: usize| { let k = i as f32 / 5.0; [mix(0.07, -0.24, k), 0.735 + 0.03 * sin(k * PI)] };
        let (p, q) = (at(i), at(i + 1));
        s.quad([[q[0], q[1], 0.15], [p[0], p[1], 0.15], [p[0], p[1], -0.15], [q[0], q[1], -0.15]]);
        s.quad([[p[0], p[1] - 0.015, 0.15], [q[0], q[1] - 0.015, 0.15], [q[0], q[1] - 0.015, -0.15], [p[0], p[1] - 0.015, -0.15]]);
        for (z, a, b) in [(0.15, q, p), (-0.15, p, q)] {
            s.quad([[b[0], b[1] - 0.05, z], [a[0], a[1] - 0.05, z], [a[0], a[1], z], [b[0], b[1], z]]);
        }
    }
    s.paint(LEATHER).tube([-0.24, 0.74, -0.15], [-0.24, 0.74, 0.15], 0.022, 0.022, 8);
    s.paint(IRON).tube([-0.12, 0.12, 0.0], [-0.27, 0.12, 0.0], 0.014, 0.014, 5);
    // The trailer.
    s.paint(WOOD).block([-0.50, 0.13, 0.0], [0.48, 0.03, 0.28]);
    for z in [-0.14, 0.14] {
        s.block([-0.50, 0.16, z], [0.48, 0.085, 0.018]);
        s.paint(IRON).of(BRUSHED);
        for x in [-0.70, -0.50, -0.30] {
            s.block([x, 0.13, z * 1.05], [0.022, 0.125, 0.014]);
        }
        s.paint(WOOD);
    }
    s.block([-0.735, 0.16, 0.0], [0.018, 0.085, 0.27]);
    shape
}

/// Wheels, gears, driver and load. `roll` is the way it has gone.
pub fn moving(s: &mut Shape, load: Option<Good>, roll: f32) {
    let wheel = |s: &mut Shape, x: f32, z: f32, r: f32, thick: f32, cleats: usize| {
        s.within(mul(&moved([x, r, z]), &turned(2, -roll / r)), |s| { s.tyre(r, thick, cleats, BRASS); });
    };
    for z in [-0.17, 0.17] {
        wheel(s, 0.0, z, BACK, 0.10, 11);
        wheel(s, 0.47, z, FRONT, 0.065, 0);
        wheel(s, -0.52, z * 0.98, 0.10, 0.045, 0);
        s.within(mul(&moved([0.27, 0.24, z * 1.12]), &turned(2, -roll * 9.0)), |s| { s.paint(IRON).of(BRUSHED).wheel(0.115, 0.032, 6); });
        if s.far {
            continue;
        }
        for (x, y, r, k, n) in [(0.40, 0.27, 0.052, 7.0, 12), (0.345, 0.325, 0.030, -12.1, 7), (0.45, 0.215, 0.026, -14.0, 6)] {
            s.within(mul(&moved([x, y, z * 0.80]), &turned(2, roll * k)), |s| { s.paint(BRASS).gear(r, 0.018, n); });
        }
    }
    s.within(mul(&moved([-0.10, 0.26, 0.0]), &sized([0.85; 3])), |s| super::actors::person(s, 1, 77, 0.0));
    if let Some(good) = load {
        for x in [-0.62, -0.40] {
            s.within(moved([x, 0.16, 0.0]), |s| vehicles::piece(s, good));
        }
    }
}
