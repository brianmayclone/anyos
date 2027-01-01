//! The depot: a warehouse of bricks with two floors, open gates, cranes on
//! its walls, a roof of old copper and the steam pipes that drive it all.
//! Its yard lies towards +z, carts wait there.

use super::buildings::{crate_box, gauge, hall, stack, windows};
use super::shape::*;
use super::ship::cable;
use super::skin;
use crate::math::*;

/// Width, depth and middle of the house, and where its front is.
const W: f32 = 2.6;
const D: f32 = 1.95;
const Z: f32 = -0.42;
const FRONT: f32 = Z + D / 2.0;
/// Upper floor and eaves.
const FLOOR: f32 = 0.84;
const EAVES: f32 = 1.76;
const RISE: f32 = 0.62;
/// Middle of the gates, half as wide as they are open, and how high.
const GATES: [f32; 2] = [-0.62, 0.62];
const HALF: f32 = 0.25;
const HIGH: f32 = 0.60;
/// How deep one can look into them.
const DEEP: f32 = 0.55;
/// Foot of the crane at the corner.
const CRANE: V3 = [-W / 2.0, 1.02, FRONT + 0.05];

/// A pipe with round corners and collars where its pieces meet.
fn pipe(s: &mut Shape, way: &[V3], r: f32) {
    s.paint(COPPER);
    if !s.fine {
        return cable(s, way, r, 4);
    }
    cable(s, way, r, 8);
    for p in &way[1..way.len() - 1] {
        s.ball(*p, [r * 1.12; 3], 8);
    }
    if s.far() {
        return;
    }
    s.paint(BRASS);
    for w in way.windows(2) {
        let long = length(sub(w[1], w[0]));
        let along = scale(sub(w[1], w[0]), 1.0 / long.max(1e-4));
        for at in [r * 1.6, long - r * 1.6] {
            if long > r * 5.0 {
                let p = add(w[0], scale(along, at));
                s.tube(sub(p, scale(along, r * 0.3)), add(p, scale(along, r * 0.3)), r * 1.35, r * 1.35, 8);
            }
        }
    }
}

fn barrel(s: &mut Shape, at: V3, r: f32, h: f32) {
    if !s.fine {
        s.paint(WOOD).tube(at, above(at, h), r, r, 6);
        return;
    }
    s.paint(WOOD).lathe(at, &[[0.0, r * 0.82], [h * 0.25, r * 0.96], [h * 0.5, r], [h * 0.75, r * 0.96], [h, r * 0.82], [h - 0.012, r * 0.76], [h - 0.012, 0.0]], 8, false);
    s.paint(IRON).of(skin::BRUSHED);
    for k in [0.1, 0.32, 0.68, 0.9] {
        let q = r * (1.0 - 0.72 * (k - 0.5) * (k - 0.5)) + 0.003;
        s.lathe([at[0], at[1] + h * k - 0.008, at[2]], &[[0.0, q], [0.016, q]], 8, false);
    }
}

/// A crate of boards with a frame and a brace on each side.
fn chest(s: &mut Shape, at: V3, [w, h, d]: V3, turn: f32) {
    s.within(mul(&moved(at), &turned(1, turn)), |s| {
        s.paint(WOOD).block([0.0; 3], [w, h, d]);
        s.paint(DARK_WOOD);
        if !s.fine || s.far() {
            s.block([0.0, h * 0.42, 0.0], [w * 1.04, h * 0.14, d * 1.04]);
            return;
        }
        let b = 0.026;
        for y in [0.0, h - b] {
            s.block([0.0, y, 0.0], [w + 0.014, b, d + 0.014]);
        }
        for (x, z) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
            s.block([x * (w - b) / 2.0, 0.0, z * (d - b) / 2.0], [b + 0.014, h, b + 0.014]);
        }
        for (side, long, out) in [(0.0, w, d), (PI, w, d), (PI / 2.0, d, w), (-PI / 2.0, d, w)] {
            s.within(mul(&turned(1, side), &moved([0.0, h / 2.0, out / 2.0])), |s| {
                let l = sqrt(long * long + h * h) - 0.03;
                s.within(turned(2, atan2(h, long)), |s| { s.block([0.0, -b / 2.0, 0.0], [l, b, 0.012]); });
            });
        }
    });
}

