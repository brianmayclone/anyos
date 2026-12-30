//! Where people go after work: the steam tavern, the bath, the makerspace, the
//! picture house and the observatory. And what a feast looks like.

use super::buildings::*;
use super::shape::*;
use super::{actors, skin, tanks};
use crate::math::*;
use crate::rules::Kind;

const CREAM: Paint = [0.74, 0.68, 0.52, 0.05];
const VELVET: Paint = [0.44, 0.13, 0.10, 0.25];
const BEER: Paint = [1.0, 0.66, 0.20, 3.7];
const TILES: Paint = [0.40, 0.58, 0.58, 0.45];
const COLOURS: [V3; 5] = [[1.0, 0.72, 0.30], [1.0, 0.32, 0.22], [0.35, 0.95, 0.55], [0.40, 0.70, 1.0], [1.0, 0.50, 0.85]];

fn turning(s: &mut Shape, at: V3, side: f32, a: f32, r: f32, teeth: usize, paint: Paint) {
    s.within(mul(&moved(at), &turned(1, side)), |s| { s.within(turned(2, a), |s| { s.paint(paint).gear(r, r * 0.24, teeth); }); });
}

pub fn model(s: &mut Shape, kind: Kind) {
    match kind {
        Kind::Tavern => {
            hall(s, [-0.1, 0.1, -0.25], [1.45, 0.9, 1.1], BRICK, DARK_WOOD);
            s.paint(COPPER_ROOF).gable([-0.1, 1.0, -0.25], [1.65, 0.6, 1.35]);
            door(s, 0, [-0.5, 0.1, 0.30]);
            windows(s, 0, [0.22, 0.38, 0.30], 2, 0.42, [0.28, 0.36]);
            windows(s, 2, [-0.1, 0.38, -0.80], 3, 0.42, [0.26, 0.36]);
            stack(s, [-0.55, 1.2, -0.5], 0.75, 0.09, BRICK);
            // The copper kettle that everything flows from.
            s.paint(BRICK).post([0.80, 0.1, -0.45], 0.16, 0.20, 10);
            kettle(s, [0.80, 0.26, -0.45], 0.17, 0.62, COPPER);
            s.paint(BRASS).tube([0.80, 0.97, -0.45], [0.55, 1.12, -0.35], 0.025, 0.025, 6);
            // A mug as a sign, on an arm above the door.
            s.paint(IRON).tube([-0.78, 0.92, 0.32], [-0.78, 0.92, 0.72], 0.015, 0.015, 5);
            s.paint(BEER).of(skin::PLAIN).post([-0.78, 0.66, 0.62], 0.16, 0.075, 10);
            s.paint(PLASTER).ball([-0.78, 0.84, 0.62], [0.085, 0.04, 0.085], 8);
            s.paint(BRASS).ring([-0.78, 0.67, 0.62], 0.077, 0.012, 10).tube([-0.70, 0.79, 0.62], [-0.65, 0.73, 0.62], 0.012, 0.012, 5).tube([-0.65, 0.73, 0.62], [-0.70, 0.68, 0.62], 0.012, 0.012, 5);
            // Tables of barrels in front, and people at them.
            for (x, z) in [(0.05, 0.68), (0.62, 0.62)] {
                s.paint(WOOD).post([x, 0.1, z], 0.18, 0.09, 10).paint(BRASS).ring([x, 0.2, z], 0.092, 0.008, 10).paint(DARK_WOOD).post([x, 0.28, z], 0.02, 0.14, 12);
                s.paint(BEER).of(skin::PLAIN).post([x + 0.05, 0.30, z], 0.05, 0.02, 6).post([x - 0.04, 0.30, z + 0.05], 0.05, 0.02, 6);
            }
            for (i, (x, z, a)) in [(-0.17, 0.70, 0.0), (0.27, 0.74, PI), (0.62, 0.86, PI / 2.0)].into_iter().enumerate() {
                s.within(mul(&moved([x, 0.1, z]), &turned(1, a)), |s| actors::person(s, 1 + i as u8 % 2, 31 + i as u32 * 17, 0.0));
            }
            lantern(s, [0.88, 0.1, 0.86]);
        }
        Kind::Bath => {
            hall(s, [-0.45, 0.1, 0.0], [1.75, 0.9, 1.45], PLASTER, TILES);
            // A dome with round panes above the pool.
            s.paint(VERDIGRIS).dome([-0.45, 1.0, 0.0], [0.70, 0.55, 0.62], 18).paint(BRASS).ring([-0.45, 1.02, 0.0], 0.66, 0.03, 20);
            for i in 0..6 {
                let a = i as f32 * TAU / 6.0 + 0.3;
                s.paint(WINDOW).ball([-0.45 + cos(a) * 0.52, 1.34, sin(a) * 0.46], [0.07; 3], 8);
            }
            door(s, 0, [-1.0, 0.1, 0.73]);
            windows(s, 0, [-0.25, 0.42, 0.73], 2, 0.46, [0.28, 0.34]);
            windows(s, 2, [-0.45, 0.42, -0.73], 3, 0.46, [0.28, 0.34]);
            // The open pool at the side.
            s.paint(TILES).block([0.92, 0.1, 0.12], [0.86, 0.14, 1.25]);
            s.paint([0.30, 0.66, 0.70, 0.95]).of(skin::PLAIN).block([0.92, 0.215, 0.12], [0.70, 0.03, 1.08]);
            s.paint(BRASS).tube([0.62, 0.24, 0.62], [0.62, 0.42, 0.68], 0.012, 0.012, 5).tube([0.78, 0.24, 0.62], [0.78, 0.42, 0.68], 0.012, 0.012, 5);
            kettle(s, [0.95, 0.1, -0.74], 0.17, 0.72, BOILER);
            s.paint(COPPER).tube([0.95, 0.9, -0.74], [0.35, 0.9, -0.55], 0.04, 0.04, 8);
            gauge(s, 0, [0.95, 0.5, -0.58], 0.09);
            for (x, z, n) in [(0.80, 0.10, 5u32), (1.08, 0.38, 23)] {
                // Only the head is above the water.
                s.within(moved([x, -0.17, z]), |s| actors::person(s, 1, n, 0.0));
            }
        }
        Kind::Makerspace => {
            // Open to the front: a roof on iron posts, benches below it.
            s.paint(BRICK).block([0.0, 0.1, -0.80], [2.6, 1.05, 0.10]).block([-1.28, 0.1, -0.35], [0.10, 1.05, 0.95]);
            s.paint(IRON);
            for x in [-1.28, 0.0, 1.28] {
                s.block([x, 0.1, 0.42], [0.08, 1.05, 0.08]);
            }
            s.block([1.28, 0.1, -0.78], [0.08, 1.05, 0.08]);
            saw_roof(s, [0.0, 1.15, -0.18], [2.75, 0.40, 1.42], 4);
            windows(s, 0, [-0.35, 0.5, -0.74], 3, 0.55, [0.32, 0.42]);
            s.paint(DARK_WOOD).block([-0.55, 0.38, -0.45], [1.15, 0.05, 0.36]).block([0.72, 0.38, 0.10], [0.85, 0.05, 0.36]);
            for (x, z) in [(-1.08, -0.45), (-0.02, -0.45), (0.34, 0.10), (1.10, 0.10)] {
                s.block([x, 0.1, z], [0.05, 0.28, 0.30]);
            }
            // A lathe, valves on a board, and a drone that lacks a propeller.
            s.paint(IRON).block([-0.78, 0.43, -0.45], [0.50, 0.06, 0.14]).block([-0.98, 0.49, -0.45], [0.12, 0.13, 0.15]);
            s.paint(STEEL).tube([-0.92, 0.57, -0.45], [-0.62, 0.57, -0.45], 0.03, 0.03, 8);
            s.paint([0.10, 0.32, 0.18, 0.3]).of(skin::PLAIN).block([-0.20, 0.43, -0.45], [0.30, 0.02, 0.22]);
            for i in 0..3 {
                tanks::flask(s, [-0.30 + i as f32 * 0.10, 0.45, -0.47], 0.03, 0.09, [1.0, 0.60, 0.26, 3.6]);
            }
            s.paint(BRASS).ball([0.72, 0.52, 0.10], [0.10, 0.07, 0.10], 10).paint(GREEN_LIGHT).ball([0.72, 0.52, 0.20], [0.025; 3], 6);
            for (x, z) in [(-0.14, -0.10), (0.14, -0.10), (-0.14, 0.10)] {
                s.paint(COPPER).tube([0.72, 0.53, 0.10], [0.72 + x, 0.55, 0.10 + z], 0.01, 0.01, 4).paint(IRON).ring([0.72 + x, 0.56, 0.10 + z], 0.05, 0.006, 10);
            }
            // What is almost done stands outside.
            s.within(mul(&moved([-0.55, 0.26, 0.72]), &turned(1, 0.4)), |s| { s.paint(BRASS).wheel(0.16, 0.03, 9).paint(IRON).tube([0.0, 0.0, 0.0], [0.05, 0.34, 0.0], 0.012, 0.012, 5).paint(LEATHER).ball([0.05, 0.35, 0.0], [0.06, 0.025, 0.04], 8); });
            crate_box(s, [1.10, 0.1, 0.72], 0.26);
            s.within(mul(&moved([-0.55, 0.1, -0.15]), &turned(1, PI / 2.0)), |s| actors::person(s, 2, 41, 0.0));
            s.within(mul(&moved([0.70, 0.1, 0.42]), &turned(1, PI / 2.0)), |s| actors::person(s, 1, 12, 0.0));
        }
        Kind::Cinema => {
            hall(s, [0.0, 0.1, -0.20], [2.45, 1.10, 1.30], SOOT_BRICK, BRASS);
            s.within(mul(&moved([0.0, 1.18, -0.20]), &turned(2, PI / 2.0)), |s| { s.paint(VERDIGRIS).post([0.0, -1.24, 0.0], 2.48, 0.52, 18); });
            // The front with a round top, its name in lamps.
            s.paint(VELVET).block([0.0, 0.1, 0.52], [1.30, 1.35, 0.14]);
            s.paint(BRASS).block([-0.68, 0.1, 0.54], [0.08, 1.50, 0.18]).block([0.68, 0.1, 0.54], [0.08, 1.50, 0.18]).block([0.0, 1.45, 0.54], [1.44, 0.07, 0.20]);
            for x in [-0.32, 0.0, 0.32] {
                s.paint(BRASS).block([x, 0.1, 0.60], [0.27, 0.55, 0.03]).paint(WINDOW).block([x, 0.16, 0.61], [0.20, 0.44, 0.03]);
            }
            s.paint(COPPER).block([0.0, 0.78, 0.70], [1.25, 0.07, 0.34]);
            for x in [-1.0, 1.0] {
                // Posters behind glass.
                s.paint(BRASS).block([x, 0.34, 0.45], [0.30, 0.46, 0.03]).paint(CREAM).of(skin::PLAIN).block([x, 0.37, 0.465], [0.24, 0.40, 0.02]).paint(VELVET).of(skin::PLAIN).ball([x, 0.60, 0.475], [0.08, 0.08, 0.01], 10);
            }
            windows(s, 1, [1.225, 0.45, -0.2], 2, 0.5, [0.22, 0.34]);
            windows(s, 3, [-1.225, 0.45, -0.2], 2, 0.5, [0.22, 0.34]);
        }
        Kind::Observatory => {
            s.paint(PLASTER).of(skin::ASHLAR).post([0.0, 0.1, 0.0], 1.25, 0.68, 20);
            s.paint(BRASS).ring([0.0, 0.2, 0.0], 0.70, 0.04, 22).ring([0.0, 1.35, 0.0], 0.72, 0.06, 22).rivets([0.0, 1.24, 0.0], 0.69, 0.03, 20);
            door(s, 0, [0.0, 0.1, 0.68]);
            for k in 1..6 {
                s.within(turned(1, k as f32 * TAU / 6.0), |s| windows(s, 0, [0.0, 0.62, 0.68], 1, 1.0, [0.2, 0.34]));
            }
            // A small globe of rings beside the door.
            s.paint(STONE).post([0.72, 0.1, 0.72], 0.26, 0.10, 10);
            s.within(moved([0.72, 0.52, 0.72]), |s| { s.paint(BRASS).ring([0.0; 3], 0.15, 0.012, 16).ball([0.0; 3], [0.045; 3], 8); s.within(turned(0, 1.2), |s| { s.ring([0.0; 3], 0.13, 0.010, 16); }); });
        }
        _ => {}
    }
}

