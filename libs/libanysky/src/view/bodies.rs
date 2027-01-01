//! Bodies of the small machines: the steam cart, the roller and the drone.
//! Built once like those of the larger ones. What turns, who drives and what
//! they carry is in `vehicles`. All look to +x.

use alloc::vec::Vec;

use super::shape::*;
use super::ship::cable;
use super::skin::*;
use super::tractor::lamp;
use crate::math::*;

/// Turns what stands upright so that it lies and looks to +x.
const LYING: f32 = -PI / 2.0;
const OX_RED: Paint = [0.42, 0.13, 0.10, 0.0];
/// How much larger the roller is than it was drawn.
pub const ROLLER: f32 = 1.25;

/// A chimney with a foot and a flared top.
fn chimney(s: &mut Shape, at: V3, high: f32, r: f32) {
    s.paint(IRON).lathe(at, &[[0.0, r * 1.45], [r * 0.5, r * 1.45], [r * 0.7, r], [high - r * 1.1, r * 0.92], [high - r * 0.5, r * 1.4], [high, r * 1.5], [high, r * 0.9]], 12, false);
    s.paint(BRASS).ring([at[0], at[1] + high - r * 0.3, at[2]], r * 1.48, r * 0.14, 12);
}
/// The dome in which steam gathers.
fn dome(s: &mut Shape, at: V3, r: f32) {
    s.paint(BRASS).lathe(at, &[[0.0, r * 1.2], [r * 0.3, r * 1.2], [r * 0.4, r], [r * 1.4, r], [r * 2.0, r * 0.7], [r * 2.3, r * 0.25], [r * 2.7, r * 0.2], [r * 2.8, 0.0]], 12, false);
}
/// The round door in front of a kettle, with bolts and a handle.
fn door(s: &mut Shape, at: V3, r: f32) {
    s.within(mul(&moved(at), &turned(2, LYING)), |s| {
        s.paint(BRASS).ring([0.0; 3], r, r * 0.13, 14).rivets([0.0, 0.0, 0.0], r * 0.78, r * 0.16, 8).post([0.0; 3], r * 0.35, r * 0.13, 6);
        s.paint(STEEL).block([0.0, r * 0.22, 0.0], [r * 0.16, r * 0.10, r * 0.9]);
    });
}
/// A dial that looks back to whoever stands there.
fn dial(s: &mut Shape, at: V3, r: f32) {
    s.within(mul(&moved(at), &turned(2, -LYING)), |s| {
        s.paint(BRASS).post([0.0; 3], r * 0.5, r, 10).paint([0.86, 0.82, 0.68, 2.2]).post([0.0, r * 0.5, 0.0], r * 0.08, r * 0.82, 10);
    });
}