/// A lamp below a shade on a bent arm, on a wall that looks to +z.
fn arm_lamp(s: &mut Shape, at: V3) {
    s.within(moved(at), |s| {
        s.paint(IRON);
        cable(s, &[[0.0, 0.0, 0.0], [0.0, 0.07, 0.05], [0.0, 0.07, 0.12], [0.0, 0.03, 0.15]], 0.008, 5);
        s.paint(VERDIGRIS).lathe([0.0, -0.02, 0.15], &[[0.0, 0.055], [0.03, 0.035], [0.055, 0.012]], 8, false);
        s.paint(LAMP).ball([0.0, -0.025, 0.15], [0.026; 3], 8);
    });
}

/// Two wings of boards that stand open, and what lies behind them.
fn gate(s: &mut Shape, x: f32) {
    let y = 0.1;
    for side in [-1.0f32, 1.0] {
        s.within(mul(&moved([x + side * HALF, y, FRONT + 0.03]), &turned(1, side * -0.32)), |s| {
            let (w, c) = (HALF - 0.01, side * HALF / 2.0);
            s.paint(WOOD).block([c, 0.0, 0.0], [w, HIGH, 0.03]);
            if !s.fine {
                return;
            }
            s.paint(DARK_WOOD);
            for at in [0.0, HIGH / 2.0 - 0.02, HIGH - 0.04] {
                s.block([c, at, 0.0], [w, 0.04, 0.052]);
            }
            for k in [-1.0, 1.0] {
                s.block([c + k * (w / 2.0 - 0.02), 0.0, 0.0], [0.04, HIGH, 0.052]);
            }
            if !s.far() {
                for (at, lean) in [(0.02, 1.0), (HIGH / 2.0, -1.0)] {
                    s.within(mul(&moved([c, at + HIGH / 4.0, 0.0]), &turned(2, side * lean * 0.86)), |s| { s.block([0.0, -0.015, 0.0], [0.30, 0.03, 0.044]); });
                }
                s.paint(IRON).of(skin::BRUSHED);
                for at in [0.09, HIGH - 0.11] {
                    s.block([side * 0.08, at, 0.0], [0.15, 0.022, 0.064]);
                }
            }
        });
    }
    // The beam above, and light on the wall at the back.
    s.paint(IRON).block([x, y + HIGH, FRONT + 0.01], [HALF * 2.0 + 0.12, 0.10, 0.07]);
    s.paint([0.62, 0.38, 0.20, 1.26]).of(skin::BRICKS).block([x, y, FRONT - DEEP + 0.01], [HALF * 2.0, HIGH, 0.02]);
    s.paint([0.50, 0.31, 0.18, 1.14]).of(skin::BRICKS);
    for side in [-1.0, 1.0] {
        s.block([x + side * HALF, y, FRONT - DEEP / 2.0 - 0.06], [0.014, HIGH, DEEP - 0.12]);
    }
    s.of(skin::PLANKS).block([x, y + 0.012, FRONT - DEEP / 2.0 - 0.04], [HALF * 2.0, 0.012, DEEP - 0.08]);
    s.paint([1.0, 0.80, 0.45, 1.95]).ball([x, y + HIGH - 0.09, FRONT - 0.22], [0.035; 3], 6);
    if s.fine {
        for (dx, dy, dz, k) in [(-0.17, 0.0, -0.40, 0.19), (0.03, 0.0, -0.42, 0.18), (-0.10, 0.19, -0.41, 0.16), (0.21, 0.0, -0.34, 0.15)] {
            chest(s, [x + dx, y + dy, FRONT + dz], [k; 3], 0.1 * (dx * 20.0));
        }
        arm_lamp(s, [x, y + HIGH + 0.19, FRONT + 0.03]);
    }
}

fn above([x, y, z]: V3, more: f32) -> V3 {
    [x, y + more, z]
}