pub fn moving(s: &mut Shape, kind: Kind, t: f32, light: f32) {
    match kind {
        Kind::Tavern => turning(s, [0.02, 1.18, 0.44], 0.0, t * 0.5, 0.13, 9, BRASS),
        Kind::Bath => {
            for i in 0..5 {
                let k = fract(t * 0.35 + i as f32 * 0.2);
                let h = hash(i);
                s.paint([0.75, 0.92, 0.92, 1.0]).ring([0.66 + unit(h) * 0.5, 0.247, -0.3 + unit(hash(h)) * 0.85], 0.02 + 0.09 * k, 0.004, 10);
            }
        }
        Kind::Makerspace => {
            turning(s, [-1.00, 0.57, -0.35], 0.0, t * 3.0, 0.08, 8, COPPER);
            // Sparks from the lathe.
            if light > 0.0 {
                for i in 0..4 {
                    let k = fract(t * 2.3 + i as f32 * 0.27);
                    s.paint([1.0, 0.72, 0.30, 1.9]).ball([-0.70 + k * 0.10, 0.60 + k * 0.18 - k * k * 0.24, -0.40 + k * (0.10 + 0.05 * i as f32)], [0.012; 3], 4);
                }
            }
        }
        Kind::Cinema => {
            // Lamps run around the front, a wheel of film turns above it.
            let n = 14;
            for i in 0..n {
                let on = (floor(t * 5.0) as i32 + i) % 3 == 0;
                let glow = 1.0 + light * if on { 0.95 } else { 0.35 };
                s.paint([1.0, 0.80, 0.42, glow]).ball([-0.58 + 1.16 * i as f32 / (n - 1) as f32, 0.815, 0.885], [0.028; 3], 6);
            }
            s.within(mul(&moved([0.0, 1.78, 0.54]), &turned(2, t * 0.8)), |s| { s.paint(BRASS).wheel(0.26, 0.05, 5); });
            s.paint(COAL).of(skin::PLAIN).tube([0.0, 1.78, 0.52], [0.0, 1.78, 0.56], 0.09, 0.09, 12);
        }
        Kind::Observatory => {
            // The dome follows the stars.
            s.within(mul(&moved([0.0, 1.38, 0.0]), &turned(1, t * 0.08)), |s| {
                s.paint(COPPER).dome([0.0; 3], [0.70, 0.62, 0.70], 18);
                s.paint(COAL).of(skin::PLAIN).within(turned(2, 0.85), |s| { s.block([0.0, 0.50, 0.0], [0.22, 0.17, 0.24]); });
                s.paint(BRASS).tube([0.20, 0.22, 0.0], [0.86, 0.78, 0.0], 0.12, 0.10, 12).tube([0.86, 0.78, 0.0], [0.95, 0.86, 0.0], 0.13, 0.13, 12);
                s.paint(BLUE_GLASS).tube([0.95, 0.86, 0.0], [0.955, 0.865, 0.0], 0.11, 0.11, 12);
            });
        }
        _ => {}
    }
}