/// The steam cart without its wheels.
pub fn cart(how: Detail) -> Shape {
    let mut shape = Shape::new(how);
    let s = &mut shape;
    // Frame, axles on springs, a floor of boards.
    for z in [-1.0f32, 1.0] {
        s.paint(IRON).block([0.0, 0.088, 0.080 * z], [0.60, 0.034, 0.018]);
        for x in [-0.2, 0.2] {
            s.paint(IRON).of(BRUSHED).block([x, 0.098, 0.103 * z], [0.15, 0.007, 0.016]).block([x, 0.090, 0.103 * z], [0.10, 0.008, 0.016]);
        }
        s.paint(BRASS).block([0.0, 0.119, 0.121 * z], [0.625, 0.033, 0.006]);
        for i in 0..7 {
            s.paint(STEEL).ball([-0.27 + i as f32 * 0.09, 0.135, 0.124 * z], [0.005; 3], 5);
        }
    }
    for x in [-0.2, 0.2] {
        s.paint(IRON).tube([x, 0.09, -0.15], [x, 0.09, 0.15], 0.012, 0.012, 6);
    }
    s.paint(DARK_WOOD).block([0.0, 0.122, 0.0], [0.62, 0.028, 0.238]);
    // The kettle with its smoke box.
    const Y: f32 = 0.245;
    s.within(mul(&moved([0.0, Y, 0.0]), &turned(2, LYING)), |s| {
        s.paint(IRON).lathe([0.0; 3], &[[0.10, 0.0], [0.10, 0.080], [0.235, 0.080], [0.235, 0.091], [0.305, 0.091], [0.315, 0.078], [0.322, 0.0]], 16, false);
        for x in [0.135f32, 0.19] {
            s.paint(BRASS).lathe([0.0; 3], &[[x - 0.006, 0.080], [x - 0.006, 0.085], [x + 0.006, 0.085], [x + 0.006, 0.080]], 16, false);
        }
        s.paint(STEEL).rivets([0.0, 0.245, 0.0], 0.092, 0.009, 16).rivets([0.0, 0.295, 0.0], 0.092, 0.009, 16);
    });
    door(s, [0.320, Y, 0.0], 0.048);
    for x in [0.15, 0.27] {
        s.paint(IRON).block([x, 0.148, 0.0], [0.030, 0.034, 0.11]);
    }
    chimney(s, [0.27, 0.322, 0.0], 0.155, 0.024);
    dome(s, [0.185, 0.318, 0.0], 0.022);
    s.paint(COPPER).post([0.125, 0.318, 0.022], 0.055, 0.006, 6).paint(BRASS).post([0.125, 0.318, -0.022], 0.035, 0.008, 6).ball([0.125, 0.360, -0.022], [0.010; 3], 6);
    // The fire box: a door with a red glow behind it.
    s.paint(IRON).block([0.085, 0.150, 0.0], [0.055, 0.165, 0.150]);
    s.paint(BRASS).block([0.056, 0.183, 0.0], [0.008, 0.086, 0.094]);
    s.paint(FIRE).block([0.053, 0.195, 0.0], [0.008, 0.060, 0.068]);
    s.paint(IRON).of(BRUSHED);
    for z in [-0.018, 0.018] {
        s.block([0.050, 0.193, z], [0.006, 0.064, 0.007]);
    }
    dial(s, [0.058, 0.298, 0.030], 0.015);
    for z in [-1.0, 1.0] {
        // Pipes down to the cylinders, which push the wheels in front.
        s.paint(COPPER);
        cable(s, &[[0.13, 0.315, 0.040 * z], [0.20, 0.305, 0.064 * z], [0.225, 0.245, 0.092 * z], [0.10, 0.195, 0.090 * z], [0.055, 0.135, 0.132 * z]], 0.0065, 6);
        s.paint(BRASS).ball([0.20, 0.305, 0.064 * z], [0.010; 3], 6).ball([0.225, 0.245, 0.092 * z], [0.010; 3], 6).ball([0.10, 0.195, 0.090 * z], [0.010; 3], 6);
        s.paint(IRON).tube([0.0, 0.115, 0.140 * z], [0.085, 0.108, 0.140 * z], 0.021, 0.021, 10);
        s.paint(BRASS).tube([-0.004, 0.1155, 0.140 * z], [0.006, 0.1145, 0.140 * z], 0.024, 0.024, 10).tube([0.079, 0.1085, 0.140 * z], [0.089, 0.1075, 0.140 * z], 0.024, 0.024, 10);
        lamp(s, [0.318, 0.168, 0.085 * z], 0.018, LAMP);
        s.paint(IRON).post([0.308, 0.145, 0.085 * z], 0.02, 0.005, 5);
    }
    // A bin of coal between the fire and the load.
    s.paint(WOOD).block([0.005, 0.150, 0.0], [0.060, 0.045, 0.170]);
    for i in 0..6 {
        let k = unit(hash(i + 40)) * 0.012;
        s.paint(COAL).ball([-0.010 + (i % 2) as f32 * 0.028, 0.196 + k, -0.062 + i as f32 * 0.025], [0.018, 0.014, 0.018], 5);
    }
    // The box: boards between irons, a rail of brass on top.
    for row in 0..2 {
        let y = 0.151 + row as f32 * 0.046;
        for z in [-0.113, 0.113] {
            s.paint(WOOD).block([-0.180, y, z], [0.262, 0.043, 0.014]);
        }
        s.paint(WOOD).block([-0.305, y, 0.0], [0.014, 0.043, 0.214]);
    }
    s.paint(WOOD).block([-0.052, 0.151, 0.0], [0.012, 0.043, 0.214]);
    for z in [-1.0, 1.0] {
        for x in [-0.300, -0.180, -0.060] {
            s.paint(IRON).of(BRUSHED).block([x, 0.126, 0.124 * z], [0.016, 0.116, 0.007]);
            s.paint(BRASS).ball([x, 0.172, 0.128 * z], [0.005; 3], 5).ball([x, 0.218, 0.128 * z], [0.005; 3], 5);
        }
        s.paint(BRASS).block([-0.180, 0.240, 0.113 * z], [0.268, 0.007, 0.018]);
    }
    s.paint(BRASS).block([-0.305, 0.240, 0.0], [0.018, 0.007, 0.240]);
    // A hook and a red lamp behind.
    s.paint(IRON).tube([-0.31, 0.105, 0.0], [-0.335, 0.105, 0.0], 0.008, 0.008, 5).paint([1.0, 0.22, 0.10, 1.9]).ball([-0.318, 0.175, 0.085], [0.010; 3], 6);
    shape
}