/// The end of a roof as a wall of bricks with steps, a cover of copper, a
/// round window and a point. It looks to +z, `w` wide and `h` high.
fn gable_wall(s: &mut Shape, w: f32, h: f32, thick: f32, eye: f32) {
    let (a, t) = (w / 2.0, thick / 2.0);
    s.paint(BRICK).tri([[-a, 0.0, t], [a, 0.0, t], [0.0, h, t]], [[0.0, 0.0, 1.0]; 3]);
    s.tri([[a, 0.0, -t], [-a, 0.0, -t], [0.0, h, -t]], [[0.0, 0.0, -1.0]; 3]);
    let (long, lean) = (sqrt(a * a + h * h), atan2(h, a));
    for side in [0.0, PI] {
        s.within(turned(1, side), |s| {
            s.within(mul(&moved([-a, 0.0, 0.0]), &turned(2, lean)), |s| {
                s.paint(VERDIGRIS).block([long / 2.0, -0.01, 0.0], [long + 0.05, 0.045, thick + 0.07]);
            });
            // Steps of bricks below the cover, on both sides.
            if s.fine && !s.far() {
                let n = (long / 0.10) as usize;
                s.paint(SOOT_BRICK).of(skin::LIME);
                for k in 1..n {
                    let f = k as f32 / n as f32;
                    s.block([-a * (1.0 - f), h * f - 0.105, 0.0], [0.045, 0.06, thick + 0.045]);
                }
            }
        });
    }
    if !s.fine {
        s.paint(VERDIGRIS).taper([0.0, h - 0.01, 0.0], [0.08, 0.26, 0.08], 0.1);
        return;
    }
    s.paint(VERDIGRIS).lathe([0.0, h - 0.01, 0.0], &[[0.0, 0.055], [0.05, 0.05], [0.07, 0.025], [0.10, 0.045], [0.14, 0.03], [0.17, 0.010], [0.30, 0.0]], 8, true);
    if eye > 0.0 {
        s.within(mul(&moved([0.0, h * 0.40, t]), &turned(0, PI / 2.0)), |s| {
            s.paint(SOOT_BRICK).of(skin::LIME).ring([0.0; 3], eye + 0.02, 0.03, 14);
            s.paint(WINDOW).lathe([0.0, 0.012, 0.0], &[[0.0, eye], [0.0, 0.0]], 14, false);
        });
        s.paint(IRON).of(skin::BRUSHED).block([0.0, h * 0.40 - eye, t + 0.012], [0.012, eye * 2.0, 0.016]).block([0.0, h * 0.40 - 0.006, t + 0.012], [eye * 2.0, 0.012, 0.016]);
    }
}

fn walls(s: &mut Shape) {
    // Below, the front is only what stands between the gates.
    let high = FLOOR - 0.1;
    let back = D - DEEP;
    s.paint(BRICK).block([0.0, 0.1, FRONT - DEEP - back / 2.0], [W, high, back]);
    let edge = GATES[1] + HALF;
    for (lo, hi) in [(-W / 2.0, -edge), (-GATES[1] + HALF, GATES[1] - HALF), (edge, W / 2.0)] {
        s.block([(lo + hi) / 2.0, 0.1, FRONT - DEEP / 2.0], [hi - lo, high, DEEP]);
    }
    for x in GATES {
        s.block([x, 0.1 + HIGH, FRONT - DEEP / 2.0], [HALF * 2.0, high - HIGH, DEEP]);
        gate(s, x);
    }
    hall(s, [0.0, FLOOR, Z], [W, EAVES - FLOOR, D], BRICK, IRON);
    // A girder with rivets between the floors, posts and a foot of stone.
    s.paint(IRON).block([0.0, FLOOR - 0.04, Z], [W + 0.09, 0.085, D + 0.09]);
    for (x, z) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
        s.paint(IRON).block([x * W / 2.0, 0.1, Z + z * D / 2.0], [0.12, EAVES - 0.1, 0.12]);
        if s.fine && !s.far() {
            s.paint(BRASS);
            for k in 0..14 {
                let y = 0.2 + k as f32 * 0.115;
                s.ball([x * (W / 2.0 + 0.035), y, Z + z * (D / 2.0 + 0.061)], [0.011; 3], 4);
                s.ball([x * (W / 2.0 + 0.061), y, Z + z * (D / 2.0 + 0.035)], [0.011; 3], 4);
            }
        }
    }
    if s.fine {
        for (long, out, side) in [(W, D / 2.0, 0.0), (W, D / 2.0, PI), (D, W / 2.0, PI / 2.0), (D, W / 2.0, -PI / 2.0)] {
            s.within(mul(&moved([0.0, 0.0, Z]), &turned(1, side)), |s| {
                if !s.far() {
                    s.paint(BRASS);
                    for i in 0..(long / 0.13) as usize {
                        s.ball([(i as f32 + 0.5) * 0.13 - long / 2.0, FLOOR, out + 0.046], [0.012; 3], 4);
                    }
                }
                // Pillars between the windows.
                let at: &[f32] = if long == W { &[-0.80, -0.30, 0.30, 0.80] } else { &[-0.46, 0.0, 0.46] };
                for x in at {
                    s.paint(BRICK).block([*x, FLOOR + 0.04, out], [0.10, EAVES - FLOOR - 0.24, 0.06]);
                    if side != 0.0 {
                        s.block([*x, 0.1, out], [0.10, FLOOR - 0.12, 0.06]);
                    }
                }
            });
        }
        s.paint(STONE);
        for side in [-1.0, 1.0] {
            s.block([side * W / 2.0, 0.1, Z], [0.07, 0.07, D]);
        }
        s.block([0.0, 0.1, Z - D / 2.0], [W, 0.07, 0.07]);
    }
    let (low, up) = (0.27, FLOOR + 0.17);
    for x in [-0.80, 0.80] {
        windows(s, 0, [x + 0.25 * if x > 0.0 { 1.0 } else { -1.0 }, up, FRONT], 1, 1.0, [0.27, 0.46]);
        windows(s, 0, [x * 0.6875, up, FRONT], 1, 1.0, [0.27, 0.46]);
    }
    windows(s, 2, [0.0, up, Z - D / 2.0], 5, 0.54, [0.25, 0.46]);
    if s.fine {
        windows(s, 2, [0.0, low, Z - D / 2.0], 5, 0.54, [0.25, 0.38]);
    }
    for (side, x) in [(1, W / 2.0), (3, -W / 2.0)] {
        windows(s, side, [x, up, Z], 4, 0.46, [0.24, 0.46]);
    }
    windows(s, 3, [-W / 2.0, low, Z], 4, 0.46, [0.24, 0.38]);
    // Two of them make room for the winch on the other side.
    windows(s, 1, [W / 2.0, low, Z - 0.46], 2, 0.46, [0.24, 0.38]);
}

