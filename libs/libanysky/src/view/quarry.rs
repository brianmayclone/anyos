//! Where new land comes from: the crane that fishes boulders out of the sky,
//! the stone crusher and the vats in which algae rot to soil.

use super::buildings::*;
use super::dials::{mounted, Dial};
use super::shape::*;
use super::skin::*;
use crate::math::*;
use crate::rules::Kind;

const RUBBLE: Paint = [0.42, 0.40, 0.37, 0.0];
const HUMUS: Paint = [0.17, 0.115, 0.07, 0.0];
/// The vats of the compost works: x, z and how ripe each one is.
const VATS: [([f32; 2], f32); 3] = [([-0.95, 0.28], 0.0), ([-0.10, 0.28], 0.5), ([0.75, 0.28], 1.0)];

pub(super) fn model(s: &mut Shape, kind: Kind) {
    match kind {
        Kind::Grabber => {
            // A round tower of stone that carries the crane, and a pen for the catch.
            s.paint(STONE).of(ASHLAR).tube([-0.25, 0.08, -0.25], [-0.25, 0.72, -0.25], 0.50, 0.42, 16);
            s.paint(BRASS).ring([-0.25, 0.72, -0.25], 0.43, 0.04, 20);
            s.paint(STEEL).rivets([-0.25, 0.64, -0.25], 0.44, 0.02, 16);
            // A flagpole with a lamp warns airships.
            s.paint(IRON).post([-0.62, 0.70, -0.62], 0.70, 0.022, 6).paint(LAMP).ball([-0.62, 1.43, -0.62], [0.05; 3], 8);
            door(s, 0, [-0.25, 0.1, 0.22]);
            s.paint(DARK_WOOD);
            for (x, z, w, d) in [(0.55, 0.86, 0.72, 0.05), (0.55, 0.20, 0.72, 0.05), (0.89, 0.53, 0.05, 0.70)] {
                s.block([x, 0.1, z], [w, 0.24, d]);
            }
            for (x, z, r) in [(0.42, 0.42, 0.17), (0.68, 0.38, 0.13), (0.58, 0.66, 0.16), (0.34, 0.70, 0.11)] {
                s.paint(RUBBLE).of(ROCK).ball([x, 0.16, z], [r, r * 0.85, r * 0.95], 7);
            }
            mounted(s, Dial::Load, 1, [0.20, 0.42, -0.25], 0.10);
            lantern(s, [-0.80, 0.1, 0.80]);
        }
        Kind::Crusher => {
            hall(s, [-0.35, 0.1, -0.15], [1.45, 0.85, 1.30], SOOT_BRICK, IRON);
            windows(s, 0, [-0.62, 0.38, 0.50], 2, 0.42, [0.24, 0.36]);
            windows(s, 2, [-0.35, 0.38, -0.80], 3, 0.42, [0.24, 0.36]);
            door(s, 0, [0.12, 0.1, 0.50]);
            // The funnel on top, full of rubble.
            s.paint(IRON).of(PLATE).taper([-0.35, 0.95, -0.15], [0.62, 0.50, 0.62], 1.55);
            s.paint(BRASS).block([-0.35, 1.42, -0.60], [1.02, 0.06, 0.07]).block([-0.35, 1.42, 0.30], [1.02, 0.06, 0.07]).block([-0.80, 1.42, -0.15], [0.07, 0.06, 0.96]).block([0.10, 1.42, -0.15], [0.07, 0.06, 0.96]);
            for (x, z, r) in [(-0.55, -0.32, 0.20), (-0.18, -0.30, 0.18), (-0.38, 0.05, 0.21), (-0.08, 0.06, 0.13), (-0.62, 0.05, 0.13)] {
                s.paint(RUBBLE).of(ROCK).ball([x, 1.42, z], [r, r * 0.8, r], 7);
            }
            stack(s, [-0.90, 0.95, -0.62], 1.05, 0.11, SOOT_BRICK);
            // A chute, and stones that are cut already.
            s.paint(COPPER).of(PLATE).tube([0.38, 0.72, -0.15], [0.86, 0.34, -0.15], 0.10, 0.13, 8);
            for (x, y, z) in [(0.85, 0.1, -0.20), (1.15, 0.1, -0.20), (1.00, 0.28, -0.20), (0.85, 0.1, 0.10), (1.15, 0.1, 0.10), (1.00, 0.28, 0.10), (1.00, 0.46, -0.05)] {
                s.paint(STONE).of(ASHLAR).block([x, y, z], [0.27, 0.17, 0.26]);
            }
            mounted(s, Dial::Load, 0, [-0.22, 0.72, 0.50], 0.10);
            lantern(s, [1.30, 0.1, 0.80]);
        }
        _ => {
            s.paint(STONE).of(COBBLE).block([0.0, 0.08, 0.0], [2.75, 0.03, 1.75]);
            for ([x, z], ripe) in VATS {
                let green = mix3([0.22, 0.42, 0.14], [HUMUS[0], HUMUS[1], HUMUS[2]], ripe);
                s.paint(WOOD).of(PLANKS).tube([x, 0.1, z], [x, 0.66, z], 0.36, 0.40, 16);
                s.paint(BRASS).ring([x, 0.20, z], 0.375, 0.022, 18).ring([x, 0.56, z], 0.40, 0.022, 18);
                s.paint([green[0], green[1], green[2], 0.0]).of(ROUGH).dome([x, 0.64, z], [0.37, 0.10, 0.37], 14);
            }
            // A glass roof on a shed for the algae, and heaps of ripe soil.
            hall(s, [-0.55, 0.1, -0.52], [1.45, 0.62, 0.55], BRICK, BRASS);
            s.paint(BLUE_GLASS).gable([-0.55, 0.72, -0.52], [1.55, 0.34, 0.66]);
            windows(s, 2, [-0.55, 0.28, -0.795], 3, 0.42, [0.22, 0.26]);
            s.paint(HUMUS).of(ROUGH).dome([0.62, 0.1, -0.50], [0.36, 0.32, 0.30], 12).dome([1.05, 0.1, -0.56], [0.24, 0.20, 0.22], 10);
            s.paint(WOOD).tube([0.70, 0.30, -0.42], [0.95, 0.72, -0.30], 0.018, 0.018, 5);
            s.paint(COPPER).tube([-1.20, 0.72, -0.52], [-1.20, 0.95, -0.10], 0.04, 0.04, 8).tube([-1.20, 0.95, -0.10], [-0.95, 0.90, 0.28], 0.04, 0.04, 8);
            lantern(s, [1.30, 0.1, 0.80]);
        }
    }
}