/// Steam or smoke, and whether it is dark.
pub fn vents(kind: Kind) -> &'static [(V3, bool)] {
    match kind {
        Kind::Tavern => &[([-0.55, 1.98, -0.5], true)],
        Kind::Bath => &[([0.92, 0.3, 0.12], false), ([-0.45, 1.6, 0.0], false)],
        _ => &[],
    }
}

/// Lamps on strings around a house where they celebrate. At the house that
/// had the wish the makers show what they can: somebody rides a wheel on a
/// rope, and a little drone goes round.
pub fn feast(s: &mut Shape, t: f32, host: bool) {
    const HIGH: f32 = 1.30;
    let corners = [[-0.93, 0.93], [0.93, 0.93], [0.93, -0.93], [-0.93, -0.93]];
    for (k, a) in corners.into_iter().enumerate() {
        let b: [f32; 2] = corners[(k + 1) % 4];
        s.paint(DARK_WOOD).post([a[0], 0.1, a[1]], HIGH - 0.08, 0.02, 5);
        for i in 0..6 {
            let at = |i: usize| { let f = i as f32 / 6.0; [mix(a[0], b[0], f), HIGH - 0.9 * f * (1.0 - f), mix(a[1], b[1], f)] };
            s.paint(COAL).tube(at(i), at(i + 1), 0.005, 0.005, 3);
            let [r, g, blue] = COLOURS[(i + k) % COLOURS.len()];
            let glow = 1.55 + 0.4 * sin(t * 3.0 + (i * 2 + k) as f32);
            let p = at(i);
            s.paint([r, g, blue, glow]).ball([p[0], p[1] - 0.04, p[2]], [0.03, 0.038, 0.03], 6);
        }
    }
    if !host {
        return;
    }
    // The rope hangs in front of the house, above everybody's head.
    let (y, z) = (0.72, 1.02);
    for x in [-0.93, 0.93] {
        s.paint(IRON).post([x, 0.0, z], y, 0.022, 6);
    }
    s.paint(CANVAS).tube([-0.93, y, z], [0.93, y, z], 0.008, 0.008, 4);
    let (x, ahead) = (0.70 * sin(t * 0.7), if cos(t * 0.7) >= 0.0 { 1.0 } else { -1.0 });
    s.within(moved([x, y + 0.115, z]), |s| {
        s.within(turned(2, -x / 0.11), |s| { s.paint(BRASS).wheel(0.11, 0.018, 7); });
        s.paint(IRON).tube([0.0; 3], [0.0, 0.17, 0.0], 0.008, 0.008, 4).paint(LEATHER).ball([0.0, 0.18, 0.0], [0.04, 0.015, 0.025], 6);
        s.paint(WOOD).tube([0.0, 0.33, -0.34], [0.0, 0.33 + 0.03 * sin(t * 2.0), 0.34], 0.006, 0.006, 4);
        s.within(mul(&moved([0.0, 0.05, 0.0]), &turned(1, if ahead > 0.0 { 0.0 } else { PI })), |s| actors::person(s, 2, 77, x * 9.0));
    });
    let a = t * 0.9;
    s.within(mul(&moved([cos(a) * 0.95, 2.55 + 0.08 * sin(t * 2.3), sin(a) * 0.95]), &turned(1, -a)), |s| {
        s.paint(BRASS).ball([0.0; 3], [0.08, 0.055, 0.08], 10).paint(GREEN_LIGHT).ball([0.0, -0.03, 0.06], [0.022; 3], 6);
        for (x, z) in [(-0.12, -0.12), (0.12, -0.12), (-0.12, 0.12), (0.12, 0.12)] {
            s.paint(COPPER).tube([0.0; 3], [x, 0.02, z], 0.008, 0.008, 4);
            s.within(mul(&moved([x, 0.035, z]), &turned(1, t * 23.0)), |s| { s.paint(STEEL).block([0.0; 3], [0.13, 0.006, 0.02]); });
        }
    });
}