fn roof(s: &mut Shape) {
    s.paint(VERDIGRIS).gable([0.0, EAVES, Z], [W - 0.04, RISE, D + 0.22]);
    for side in [-1.0, 1.0] {
        s.within(mul(&moved([side * (W / 2.0 + 0.01), EAVES - 0.02, Z]), &turned(1, side * PI / 2.0)), |s| gable_wall(s, D + 0.24, RISE + 0.09, 0.12, 0.12));
        for z in [-1.0, 1.0] {
            let at = [side * (W / 2.0 + 0.01), EAVES - 0.06, Z + z * (D / 2.0 + 0.04)];
            s.paint(BRICK).block(at, [0.19, 0.24, 0.19]);
            s.paint(STONE).block(above(at, 0.24), [0.23, 0.035, 0.23]);
            s.paint(VERDIGRIS).ball(above(at, 0.33), [0.07; 3], 6);
        }
    }
    // The lantern on the ridge: blinds, light behind them, and hoods that turn
    // the wind away.
    let y = EAVES + RISE - 0.18;
    s.paint(VERDIGRIS).block([0.0, y, Z], [1.9, 0.30, 0.46]);
    s.gable([0.0, y + 0.31, Z], [2.02, 0.17, 0.62]);
    for z in [-1.0, 1.0] {
        s.paint(WINDOW).block([0.0, y + 0.19, Z + z * 0.225], [1.78, 0.085, 0.02]);
        s.paint(IRON).of(skin::BRUSHED);
        for i in 0..if s.fine { 16 } else { 5 } {
            let n = if s.fine { 15.0 } else { 4.0 };
            s.block([i as f32 / n * 1.78 - 0.89, y + 0.18, Z + z * 0.232], [0.02, 0.105, 0.02]);
        }
    }
    for x in if s.fine { [-0.55, 0.30].iter() } else { [].iter() } {
        let at = [*x, y + 0.42, Z];
        s.paint(VERDIGRIS).lathe(at, &[[0.0, 0.07], [0.12, 0.06], [0.12, 0.10], [0.15, 0.10], [0.21, 0.03], [0.26, 0.0]], 10, false);
    }
    // The house of the hoist looks out of the roof.
    let front = FRONT + 0.04;
    s.paint(BRICK).block([0.0, EAVES - 0.06, front - 0.35], [0.60, 0.34, 0.70]);
    s.within(mul(&moved([0.0, EAVES + 0.28, front - 0.52]), &turned(1, PI / 2.0)), |s| { s.paint(VERDIGRIS).gable([0.0; 3], [1.0, 0.26, 0.76]); });
    s.within(moved([0.0, EAVES + 0.26, front - 0.03]), |s| gable_wall(s, 0.78, 0.32, 0.10, 0.0));
    // Its doors stand open, there is light inside.
    s.paint([0.17, 0.10, 0.06, 1.25]).of(skin::PLANKS).block([0.0, EAVES - 0.02, front - 0.02], [0.28, 0.34, 0.05]);
    chest(s, [-0.05, EAVES - 0.02, front + 0.005], [0.13, 0.12, 0.07], 0.0);
    s.paint(LAMP).ball([0.05, EAVES + 0.25, front + 0.03], [0.026; 3], 8);
    s.paint(IRON).block([0.0, EAVES + 0.32, front], [0.36, 0.045, 0.06]).block([0.0, EAVES - 0.07, front + 0.05], [0.50, 0.035, 0.16]);
    for side in [-1.0f32, 1.0] {
        s.within(mul(&moved([side * 0.15, EAVES - 0.03, front + 0.01]), &turned(1, side * -0.5)), |s| {
            s.paint(WOOD).block([side * 0.07, 0.0, 0.0], [0.14, 0.34, 0.025]);
            s.paint(DARK_WOOD).block([side * 0.07, 0.05, 0.0], [0.14, 0.03, 0.04]).block([side * 0.07, 0.26, 0.0], [0.14, 0.03, 0.04]);
        });
    }
    // The beam its chain hangs from.
    let beam = EAVES + 0.40;
    s.paint(IRON).block([0.0, beam, front + 0.12], [0.06, 0.07, 0.56]);
    s.tube([0.0, beam + 0.24, front], [0.0, beam + 0.07, front + 0.36], 0.010, 0.010, 5);
    // A door for the crane below it.
    s.paint(STONE).block([0.0, FLOOR + 0.05, FRONT + 0.02], [0.44, 0.035, 0.10]);
    s.paint(DARK_WOOD).block([0.0, FLOOR + 0.085, FRONT + 0.005], [0.36, 0.52, 0.05]);
    s.paint(WOOD).block([-0.082, FLOOR + 0.10, FRONT + 0.015], [0.15, 0.48, 0.05]).block([0.082, FLOOR + 0.10, FRONT + 0.015], [0.15, 0.48, 0.05]);
    s.paint(IRON).block([0.0, FLOOR + 0.20, FRONT + 0.02], [0.33, 0.02, 0.055]).block([0.0, FLOOR + 0.48, FRONT + 0.02], [0.33, 0.02, 0.055]);
}