/// The steam roller without drum, wheels and driver.
pub fn roller(how: Detail) -> Shape {
    let mut shape = Shape::new(how);
    shape.within(sized([ROLLER; 3]), roller_body);
    shape
}
fn roller_body(s: &mut Shape) {
    const Y: f32 = 0.37;
    s.within(mul(&moved([0.0, Y, 0.0]), &turned(2, LYING)), |s| {
        s.paint(IRON).lathe([0.0; 3], &[[-0.10, 0.0], [-0.10, 0.095], [0.21, 0.095], [0.21, 0.107], [0.33, 0.107], [0.342, 0.092], [0.35, 0.0]], 18, false);
        for x in [-0.01f32, 0.08, 0.17] {
            s.paint(BRASS).lathe([0.0; 3], &[[x - 0.008, 0.095], [x - 0.008, 0.101], [x + 0.008, 0.101], [x + 0.008, 0.095]], 18, false);
        }
        s.paint(STEEL).rivets([0.0, 0.222, 0.0], 0.108, 0.010, 18).rivets([0.0, 0.318, 0.0], 0.108, 0.010, 18);
    });
    door(s, [0.348, Y, 0.0], 0.058);
    chimney(s, [0.27, 0.460, 0.0], 0.240, 0.032);
    s.paint(STEEL).rivets([0.27, 0.474, 0.0], 0.046, 0.008, 10);
    dome(s, [0.125, 0.458, 0.0], 0.034);
    s.paint(COPPER).post([0.035, 0.455, 0.025], 0.085, 0.008, 6).post([0.010, 0.455, 0.025], 0.055, 0.007, 6);
    s.paint(BRASS).ball([0.035, 0.545, 0.025], [0.012; 3], 6).post([0.025, 0.455, -0.030], 0.045, 0.011, 7).ball([0.025, 0.508, -0.030], [0.014; 3], 6);
    // The head that turns the drum: a pillar, a yoke, two arms.
    s.paint(IRON).tube([0.36, 0.285, 0.0], [0.30, 0.300, 0.0], 0.030, 0.045, 10).block([0.36, 0.270, 0.0], [0.075, 0.026, 0.355]);
    s.paint(BRASS).post([0.36, 0.292, 0.0], 0.030, 0.022, 10);
    for z in [-1.0, 1.0] {
        s.paint(OX_RED).of(PLATE).taper([0.36, 0.095, 0.168 * z], [0.055, 0.180, 0.014], 1.25);
        s.paint(BRASS).tube([0.36, 0.13, 0.160 * z], [0.36, 0.13, 0.186 * z], 0.024, 0.024, 10);
        for y in [0.18, 0.23] {
            s.paint(STEEL).ball([0.36, y, 0.177 * z], [0.006; 3], 5);
        }
        // Rods from the wheel of the driver to the yoke.
        s.paint(IRON).of(BRUSHED).tube([-0.12, 0.300, 0.118 * z], [0.335, 0.283, 0.160 * z], 0.007, 0.007, 5);
        s.paint(OX_RED).of(PLATE).block([0.02, 0.215, 0.090 * z], [0.44, 0.050, 0.022]);
        // Pipes along the kettle.
        s.paint(COPPER);
        cable(s, &[[0.29, 0.300, 0.100 * z], [0.29, 0.400, 0.116 * z], [0.25, 0.455, 0.078 * z], [0.03, 0.450, 0.070 * z], [-0.03, 0.400, 0.108 * z], [-0.03, 0.280, 0.112 * z]], 0.009, 6);
        s.paint(BRASS);
        for p in [[0.29, 0.400, 0.116 * z], [0.25, 0.455, 0.078 * z], [0.03, 0.450, 0.070 * z], [-0.03, 0.400, 0.108 * z]] {
            s.ball(p, [0.014; 3], 7);
        }
        lamp(s, [0.345, 0.475, 0.090 * z], 0.027, LAMP);
        s.paint(IRON).tube([0.335, 0.440, 0.070 * z], [0.342, 0.462, 0.090 * z], 0.006, 0.006, 5);
        // Mudguards over the large wheels.
        let at = |i: usize| { let a = 0.35 + i as f32 * 0.35; [cos(a) * 0.212 - 0.16, sin(a) * 0.212 + 0.19] };
        for i in 0..7 {
            let (p, q) = (at(i), at(i + 1));
            let (n, f) = if z > 0.0 { (0.120, 0.222) } else { (-0.222, -0.120) };
            s.paint(OX_RED).of(PLATE);
            s.quad([[p[0], p[1], f], [p[0], p[1], n], [q[0], q[1], n], [q[0], q[1], f]]).quad([[p[0], p[1], n], [p[0], p[1], f], [q[0], q[1], f], [q[0], q[1], n]]);
            s.paint(BRASS).tube([p[0], p[1], 0.222 * z], [q[0], q[1], 0.222 * z], 0.005, 0.005, 5);
        }
    }
    // A blade keeps the drum clean.
    s.paint(STEEL).block([0.214, 0.110, 0.0], [0.010, 0.045, 0.290]);
    s.paint(IRON).block([0.190, 0.140, 0.0], [0.050, 0.012, 0.050]).block([0.175, 0.140, 0.0], [0.014, 0.085, 0.050]);
    // Axles and the shaft of the flywheel.
    s.paint(IRON).tube([-0.16, 0.19, -0.19], [-0.16, 0.19, 0.19], 0.022, 0.022, 8).tube([0.14, Y, -0.150], [0.14, Y, 0.150], 0.012, 0.012, 8);
    // Where the driver stands: fire box, boards, tank, wheel.
    s.paint(IRON).block([-0.125, 0.235, 0.0], [0.070, 0.235, 0.205]);
    s.paint(BRASS).block([-0.162, 0.290, 0.0], [0.008, 0.100, 0.115]);
    s.paint(FIRE).block([-0.165, 0.303, 0.0], [0.008, 0.072, 0.086]);
    s.paint(IRON).of(BRUSHED);
    for z in [-0.024, 0.0, 0.024] {
        s.block([-0.168, 0.300, z], [0.006, 0.078, 0.007]);
    }
    dial(s, [-0.160, 0.440, 0.045], 0.020);
    dial(s, [-0.160, 0.440, -0.045], 0.015);
    s.paint(DARK_WOOD).block([-0.250, 0.235, 0.0], [0.240, 0.024, 0.235]);
    s.paint(BOILER).block([-0.365, 0.215, 0.0], [0.075, 0.150, 0.225]);
    s.paint(BRASS).block([-0.365, 0.363, 0.0], [0.082, 0.010, 0.232]).post([-0.365, 0.372, 0.065], 0.016, 0.020, 10);
    for i in 0..5 {
        for y in [0.230, 0.345] {
            s.paint(STEEL).ball([-0.404, y, -0.092 + i as f32 * 0.046], [0.006; 3], 5);
        }
    }
    s.paint([1.0, 0.22, 0.10, 1.9]).ball([-0.408, 0.290, 0.085], [0.014; 3], 6);
    s.paint(BRASS).tube([-0.125, 0.460, 0.0], [-0.155, 0.500, 0.0], 0.008, 0.008, 6).within(mul(&moved([-0.157, 0.503, 0.0]), &turned(2, 0.65)), |s| { s.ring([0.0; 3], 0.050, 0.006, 14).paint(WOOD).block([0.0, -0.003, 0.0], [0.096, 0.006, 0.010]); });
    // A curved roof on thin posts, its edge cut round like an awning.
    for (x, z) in [(-0.385, -0.118), (-0.385, 0.118), (0.045, -0.105), (0.045, 0.105)] {
        s.paint(BRASS).tube([x, if x < 0.0 { 0.37 } else { 0.42 }, z], [x, 0.765, z * 1.25], 0.008, 0.008, 6).ball([x, 0.58, z * 1.14], [0.012; 3], 6);
    }
    let arc = |i: usize| { let k = i as f32 / 8.0 * 2.0 - 1.0; [0.765 + 0.045 * (1.0 - k * k), k * 0.185] };
    const ENDS: [f32; 2] = [-0.42, 0.10];
    for i in 0..8 {
        let (p, q) = (arc(i), arc(i + 1));
        s.paint(SHEET_ROOF).quad([[ENDS[0], p[0], p[1]], [ENDS[0], q[0], q[1]], [ENDS[1], q[0], q[1]], [ENDS[1], p[0], p[1]]]);
        s.paint(WOOD).quad([[ENDS[1], p[0] - 0.010, p[1]], [ENDS[1], q[0] - 0.010, q[1]], [ENDS[0], q[0] - 0.010, q[1]], [ENDS[0], p[0] - 0.010, p[1]]]);
        for x in ENDS {
            s.paint(BRASS).tube([x, p[0] - 0.004, p[1]], [x, q[0] - 0.004, q[1]], 0.007, 0.007, 5);
        }
    }
    for z in [-0.185, 0.185] {
        s.paint(BRASS).tube([ENDS[0], 0.762, z], [ENDS[1], 0.762, z], 0.007, 0.007, 5);
        for i in 0..8 {
            s.paint(if i % 2 == 0 { OX_RED } else { PLASTER }).of(CLOTH).taper([ENDS[0] + 0.0325 + i as f32 * 0.065, 0.722, z], [0.050, 0.038, 0.005], 1.28);
        }
    }
}

