//! The little island fairground, the nursery with the tethered balloon,
//! and a school where the clock above the gate keeps island time.

use super::buildings::{door, hall, lantern, windows};
use super::motion::{Age, Deed, Pose};
use super::shape::*;
use super::{actors, ornaments, skin};
use crate::math::*;

const RED: Paint = [0.73, 0.185, 0.115, 0.13];
const JADE: Paint = [0.10, 0.42, 0.405, 0.34];
const CREAM: Paint = [0.86, 0.715, 0.49, 0.06];
const OCHRE: Paint = [0.91, 0.54, 0.11, 0.20];
const SWING: V3 = [-0.78, 1.13, 0.0];
const ROUNDABOUT: V3 = [0.64, 0.19, 0.0];

/// The moving seat and roof are also included in the building palette.
pub(super) fn playground(s: &mut Shape) {
    s.paint([0.40, 0.47, 0.22, 0.0])
        .of(skin::GRASS)
        .block([0.0, 0.12, 0.0], [2.87, 0.025, 1.87]);
    s.paint(CANVAS).block([-0.78, 0.145, 0.0], [1.12, 0.012, 1.55]);
    s.paint(IRON).post([0.64, 0.145, 0.0], 0.045, 0.64, 18);
    // Two A frames carry the axle. Leave room for the seat in both directions.
    for x in [-1.25, -0.31] {
        for z in [-0.42, 0.42] {
            s.paint(DARK_WOOD).tube([x, 0.15, z], [x, SWING[1], 0.0], 0.048, 0.038, 6);
            s.paint(BRASS).post([x, 0.15, z], 0.10, 0.064, 6);
        }
        s.paint(COPPER).block([x, 0.55, 0.0], [0.046, 0.05, 0.51]);
        s.paint(BRASS).ball([x, SWING[1], 0.0], [0.087; 3], 6);
    }
    s.paint(JADE).tube([-1.36, SWING[1], 0.0], [-0.2, SWING[1], 0.0], 0.055, 0.055, 7);
    // A low rail keeps the waiting crowd off the spinning deck.
    s.paint(DARK_WOOD).block([0.0, 0.32, -0.88], [2.78, 0.045, 0.05]);
    for i in 0..7 {
        let x = (i - 3) as f32 * 0.46;
        s.paint(BRASS).post([x, 0.14, -0.88], 0.25, 0.035, 5);
    }
}

/// A child facing the direction of the ride, with knees bent over the seat edge.
fn rider(s: &mut Shape, at: V3, child: u32, time: f32) {
    if s.far() {
        return;
    }
    let pose = Pose {
        deed: Deed::Sit(1.0),
        age: Age::Child,
        time,
        ..Pose::STILL
    };
    s.within(mul(&moved(at), &turned(1, -PI / 2.0)), |s| actors::act(s, 1, child, &pose));
}

pub(super) fn rides(s: &mut Shape, time: f32, occupied: bool) {
    let swing = if occupied { 0.62 * sin(2.6 * time) } else { 0.0 };
    s.within(mul(&moved(SWING), &turned(0, swing)), |s| {
        for x in [-0.19, 0.19] {
            s.paint(BRASS).post([x, -0.72, 0.0], 0.72, 0.013, 5);
        }
        s.paint(RED).block([0.0, -0.75, 0.0], [0.43, 0.04, 0.21]);
        if occupied {
            rider(s, [0.0, -0.79, 0.02], 93, time);
        }
    });

    let angle = if occupied { time * 0.84 } else { 0.0 };
    s.within(mul(&moved(ROUNDABOUT), &turned(1, angle)), |s| {
        s.paint(WOOD).post([0.0; 3], 0.08, 0.68, 18);
        s.paint(BRASS)
            .ring([0.0, 0.064, 0.0], 0.67, 0.026, 18)
            .post([0.0, 0.08, 0.0], 1.02, 0.07, 8);
        for i in 0..4 {
            s.within(turned(1, i as f32 * PI / 2.0), |s| {
                // A suspended rocking horse moves with its own rider.
                let bob = if occupied { 0.055 * sin(2.8 * time + i as f32 * PI) } else { 0.0 };
                let y = 0.35 + bob;
                s.paint(BRASS).post([0.51, 0.08, 0.0], 0.89, 0.016, 5);
                s.paint(if i % 2 == 0 { JADE } else { RED });
                s.block([0.42, y, 0.0], [0.15, 0.10, 0.31]);
                s.tube([0.42, y + 0.04, 0.11], [0.42, y + 0.20, 0.15], 0.055, 0.038, 5);
                s.paint(CREAM).block([0.42, y + 0.16, 0.19], [0.09, 0.09, 0.14]);
                if !s.far() {
                    for z in [-0.11, 0.11] {
                        s.paint(DARK_WOOD).post([0.42, y - 0.09, z], 0.10, 0.027, 5);
                    }
                    s.paint(LEATHER).block([0.42, y + 0.10, -0.015], [0.165, 0.024, 0.14]);
                    if occupied && i == 0 {
                        rider(s, [0.42, y + 0.045, 0.0], 32, time);
                    }
                }
            });
        }
        // Striped conical canopy, with a brass skirt and a lantern on the hub.
        for j in 0..12 {
            let rim = |i: i32| {
                let a = TAU * i as f32 / 12.0;
                [sin(a) * 0.73, 0.93, cos(a) * 0.73]
            };
            let top = [0.0, 1.24, 0.0];
            let (a, b) = (rim(j), rim(j + 1));
            let normal = normalize(cross(sub(a, top), sub(b, top)));
            s.paint(if j % 2 == 0 { RED } else { CREAM })
                .of(skin::CLOTH)
                .tri([top, a, b], [normal; 3]);
            s.paint(BRASS).tube(a, b, 0.025, 0.025, 5);
        }
        s.paint(BRASS).post([0.0, 1.19, 0.0], 0.13, 0.035, 6);
        s.paint(LAMP).ball([0.0, 1.32, 0.0], [0.064; 3], 6);
    });
}