/// Stacks on the roof, the kettle between the gates and the pipes between them.
fn steam(s: &mut Shape) {
    stack(s, [-0.92, EAVES + 0.10, Z - 0.62], 1.30, 0.10, BRICK);
    for (x, h) in STACKS {
        stack(s, [x, EAVES + 0.18, Z + 0.52], h, 0.075, COPPER);
    }
    let z = FRONT + 0.10;
    // One runs down a pillar to the pipe along the girder.
    let (x, top) = (STACKS[1].0, EAVES + 0.36);
    pipe(s, &[[x, top, Z + 0.52], [x, top, z + 0.06], [x, EAVES - 0.12, z + 0.06], [x, EAVES - 0.22, z], [x, FLOOR + 0.135, z]], 0.036);
    pipe(s, &[[STACKS[0].0, EAVES + 0.52, Z + 0.52], [STACKS[1].0, EAVES + 0.52, Z + 0.52]], 0.03);
    // From the kettle along the girder to both corners.
    let y = FLOOR + 0.085;
    pipe(s, &[[-0.05, 0.42, z], [-0.05, y, z], [-1.17, y, z], [-1.17, 0.18, z], [-1.17, 0.18, FRONT - 0.02]], 0.030);
    pipe(s, &[[0.06, 0.42, z], [0.06, y + 0.05, z], [0.98, y + 0.05, z], [0.98, y - 0.04, z], [1.19, y - 0.04, z], [1.19, 0.16, z]], 0.026);
    // The kettle lies on two feet.
    s.within(mul(&moved([0.0, 0.32, z + 0.02]), &turned(2, PI / 2.0)), |s| {
        s.paint(COPPER).post([0.0, -0.15, 0.0], 0.30, 0.105, 12);
        s.cap([0.0, 0.15, 0.0], [0.105, 0.05, 0.105], 12, 2, 0.0, 1.0).cap([0.0, -0.15, 0.0], [0.105, 0.05, 0.105], 12, 2, -1.0, 0.0);
        s.paint(BRASS).ring([0.0, -0.13, 0.0], 0.106, 0.010, 12).ring([0.0, 0.13, 0.0], 0.106, 0.010, 12);
    });
    s.paint(IRON).block([-0.10, 0.1, z + 0.02], [0.035, 0.16, 0.18]).block([0.10, 0.1, z + 0.02], [0.035, 0.16, 0.18]);
    gauge(s, 0, [0.0, 0.33, z + 0.10], 0.045);
    s.paint(BRASS).post([0.12, 0.40, z + 0.02], 0.12, 0.014, 6);
    // Rain runs down at the corners.
    s.paint(IRON).of(skin::BRUSHED);
    for x in [-0.30, 0.30] {
        s.tube([x, EAVES - 0.08, FRONT + 0.05], [x, FLOOR + 0.05, FRONT + 0.05], 0.014, 0.014, 5);
    }
    s.tube([-W / 2.0, EAVES + 0.0, FRONT + 0.13], [W / 2.0, EAVES + 0.0, FRONT + 0.13], 0.020, 0.020, 5);
}