/// The place of one of the four propellers of a drone, in the middle of its
/// ring. They lean outwards, those in front more.
pub fn rotor(k: usize) -> M4 {
    let side = if k % 2 == 0 { 1.0 } else { -1.0 };
    let (at, lean) = if k < 2 { ([0.040, 0.110, 0.212 * side], 0.30) } else { ([-0.168, 0.135, 0.142 * side], 0.16) };
    mul(&moved(at), &mul(&turned(0, lean * side), &turned(2, 0.10)))
}
/// Where its two pipes end.
pub const PIPES: [V3; 2] = [[-0.185, 0.290, 0.052], [-0.155, 0.278, -0.052]];

/// The drone: a round kettle below a balloon in a net of ropes. What turns in
/// its rings is in `vehicles`.
pub fn drone(how: Detail) -> Shape {
    let mut shape = Shape::new(how);
    let s = &mut shape;
    const Y: f32 = 0.10;
    const R: f32 = 0.108;
    const ROPE: Paint = [0.36, 0.28, 0.20, 0.0];
    // The kettle of dark plates, seams with rivets around it.
    s.paint(IRON).of(PLATE).ball([0.0, Y, 0.0], [R; 3], 20);
    for (a, b) in [(0.0, 0.0), (0.0, PI / 2.0), (0.9, PI / 2.0), (-0.9, PI / 2.0)] {
        s.within(mul(&moved([0.0, Y, 0.0]), &mul(&turned(1, a), &turned(0, b))), |s| { s.paint(BOILER).ring([0.0; 3], R - 0.001, 0.005, 24).paint(STEEL).rivets([0.0, 0.008, 0.0], R + 0.001, 0.006, 24); });
    }
    // Its face: a broad ring with bolts, bars before the fire, three lenses.
    s.within(mul(&moved([0.0, Y, 0.0]), &turned(2, LYING)), |s| {
        s.paint(BRASS).lathe([0.0; 3], &[[0.062, 0.084], [0.108, 0.083], [0.120, 0.076], [0.120, 0.056], [0.108, 0.053]], 24, false).rivets([0.0, 0.120, 0.0], 0.066, 0.008, 14);
        s.paint([1.0, 0.50, 0.14, 1.95]).post([0.0, 0.092, 0.0], 0.018, 0.055, 20);
        for i in 0..7 {
            let z = (i as f32 - 3.0) * 0.0145;
            let half = sqrt(0.055 * 0.055 - z * z);
            s.paint(COPPER).of(BRUSHED).block([0.0, 0.111, z], [half * 2.0, 0.005, 0.005]);
        }
        for (x, z, r, light) in [(-0.022f32, 0.020f32, 0.019f32, true), (0.016, 0.022, 0.014, true), (0.014, -0.024, 0.021, false)] {
            s.paint(BRASS).lathe([x, 0.110, z], &[[0.0, r * 1.25], [0.012, r * 1.25], [0.016, r], [0.010, r * 0.9]], 14, false);
            s.paint(if light { [1.0, 0.84, 0.48, 1.95] } else { [0.30, 0.17, 0.08, 0.9] }).cap([x, 0.118, z], [r, r * 0.45, r], 12, 3, 0.0, 1.0);
        }
    });
    for z in [-1.0f32, 1.0] {
        // A flange on each side carries the large propeller.
        s.within(mul(&moved([0.0, Y, 0.0]), &turned(0, z * PI / 2.0)), |s| {
            s.paint(BRASS).lathe([0.0; 3], &[[0.076, 0.070], [0.102, 0.069], [0.111, 0.062], [0.111, 0.042], [0.102, 0.038]], 22, false).rivets([0.0, 0.111, 0.0], 0.052, 0.007, 12);
            s.paint(IRON).lathe([0.0; 3], &[[0.104, 0.042], [0.110, 0.032], [0.116, 0.028], [0.120, 0.016], [0.130, 0.014], [0.130, 0.0]], 16, false);
        });
        s.paint(IRON).of(BRUSHED).tube([0.0, Y, 0.110 * z], [0.040, 0.110, 0.205 * z], 0.009, 0.008, 8).tube([-0.075, 0.120, 0.060 * z], [-0.168, 0.135, 0.136 * z], 0.008, 0.007, 8);
        // Pipes that come out below and go in again. It also stands on them.
        s.paint(BRASS);
        cable(s, &[[0.072, 0.040, 0.030 * z], [0.088, -0.005, 0.034 * z], [0.070, -0.026, 0.036 * z], [0.040, -0.026, 0.036 * z], [0.028, 0.005, 0.032 * z]], 0.008, 8);
        cable(s, &[[-0.020, 0.030, 0.074 * z], [-0.020, -0.012, 0.094 * z], [-0.038, -0.026, 0.094 * z], [-0.066, -0.026, 0.080 * z], [-0.076, 0.020, 0.052 * z]], 0.008, 8);
        for p in [[0.088, -0.005, 0.034 * z], [0.070, -0.026, 0.036 * z], [0.040, -0.026, 0.036 * z], [-0.020, -0.012, 0.094 * z], [-0.038, -0.026, 0.094 * z], [-0.066, -0.026, 0.080 * z]] {
            s.ball(p, [0.0095; 3], 8);
        }
    }
    // Two thick pipes bend back from its top, their ends blue from the heat.
    for (k, end) in PIPES.into_iter().enumerate() {
        let (x, z) = (0.030 - k as f32 * 0.045, end[2] * 0.72);
        let way = [[x, 0.180, z], [x, 0.222, z], [x - 0.008, 0.240, z], [x - 0.026, 0.250, z * 1.05], [end[0] + 0.022, end[1] - 0.005, end[2]]];
        s.paint(BRASS).post([x, 0.184, z], 0.012, 0.020, 12);
        cable(s, &way, 0.0125, 10);
        for p in &way[1..4] {
            s.ball(*p, [0.0127; 3], 10);
        }
        s.paint([0.36, 0.40, 0.62, 0.9]).of(BRUSHED).tube(way[4], end, 0.0130, 0.0150, 10).paint(COPPER).tube([end[0] + 0.030, end[1] - 0.007, end[2]], way[4], 0.0145, 0.0145, 10);
    }
    // The balloon, blunt in front, in its net.
    const MID: V3 = [-0.015, 0.475, 0.0];
    const WIDE: f32 = 0.138;
    let long = |x: f32| if x > 0.0 { 0.225 } else { 0.275 };
    let girth = |x: f32| WIDE * sqrt((1.0 - (x / long(x)) * (x / long(x))).max(0.0));
    let skin: Vec<[f32; 2]> = (0..=18).map(|i| { let c = -cos(i as f32 / 18.0 * PI); [c * long(c), WIDE * sin(i as f32 / 18.0 * PI)] }).collect();
    let on = |x: f32, a: f32| [MID[0] + x, MID[1] + cos(a) * girth(x), sin(a) * girth(x)];
    s.within(mul(&moved(MID), &turned(2, LYING)), |s| {
        s.paint([0.76, 0.69, 0.55, 0.05]).of(CLOTH).lathe([0.0; 3], &skin, 24, true);
        s.paint(ROPE);
        for x in [-0.215f32, -0.120, 0.0, 0.110, 0.185] {
            s.ring([0.0, x, 0.0], girth(x) + 0.001, 0.0032, 24);
        }
    });
    for k in 0..8 {
        let a = (k as f32 + 0.5) * TAU / 8.0;
        let way: Vec<V3> = (0..=12).map(|i| { let c = -cos(i as f32 / 12.0 * PI); on(c * long(c) * 0.998, a) }).collect();
        s.paint(ROPE);
        cable(s, &way, 0.0032, 4);
    }
    // Ropes from the net to eyes on the kettle, a knot at each end.
    for (x, z) in [(0.110f32, 1.0f32), (0.110, -1.0), (-0.120, 1.0), (-0.120, -1.0)] {
        let top = on(x, z * 5.0 * PI / 8.0);
        let eye = [x.signum() * 0.052, Y + 0.075, 0.062 * z];
        s.paint(ROPE).tube(top, eye, 0.0042, 0.0042, 6).ball(top, [0.010; 3], 7).ball(add(eye, scale(sub(top, eye), 0.09)), [0.008, 0.011, 0.008], 7);
        s.paint(BRASS).ball(eye, [0.010; 3], 8);
    }
    // Rings of brass, a cross that holds the motor, and its gears.
    for k in 0..4 {
        s.within(rotor(k), |s| {
            s.paint(BRASS).lathe([0.0; 3], &[[-0.011, 0.071], [-0.013, 0.082], [-0.006, 0.090], [0.008, 0.090], [0.014, 0.083], [0.012, 0.072], [-0.011, 0.071]], 24, false);
            s.paint(IRON).of(BRUSHED);
            for a in [0.5, 0.5 + PI / 2.0] {
                s.within(turned(1, a), |s| { s.block([0.0, -0.010, 0.0], [0.146, 0.004, 0.007]); });
            }
            s.within(mul(&moved([0.0, -0.006, 0.0]), &turned(0, PI / 2.0)), |s| {
                s.paint(STEEL).gear(0.030, 0.005, 12).within(moved([0.034, 0.022, 0.0]), |s| { s.gear(0.016, 0.005, 8); });
            });
            s.paint(COPPER).post([0.0, -0.016, 0.0], 0.022, 0.010, 10);
        });
    }
    // The winch.
    s.paint(IRON).block([0.0, -0.016, 0.0], [0.040, 0.016, 0.044]).paint(BRASS).tube([0.0, -0.010, -0.018], [0.0, -0.010, 0.018], 0.012, 0.012, 10);
    shape
}
