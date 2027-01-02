//! The sheds of the excavators, the weir and the great screw.

use super::buildings::*;
use super::dials::{mounted, Dial};
use super::shape::*;
use super::skin::*;
use crate::math::*;
use crate::rules::Kind;

pub(super) fn model(s: &mut Shape, kind: Kind) {
    match kind {
        Kind::Digger | Kind::Dredger => {
            // An open shed at the back, in front the yard where the machine waits.
            hall(s, [-0.85, 0.1, -0.05], [1.05, 0.95, 1.55], BRICK, DARK_WOOD);
            let roof = if kind == Kind::Digger { SHEET_ROOF } else { COPPER_ROOF };
            s.paint(roof).within(mul(&moved([-0.85, 1.05, -0.05]), &turned(1, PI / 2.0)), |s| { s.gable([0.0; 3], [1.75, 0.52, 1.25]); });
            windows(s, 3, [-1.375, 0.42, -0.05], 3, 0.46, [0.24, 0.34]);
            windows(s, 0, [-0.85, 0.42, 0.73], 1, 1.0, [0.30, 0.38]);
            door(s, 1, [-0.32, 0.1, -0.45]);
            s.paint(STONE).of(COBBLE).block([0.55, 0.08, 0.05], [1.75, 0.03, 1.75]);
            stack(s, [-1.05, 1.2, -0.55], 0.85, 0.10, BRICK);
            mounted(s, Dial::Load, 1, [-0.32, 0.72, 0.30], 0.11);
            for x in [0.1, 1.35] {
                s.paint(IRON).block([x, 0.1, -0.88], [0.08, 0.95, 0.08]);
            }
            if kind == Kind::Digger {
                // A gantry with a spare bucket, and a heap of earth.
                s.paint(IRON).block([0.72, 1.02, -0.88], [1.42, 0.09, 0.10]).paint(COAL).tube([0.62, 1.04, -0.88], [0.62, 0.72, -0.88], 0.012, 0.012, 4);
                s.paint(BRASS).of(PLATE).taper([0.62, 0.48, -0.88], [0.26, 0.24, 0.24], 1.2);
                s.paint([0.33, 0.25, 0.18, 0.0]).of(ROUGH).dome([1.15, 0.1, -0.52], [0.30, 0.26, 0.28], 10);
            } else {
                // Buckets of the chain in a row, a mast with a flag of brass.
                s.paint(DARK_WOOD).block([0.72, 0.42, -0.86], [1.30, 0.05, 0.22]);
                for i in 0..5 {
                    s.paint(BRASS).of(PLATE).taper([0.22 + i as f32 * 0.25, 0.47, -0.86], [0.17, 0.13, 0.18], 1.25);
                }
                s.paint([0.13, 0.24, 0.24, 0.6]).of(PLAIN).block([1.05, 0.1, -0.52], [0.55, 0.04, 0.30]).paint(STONE).block([1.05, 0.1, -0.35], [0.62, 0.09, 0.06]).block([1.05, 0.1, -0.69], [0.62, 0.09, 0.06]);
            }
            lantern(s, [1.35, 0.1, 0.85]);
        }
        Kind::Miller => {
            // A round engine house of iron with a gate as wide as the mill.
            hall(s, [-0.75, 0.1, -0.1], [1.35, 1.15, 1.50], SOOT_BRICK, BRASS);
            saw_roof(s, [-0.75, 1.25, -0.1], [1.45, 0.42, 1.62], 2);
            windows(s, 3, [-1.425, 0.50, -0.1], 3, 0.44, [0.24, 0.42]);
            s.within(mul(&moved([-0.06, 0.62, 0.05]), &turned(1, PI / 2.0)), |s| {
                s.paint(COAL).tube([0.0, 0.0, -0.02], [0.0, 0.0, 0.02], 0.44, 0.44, 20).paint(BRASS).within(turned(0, PI / 2.0), |s| { s.ring([0.0; 3], 0.45, 0.05, 20); });
            });
            s.paint(STONE).of(COBBLE).block([0.65, 0.08, 0.05], [1.55, 0.03, 1.75]);
            stack(s, [-1.15, 1.5, -0.55], 0.95, 0.12, SOOT_BRICK);
            kettle(s, [-0.45, 1.25, -0.55], 0.20, 0.38, BOILER);
            // Worn rings of the mill lean on the wall.
            for (x, r, a) in [(0.55, 0.28, 0.30), (0.98, 0.20, 0.38)] {
                s.within(mul(&moved([x, 0.1 + r, -0.80]), &turned(0, -a)), |s| { s.paint(STEEL).gear(r, 0.07, 14); });
            }
            s.paint([0.42, 0.40, 0.37, 0.0]).of(ROCK).ball([1.28, 0.16, -0.60], [0.20, 0.16, 0.18], 7).ball([1.32, 0.14, -0.28], [0.13, 0.11, 0.12], 6);
            mounted(s, Dial::Load, 0, [-0.30, 0.95, 0.65], 0.12);
            lantern(s, [1.35, 0.1, 0.85]);
        }
        Kind::Weir => {
            // Two gates between three towers, each with a spindle.
            s.paint(STONE).of(ASHLAR).block([0.0, 0.0, 0.0], [1.90, 0.22, 0.80]);
            for x in [-0.80, 0.0, 0.80] {
                s.paint(STONE).of(ASHLAR).block([x, 0.2, 0.0], [0.26, 0.75, 0.62]);
                s.paint(BRASS).block([x, 0.95, 0.0], [0.32, 0.05, 0.68]).paint(COPPER_ROOF).taper([x, 1.0, 0.0], [0.32, 0.22, 0.60], 0.1);
            }
            for x in [-0.40, 0.40] {
                s.paint(IRON).of(PLATE).block([x, 0.22, 0.05], [0.54, 0.50, 0.06]).paint(BRASS).block([x, 0.44, 0.05], [0.56, 0.05, 0.09]);
                s.paint(STEEL).post([x, 0.70, 0.05], 0.42, 0.025, 8);
            }
            s.paint(IRON).block([0.0, 0.92, 0.05], [1.62, 0.05, 0.14]);
            mounted(s, Dial::Load, 0, [0.0, 0.62, 0.30], 0.10);
            s.paint(LAMP).ball([0.0, 1.27, 0.0], [0.05, 0.06, 0.05], 8);
        }
        _ => {
            // The screw lies in its trough, beside it the engine that is dynamo as well.
            s.paint(STONE).of(ASHLAR).block([0.0, 0.0, 0.0], [1.80, 0.18, 1.80]);
            s.within(mul(&moved([-0.05, 0.72, 0.42]), &turned(2, 0.48)), |s| {
                s.paint(WOOD);
                for (y, z) in [(-0.34, 0.0), (-0.28, 0.20), (-0.28, -0.20), (-0.14, 0.33), (-0.14, -0.33)] {
                    s.block([0.0, y, z], [1.75, 0.05, 0.17]);
                }
                s.paint(BRASS);
                for x in [-0.72, 0.0, 0.72] {
                    s.block([x, -0.40, 0.0], [0.06, 0.07, 0.50]);
                }
            });
            for (x, h) in [(-0.65, 0.12), (0.68, 0.72)] {
                s.paint(IRON).block([x, 0.15, 0.22], [0.08, h, 0.08]).block([x, 0.15, 0.62], [0.08, h, 0.08]);
            }
            hall(s, [0.25, 0.18, -0.42], [1.05, 0.72, 0.72], BRICK, BRASS);
            s.paint(COPPER_ROOF).gable([0.25, 0.90, -0.42], [1.22, 0.36, 0.90]);
            windows(s, 2, [0.25, 0.40, -0.78], 2, 0.45, [0.22, 0.28]);
            s.paint(COPPER).tube([-0.55, 0.45, -0.66], [-0.55, 0.45, -0.18], 0.24, 0.24, 16).paint(BRASS).tube([-0.55, 0.45, -0.70], [-0.55, 0.45, -0.66], 0.18, 0.18, 14);
            s.paint(IRON).block([-0.55, 0.15, -0.42], [0.40, 0.12, 0.50]);
            mounted(s, Dial::Load, 3, [-0.28, 0.62, -0.42], 0.10);
            s.paint(PLASTER).ball([0.62, 1.32, -0.42], [0.06, 0.09, 0.06], 8);
        }
    }
}