/// Place along the front and height of the pair of stacks.
const STACKS: [(f32, f32); 2] = [(0.50, 1.10), (0.80, 0.95)];

/// What waits to be fetched, close to the walls so that carts find room.
fn yard(s: &mut Shape) {
    chest(s, [-1.30, 0.1, 1.28], [0.28, 0.24, 0.24], 0.08);
    chest(s, [-1.29, 0.34, 1.29], [0.20, 0.17, 0.18], -0.25);
    chest(s, [-1.33, 0.1, 0.98], [0.22, 0.20, 0.22], -0.1);
    chest(s, [1.34, 0.1, 0.92], [0.23, 0.22, 0.24], 0.12);
    chest(s, [1.34, 0.32, 0.92], [0.17, 0.15, 0.18], -0.2);
    chest(s, [-0.12, 0.1, 0.80], [0.13, 0.11, 0.12], 0.3);
    for (x, z) in [(1.37, 1.16), (1.37, 1.35), (-1.08, 0.72)] {
        barrel(s, [x, 0.1, z], 0.085, 0.22);
    }
    if s.fine {
        // Rope, thrown down in rings.
        s.paint(CANVAS);
        for k in 0..3 {
            s.ring([-1.02, 0.115 + k as f32 * 0.024, 1.36], 0.085 - k as f32 * 0.006, 0.014, 12);
        }
        // Rails lead out of the right gate, a wagon stands on them.
        let x = GATES[1];
        s.paint(STEEL);
        for side in [-0.095, 0.095] {
            s.block([x + side, 0.115, (FRONT - DEEP + 1.46) / 2.0], [0.018, 0.016, 1.46 - FRONT + DEEP]);
        }
        s.within(moved([x, 0.13, FRONT + 0.02]), |s| {
            s.paint(IRON);
            for z in [-0.12, 0.12] {
                for x in [-0.095, 0.095] {
                    s.tube([x - 0.012, 0.04, z], [x + 0.012, 0.04, z], 0.04, 0.04, 8);
                }
            }
            s.paint(DARK_WOOD).block([0.0, 0.055, 0.0], [0.27, 0.035, 0.40]);
            chest(s, [-0.05, 0.09, -0.09], [0.14; 3], 0.1);
            chest(s, [0.05, 0.09, 0.09], [0.15, 0.11, 0.14], -0.15);
        });
    }
    // Behind the house.
    for (x, k) in [(-0.95, 0.17), (-0.76, 0.14), (0.85, 0.16)] {
        crate_box(s, [x, 0.1, Z - D / 2.0 - 0.075], k * 0.8);
    }
    // Bearing of the winch, and the lamp at the corner.
    s.paint(IRON).block([W / 2.0 + 0.02, 0.18, Z + 0.45], [0.05, 0.52, 0.72]);
    s.within(moved([W / 2.0, 0.92, FRONT + 0.04]), arm_corner);
    // What carries the crane.
    s.paint(IRON).block([CRANE[0], CRANE[1] - 0.04, CRANE[2]], [0.13, 0.05, 0.12]).block([CRANE[0], CRANE[1] + 0.54, CRANE[2]], [0.13, 0.05, 0.12]);
}