pub(super) fn kindergarten(s: &mut Shape) {
    hall(s, [-0.34, 0.12, -0.27], [1.86, 0.86, 1.14], CREAM, JADE);
    s.paint(JADE).of(skin::SHINGLE).gable([-0.34, 0.98, -0.27], [2.05, 0.51, 1.33]);
    door(s, 0, [-0.34, 0.12, 0.30]);
    for x in [-0.94, 0.26] {
        windows(s, 0, [x, 0.31, 0.30], 1, 0.45, [0.36, 0.40]);
    }
    windows(s, 2, [-0.34, 0.33, -0.84], 4, 0.43, [0.24, 0.38]);
    windows(s, 3, [-1.27, 0.33, -0.27], 2, 0.46, [0.24, 0.38]);
    // An abacus in the gable, with five coloured counters on each rod.
    for (j, colour) in [RED, OCHRE, JADE].into_iter().enumerate() {
        let y = 1.02 + j as f32 * 0.105;
        s.paint(BRASS).tube([0.58, y, -0.59], [0.58, y, 0.05], 0.012, 0.012, 5);
        for i in 0..5 {
            let z = -0.51 + 0.085 * i as f32 + if i > j { 0.13 } else { 0.0 };
            s.paint(colour).ball([0.59, y, z], [0.044; 3], 6);
        }
    }
    // The children have anchored their first airship beside the nursery.
    let x = 1.02;
    s.paint(WOOD).taper([x, 0.45, -0.19], [0.30, 0.20, 0.32], 1.16);
    s.paint(BRASS).block([x, 0.63, -0.19], [0.38, 0.035, 0.39]);
    for i in 0..6 {
        let a = TAU * i as f32 / 6.0;
        let rope = |y, r| [x + sin(a) * r, y, -0.19 + cos(a) * r];
        s.paint(IRON).tube(rope(0.13, 0.29), rope(0.46, 0.13), 0.012, 0.012, 4);
        s.paint(BRASS).tube(rope(0.65, 0.18), rope(1.28, 0.35), 0.012, 0.012, 4);
    }
    s.paint(RED).of(skin::CLOTH).ball([x, 1.35, -0.19], [0.39, 0.52, 0.39], 12);
    s.paint(CREAM)
        .of(skin::CLOTH)
        .cap([x, 1.35, -0.19], [0.395, 0.52, 0.395], 12, 2, -0.23, 0.23);
    s.paint(BRASS)
        .ring([x, 1.35, -0.19], 0.40, 0.018, 12)
        .post([x, 1.85, -0.19], 0.08, 0.05, 6);
    for (j, colour) in [OCHRE, RED, JADE].into_iter().enumerate() {
        let x = -1.18 + j as f32 * 0.24;
        s.paint(colour).block([x, 0.12, 0.71], [0.21; 3]);
        s.paint(BRASS).block([x, 0.31, 0.71], [0.09, 0.05, 0.09]);
    }
}

const TOWER: V3 = [0.0, 1.14, 0.54];
const SCALE: f32 = 0.84;

pub(super) fn school(s: &mut Shape) {
    hall(s, [0.0, 0.12, -0.33], [2.51, 1.30, 1.74], BRICK, DARK_WOOD);
    s.paint(VERDIGRIS).of(skin::SHINGLE).gable([0.0, 1.42, -0.33], [2.74, 0.60, 1.90]);
    s.paint(BRASS).tube([-1.37, 2.02, -0.33], [1.37, 2.02, -0.33], 0.032, 0.032, 8);
    // Drains run from the roof to the planters under the tall windows.
    for (side, sign) in [(1, 1.0), (3, -1.0)] {
        s.paint(COPPER).post([1.22 * sign, 0.18, 0.63], 1.24, 0.035, 6);
        s.paint(WOOD).block([0.84 * sign, 0.12, 0.66], [0.76, 0.14, 0.20]);
        s.paint(LEAVES).block([0.84 * sign, 0.26, 0.66], [0.71, 0.08, 0.18]);
        for y in [0.31, 0.83] {
            windows(s, side, [sign * 1.255, y, -0.33], 3, 0.48, [0.26, 0.36]);
            windows(s, 0, [sign * 0.85, y, 0.54], 2, 0.40, [0.24, 0.36]);
        }
    }
    windows(s, 2, [0.0, 0.31, -1.20], 5, 0.46, [0.24, 0.43]);
    // The projecting vestibule carries a clock that can be read from the yard.
    hall(s, [0.0, 0.12, 0.68], [0.76, 1.83, 0.65], PLASTER, BRASS);
    s.paint(BRASS).taper([0.0, 1.94, 0.68], [0.91, 0.20, 0.91], 0.68);
    door(s, 0, [0.0, 0.24, 1.005]);
    for i in 0..3 {
        s.paint(STONE).block(
            [0.0, 0.12 + 0.04 * i as f32, 1.19 - 0.06 * i as f32],
            [0.72, 0.04, 0.36 - 0.12 * i as f32],
        );
    }
    s.within(mul(&moved(TOWER), &sized([SCALE; 3])), ornaments::clock);
    for x in [-1.09, 1.09] {
        lantern(s, [x, 0.12, 1.23]);
    }
}

pub(super) fn hands(s: &mut Shape, seconds: f32) {
    s.within(mul(&moved(TOWER), &sized([SCALE; 3])), |s| ornaments::hands(s, seconds));
}