pub(super) fn moving(s: &mut Shape, kind: Kind, t: f32, light: f32) {
    match kind {
        Kind::Miller => {
            s.within(mul(&moved([-0.30, 0.55, 0.68]), &turned(2, t * 1.2)), |s| { s.paint(BRASS).gear(0.20, 0.05, 12); });
            s.within(mul(&moved([-0.58, 0.50, 0.68]), &turned(2, -t * 2.2)), |s| { s.paint(COPPER).gear(0.11, 0.05, 7); });
        }
        Kind::Digger | Kind::Dredger => {
            s.within(mul(&moved([-1.10, 0.55, 0.76]), &turned(2, t)), |s| { s.paint(BRASS).gear(0.16, 0.05, 10); });
        }
        Kind::Weir => {
            for x in [-0.40, 0.40] {
                s.within(mul(&moved([x, 1.12, 0.05]), &turned(1, t * 0.15)), |s| { s.paint(BRASS).ring([0.0; 3], 0.13, 0.018, 14).block([0.0, -0.01, 0.0], [0.24, 0.02, 0.025]).block([0.0, -0.01, 0.0], [0.025, 0.02, 0.24]); });
            }
        }
        _ => {
            let run = t * 1.6 * light;
            s.within(mul(&moved([-0.05, 0.72, 0.42]), &turned(2, 0.48)), |s| {
                s.paint(IRON).tube([-0.92, 0.0, 0.0], [0.92, 0.0, 0.0], 0.055, 0.055, 8);
                // One thread, piece by piece around its shaft.
                let n = if s.far() { 24 } else { 56 };
                let at = |i: usize, r: f32| { let a = i as f32 / n as f32 * TAU * 4.0 + run; [-0.84 + 1.68 * i as f32 / n as f32, cos(a) * r, sin(a) * r] };
                s.paint(BRASS).of(PLATE);
                for i in 0..n {
                    let (a, b, c, d) = (at(i, 0.05), at(i, 0.27), at(i + 1, 0.27), at(i + 1, 0.05));
                    s.quad([a, b, c, d]).quad([d, c, b, a]);
                }
            });
            s.within(mul(&moved([-0.55, 0.45, -0.74]), &turned(2, run * 2.0)), |s| { s.paint(BRASS).gear(0.20, 0.05, 12); });
        }
    }
}

pub(super) fn vents(kind: Kind) -> &'static [(V3, bool)] {
    match kind {
        Kind::Digger | Kind::Dredger => &[([-1.05, 2.1, -0.55], true)],
        Kind::Miller => &[([-1.15, 2.5, -0.55], true), ([-0.45, 1.85, -0.55], false)],
        _ => &[],
    }
}