/// A lantern on an iron bracket.
fn arm_corner(s: &mut Shape) {
    s.paint(IRON);
    cable(s, &[[0.0, 0.16, 0.0], [0.0, 0.18, 0.24]], 0.011, 5);
    cable(s, &[[0.0, 0.0, 0.0], [0.0, 0.05, 0.10], [0.0, 0.17, 0.18]], 0.009, 5);
    s.paint(LAMP).taper([0.0, 0.02, 0.23], [0.06, 0.10, 0.06], 1.4);
    s.paint(IRON).block([0.0, 0.005, 0.23], [0.07, 0.015, 0.07]).taper([0.0, 0.12, 0.23], [0.12, 0.05, 0.12], 0.2);
}

pub(super) fn model(s: &mut Shape) {
    walls(s);
    roof(s);
    steam(s);
    yard(s);
}

/// A chain with a hook and a crate that sways a little.
fn load(s: &mut Shape, at: V3, low: f32, t: f32) {
    s.within(mul(&moved(at), &turned(2, 0.035 * sin(t * 1.7))), |s| {
        s.paint(IRON);
        for x in [-0.012, 0.012] {
            s.tube([x, 0.0, 0.0], [x, -low, 0.0], 0.005, 0.005, 4);
        }
        s.ball([0.0, -low, 0.0], [0.026; 3], 6);
        for (x, z) in [(0.08, 0.07), (-0.08, 0.07), (0.08, -0.07), (-0.08, -0.07)] {
            s.tube([0.0, -low, 0.0], [x, -low - 0.12, z], 0.004, 0.004, 3);
        }
        chest(s, [0.0, -low - 0.26, 0.0], [0.19, 0.14, 0.16], 0.0);
    });
}

/// Winch, hoist and crane, `t` in seconds.
pub(super) fn moving(s: &mut Shape, t: f32) {
    // Two wheels that mesh, 14 teeth and 7.
    s.within(mul(&moved([W / 2.0 + 0.08, 0.44, Z + 0.36]), &turned(1, PI / 2.0)), |s| {
        s.within(turned(2, t * 0.5), |s| { s.paint(BRASS).gear(0.22, 0.05, 14); });
        s.within(mul(&moved([-0.31, 0.06, 0.0]), &turned(2, -t + 0.2)), |s| { s.paint(COPPER).gear(0.11, 0.05, 7); });
    });
    // Up, a while to unload, and down again.
    let way = |t: f32| smooth(-0.6, 0.6, sin(t));
    load(s, [0.0, EAVES + 0.40, FRONT + 0.36], mix(0.10, 0.92, way(t * 0.40)), t);
    s.within(mul(&moved(CRANE), &turned(1, mix(-0.55, 0.30, way(t * 0.30)))), |s| {
        let (tip, high) = (0.62, 0.50);
        s.paint(IRON).post([0.0, 0.0, 0.0], high + 0.04, 0.032, 6);
        s.block([0.0, high - 0.05, tip / 2.0], [0.045, 0.05, tip + 0.06]);
        // The strut below is bent like a bow.
        let bow = |k: f32| [0.0, high * (1.0 - (1.0 - k) * (1.0 - k)) * 0.9, 0.52 * k * k + 0.02];
        for k in 0..4 {
            let (a, b) = (k as f32 / 4.0, (k + 1) as f32 / 4.0);
            s.tube(bow(a), bow(b), 0.020, 0.020, 5);
            s.tube(bow(b), [0.0, high - 0.03, bow(b)[2] * 0.6], 0.008, 0.008, 4);
        }
        s.within(mul(&moved([0.0, high - 0.02, tip]), &turned(1, PI / 2.0)), |s| { s.paint(BRASS).gear(0.055, 0.03, 8); });
        load(s, [0.0, high - 0.06, tip], mix(0.08, 0.40, way(t * 0.60 + 1.0)), t + 2.0);
    });
}

/// Smoke of the works, and steam from the kettle.
pub(super) const VENTS: &[(V3, bool)] = &[
    ([-0.92, EAVES + 1.42, Z - 0.62], true),
    ([STACKS[0].0, EAVES + 0.20 + STACKS[0].1, Z + 0.52], false),
    ([STACKS[1].0, EAVES + 0.20 + STACKS[1].1, Z + 0.52], false),
];