pub(super) fn moving(s: &mut Shape, kind: Kind, t: f32, progress: f32) {
    match kind {
        Kind::Grabber => {
            // Down with an open claw, up with a boulder, round to the pen.
            let down = smooth(0.0, 0.25, progress) * (1.0 - smooth(0.32, 0.55, progress));
            let over = smooth(0.55, 0.75, progress) * (1.0 - smooth(0.85, 1.0, progress));
            let full = (0.28..0.80).contains(&progress);
            s.within(mul(&moved([-0.25, 0.76, -0.25]), &turned(1, 2.35 - over * 3.1)), |s| {
                s.paint(IRON).of(PLATE).post([0.0; 3], 0.07, 0.36, 16);
                s.paint(BOILER).block([-0.18, 0.07, 0.0], [0.42, 0.40, 0.44]);
                s.paint(WINDOW).block([0.035, 0.20, 0.0], [0.02, 0.18, 0.26]);
                s.paint(COPPER_ROOF).taper([-0.18, 0.47, 0.0], [0.50, 0.12, 0.52], 0.5);
                let head = [1.30, 1.05, 0.0];
                s.paint(IRON);
                for z in [-0.12, 0.12] {
                    s.tube([0.05, 0.10, z], [head[0], head[1], z * 0.3], 0.035, 0.025, 6);
                }
                for i in 1..5 {
                    let k = i as f32 / 5.0;
                    let p = [mix(0.05, head[0], k), mix(0.10, head[1], k)];
                    s.paint(BRASS).tube([p[0], p[1], -0.12 * (1.0 - k * 0.7)], [p[0], p[1], 0.12 * (1.0 - k * 0.7)], 0.014, 0.014, 5);
                }
                s.paint(COAL).tube([-0.18, 0.60, 0.0], head, 0.010, 0.010, 4);
                s.within(mul(&moved(head), &turned(2, t * 2.5)), |s| { s.paint(BRASS).gear(0.11, 0.05, 9); });
                let y = head[1] - 0.45 - 1.30 * down;
                let x = head[0] + 0.10;
                s.paint(COAL).tube([x, head[1], 0.0], [x, y, 0.0], 0.012, 0.012, 4);
                s.paint(STEEL).post([x, y - 0.06, 0.0], 0.10, 0.07, 10);
                let wide = if full { 0.16 } else { 0.25 };
                for k in 0..4 {
                    s.within(mul(&moved([x, y, 0.0]), &turned(1, k as f32 * PI / 2.0 + 0.4)), |s| { s.paint(STEEL).tube([0.05, -0.03, 0.0], [wide, -0.16, 0.0], 0.024, 0.020, 5).tube([wide, -0.16, 0.0], [wide * 0.4, -0.33, 0.0], 0.020, 0.008, 5); });
                }
                if full {
                    s.paint(RUBBLE).of(ROCK).ball([x, y - 0.20, 0.0], [0.15, 0.13, 0.14], 7);
                }
            });
        }
        Kind::Crusher => {
            // Two flywheels, and the jaws that shake the rubble down.
            for (z, k) in [(0.56, 1.0), (-0.86, 1.0)] {
                s.within(mul(&moved([-0.95, 0.52, z]), &turned(2, t * 2.4 * k)), |s| { s.paint(IRON).wheel(0.34, 0.07, 6); });
            }
            s.within(mul(&moved([-0.48, 0.60, 0.57]), &turned(2, -t * 4.8)), |s| { s.paint(BRASS).gear(0.16, 0.06, 10); });
            for (x, z, r, a) in [(-0.38, -0.16, 0.16, 0.0), (-0.16, -0.10, 0.11, 2.0), (-0.58, -0.14, 0.12, 4.0)] {
                s.paint(RUBBLE).of(ROCK).ball([x, 1.50 + 0.025 * sin(t * 19.0 + a), z], [r, r * 0.8, r], 6);
            }
            // A stone slides out of the chute.
            let k = smooth(0.55, 1.0, progress);
            if k > 0.0 && k < 1.0 {
                s.paint(STONE).of(ASHLAR).block([mix(0.72, 0.98, k), mix(0.40, 0.58, k), -0.12], [0.20, 0.14, 0.20]);
            }
        }
        _ => {
            for (i, ([x, z], _)) in VATS.into_iter().enumerate() {
                s.within(mul(&moved([x, 0.72, z]), &turned(1, t * 0.7 + i as f32 * 1.3)), |s| {
                    s.paint(IRON).post([0.0; 3], 0.34, 0.025, 8).paint(BRASS).block([0.0, 0.05, 0.0], [0.64, 0.035, 0.05]);
                    for a in [-0.28, 0.28] {
                        s.paint(WOOD).block([a, -0.06, 0.0], [0.05, 0.14, 0.09]);
                    }
                });
            }
            s.paint(IRON).tube([-1.25, 1.06, 0.28], [1.05, 1.06, 0.28], 0.028, 0.028, 8);
            for (x, _) in VATS.map(|v| (v.0[0], 0)) {
                s.within(mul(&moved([x + 0.07, 1.06, 0.28]), &mul(&turned(1, PI / 2.0), &turned(2, t * 0.9))), |s| { s.paint(BRASS).gear(0.10, 0.04, 9); });
            }
            s.paint(IRON).tube([-1.25, 0.1, 0.28], [-1.25, 1.08, 0.28], 0.03, 0.03, 6).tube([1.18, 0.1, 0.28], [1.05, 1.08, 0.28], 0.03, 0.03, 6);
        }
    }
}

pub(super) fn vents(kind: Kind) -> &'static [(V3, bool)] {
    match kind {
        Kind::Crusher => &[([-0.90, 2.05, -0.62], true)],
        Kind::Composter => &[([0.75, 0.95, 0.28], false)],
        _ => &[],
    }
}
