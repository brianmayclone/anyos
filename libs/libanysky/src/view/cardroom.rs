//! The machines for punched cards: the punch with its keys, the long reader
//! for large cards and the small one with its drum.

use super::buildings::*;
use super::shape::*;
use super::{actors, skin, tanks};
use crate::math::*;
use crate::rules::Kind;

const CARD: Paint = [0.60, 0.51, 0.35, 0.0];
/// The path of the cards through the large reader: from, to and how high.
const PATH: [f32; 3] = [-0.62, 0.72, 0.86];

/// A card that looks to +z, its lower edge in the middle of `at`.
fn card(s: &mut Shape, at: V3, w: f32, seed: u32) {
    let h = w * 0.44;
    s.paint(CARD).of(skin::PLAIN).block(at, [w, h, w * 0.02]);
    if s.fine || w > 0.6 {
        s.paint(COAL).of(skin::PLAIN);
        let n = if w > 0.6 { 18 } else { 9 };
        for c in 0..n {
            let r = hash(seed * 131 + c) % 9;
            s.block([at[0] + w * (0.08 + 0.84 * (c as f32 + 0.5) / n as f32 - 0.5), at[1] + h * (0.10 + 0.085 * r as f32), at[2] + w * 0.007], [w * 0.018, h * 0.055, w * 0.012]);
        }
    }
}
/// A stack of lying cards.
fn pile(s: &mut Shape, at: V3, [w, d]: [f32; 2], h: f32) {
    let n = if s.fine { ((h / 0.03) as usize).max(1) } else { 1 };
    for i in 0..n {
        let k = (hash(i as u32) % 5) as f32 * 0.003;
        let tone = 0.94 + 0.06 * (i % 2) as f32;
        s.paint([CARD[0] * tone, CARD[1] * tone, CARD[2] * tone, 0.0]).of(skin::PLAIN).block([at[0] + k, at[1] + i as f32 * h / n as f32, at[2] - k], [w, h / n as f32, d]);
    }
}
/// Up and down again while `k` goes from 0 to 1.
fn beat(k: f32) -> f32 {
    sin(PI * k)
}
fn roller(s: &mut Shape, at: V3, r: f32, long: f32, a: f32, paint: Paint) {
    s.paint(paint).tube([at[0], at[1], at[2] - long / 2.0], [at[0], at[1], at[2] + long / 2.0], r, r, 10);
    s.within(mul(&moved([at[0], at[1], at[2] + long / 2.0 + 0.03]), &turned(2, a)), |s| { s.paint(BRASS).gear(r * 1.7, 0.04, 9); });
}

pub fn model(s: &mut Shape, kind: Kind) {
    match kind {
        Kind::Puncher => {
            hall(s, [0.0, 0.1, -0.42], [1.70, 0.95, 0.85], BRICK, IRON);
            s.paint(COPPER_ROOF).gable([0.0, 1.05, -0.42], [1.90, 0.45, 1.05]);
            windows(s, 2, [0.0, 0.42, -0.85], 3, 0.48, [0.28, 0.38]);
            windows(s, 1, [0.85, 0.42, -0.42], 1, 0.5, [0.28, 0.38]);
            door(s, 0, [-0.58, 0.1, 0.0]);
            // Its sign is a card as large as a door.
            s.paint(IRON).block([0.30, 0.80, 0.13], [1.00, 0.46, 0.04]).block([-0.12, 0.90, 0.05], [0.05, 0.05, 0.14]).block([0.72, 0.90, 0.05], [0.05, 0.05, 0.14]);
            card(s, [0.30, 0.83, 0.165], 0.92, 7);
            // The punch stands under an awning.
            for x in [-0.16, 0.78] {
                s.paint(BRASS).post([x, 0.1, 0.66], 0.62, 0.022, 8);
            }
            s.paint(CANVAS).quad([[-0.24, 0.74, 0.02], [-0.24, 0.66, 0.76], [0.86, 0.66, 0.76], [0.86, 0.74, 0.02]]).quad([[-0.24, 0.73, 0.02], [0.86, 0.73, 0.02], [0.86, 0.65, 0.76], [-0.24, 0.65, 0.76]]);
            s.paint(DARK_WOOD).block([0.32, 0.36, 0.30], [0.86, 0.04, 0.40]);
            for (x, z) in [(-0.06, 0.14), (0.70, 0.14), (-0.06, 0.46), (0.70, 0.46)] {
                s.block([x, 0.1, z], [0.05, 0.26, 0.05]);
            }
            s.paint(IRON).block([0.40, 0.40, 0.24], [0.42, 0.13, 0.22]).paint(BRASS).block([0.40, 0.53, 0.24], [0.46, 0.02, 0.25]);
            for i in 0..12 {
                s.paint(PLASTER).of(skin::PLAIN).post([0.25 + (i % 6) as f32 * 0.06, 0.40, 0.39 + (i / 6) as f32 * 0.055], 0.035, 0.019, 8);
            }
            pile(s, [0.02, 0.40, 0.26], [0.17, 0.10], 0.09);
            gauge(s, 0, [0.40, 0.47, 0.35], 0.04);
            s.within(mul(&moved([0.38, 0.1, 0.78]), &turned(1, PI / 2.0)), |s| actors::person(s, 2, 53, 0.0));
            crate_box(s, [-0.78, 0.1, 0.60], 0.26);
            pile(s, [-0.78, 0.36, 0.60], [0.20, 0.13], 0.12);
            stack(s, [-0.62, 1.15, -0.62], 0.70, 0.08, BRICK);
        }
        Kind::Reader => {
            s.paint(STONE).taper([0.0, 0.1, 0.0], [2.70, 0.12, 1.60], 0.98);
            // Two iron cheeks carry the bed of the machine.
            for z in [-0.42, 0.42] {
                s.paint(IRON).block([0.05, 0.22, z], [1.95, 0.50, 0.08]);
                for x in [-0.75, -0.2, 0.35, 0.90] {
                    s.paint(BRASS).block([x, 0.22, z * 1.10], [0.07, 0.54, 0.05]);
                }
                s.paint(BRASS).block([0.05, 0.72, z], [2.02, 0.05, 0.12]);
            }
            s.paint(DARK_WOOD).block([0.05, 0.70, 0.0], [1.90, 0.05, 0.76]);
            // Where the stack goes in, held by a weight.
            for z in [-0.33, 0.33] {
                s.paint(BRASS).block([-0.80, 0.75, z], [0.36, 0.62, 0.03]);
            }
            pile(s, [-0.80, 0.76, 0.0], [0.30, 0.60], 0.46);
            s.paint(IRON).block([-0.80, 1.22, 0.0], [0.28, 0.08, 0.40]).paint(BRASS).ball([-0.80, 1.34, 0.0], [0.05; 3], 10);
            // The reading head: an arch with a row of feelers and lamps.
            s.paint(COPPER).block([0.12, 0.98, 0.0], [0.34, 0.34, 0.92]);
            s.within(mul(&moved([0.12, 1.32, -0.48]), &turned(0, PI / 2.0)), |s| { s.paint(COPPER).post([0.0; 3], 0.96, 0.17, 16).paint(BRASS).post([0.0, -0.02, 0.0], 0.05, 0.18, 16).post([0.0, 0.93, 0.0], 0.05, 0.18, 16); });
            s.paint(BRASS).block([0.12, 0.95, 0.0], [0.40, 0.05, 0.98]);
            for i in 0..9 {
                s.paint(STEEL).tube([0.12, 0.96, -0.32 + i as f32 * 0.08], [0.12, 0.88, -0.32 + i as f32 * 0.08], 0.010, 0.006, 5);
            }
            gauge(s, 0, [0.12, 1.16, 0.46], 0.10);
            for x in [-0.02, 0.26] {
                s.paint(BRASS).post([x, 1.46, 0.0], 0.05, 0.06, 10);
                tanks::flask(s, [x, 1.50, 0.0], 0.05, 0.17, [1.0, 0.62, 0.28, 3.6]);
            }
            for z in [-0.33, 0.33] {
                s.paint(BRASS).block([0.92, 0.75, z], [0.36, 0.30, 0.03]);
            }
            pile(s, [0.92, 0.76, 0.0], [0.30, 0.60], 0.10);
            // Its small engine at the back, and a cupboard of old stacks.
            kettle(s, [1.16, 0.1, -0.62], 0.15, 0.86, BOILER);
            s.paint(COPPER).tube([1.16, 0.92, -0.62], [0.40, 0.92, -0.62], 0.03, 0.03, 8).tube([0.40, 0.92, -0.62], [0.40, 0.60, -0.42], 0.03, 0.03, 8);
            s.paint(DARK_WOOD).block([-0.95, 0.22, -0.66], [0.62, 0.90, 0.22]);
            for i in 0..12 {
                let (x, y) = (-1.14 + (i % 3) as f32 * 0.19, 0.30 + (i / 3) as f32 * 0.20);
                s.paint(WOOD).block([x, y, -0.545], [0.16, 0.15, 0.03]).paint(BRASS).ball([x, y + 0.07, -0.525], [0.014; 3], 6);
            }
            s.within(mul(&moved([-1.18, 0.1, 0.55]), &turned(1, 0.3)), |s| actors::person(s, 2, 88, 0.0));
            lantern(s, [1.22, 0.1, 0.62]);
        }
        Kind::SmallReader => {
            s.paint(IRON).post([0.0, 0.1, 0.0], 0.10, 0.82, 24);
            s.paint(BRASS).ring([0.0, 0.20, 0.0], 0.80, 0.03, 24).rivets([0.0, 0.21, 0.0], 0.70, 0.022, 20);
            s.paint(COPPER).post([-0.12, 0.20, -0.10], 0.62, 0.50, 20);
            s.paint(BRASS).ring([-0.12, 0.24, -0.10], 0.51, 0.03, 20).ring([-0.12, 0.80, -0.10], 0.51, 0.035, 20);
            s.paint(IRON).post([-0.12, 0.82, -0.10], 0.06, 0.20, 14);
            // Windows with tubes behind them, all around.
            for k in 0..5 {
                s.within(mul(&moved([-0.12, 0.0, -0.10]), &turned(1, 0.45 + k as f32 * 0.5)), |s| {
                    s.paint(BRASS).block([0.0, 0.40, 0.49], [0.15, 0.27, 0.04]).paint(WINDOW).block([0.0, 0.43, 0.50], [0.10, 0.21, 0.04]);
                });
            }
            // Slide in and slide out.
            for (x, z, a) in [(0.56, 0.20, 0.5), (0.30, 0.62, -0.3)] {
                s.within(mul(&moved([x, 0.20, z]), &turned(1, a)), |s| {
                    s.paint(BRASS).block([0.0, 0.0, 0.0], [0.26, 0.32, 0.03]).block([0.0, 0.0, 0.10], [0.26, 0.05, 0.20]);
                    pile(s, [0.0, 0.05, 0.10], [0.20, 0.15], 0.16);
                });
            }
            gauge(s, 0, [-0.12, 0.34, 0.38], 0.08);
            s.paint(COPPER).tube([-0.60, 0.20, -0.55], [-0.60, 0.98, -0.55], 0.045, 0.045, 8).tube([-0.60, 0.98, -0.55], [-0.22, 0.98, -0.18], 0.045, 0.045, 8);
            s.within(mul(&moved([0.72, 0.1, 0.66]), &turned(1, 2.4)), |s| actors::person(s, 3, 21, 0.0));
        }
        _ => {}
    }
}

pub fn moving(s: &mut Shape, kind: Kind, t: f32, light: f32) {
    match kind {
        Kind::Puncher => {
            // The punch strikes, the wheel at its side turns with every letter.
            let hit = beat(fract(t * 2.4));
            s.paint(STEEL).block([0.40, 0.55 + 0.07 * hit, 0.24], [0.10, 0.07, 0.10]).post([0.40, 0.40, 0.24], 0.16 + 0.07 * hit, 0.018, 6);
            card(s, [0.40 - 0.10 + 0.20 * fract(t * 0.2), 0.56, 0.17], 0.24, floor(t * 0.2) as u32);
            s.within(mul(&moved([0.66, 0.50, 0.24]), &turned(1, PI / 2.0)), |s| { s.within(turned(2, floor(t * 2.4) * 0.5), |s| { s.paint(BRASS).wheel(0.11, 0.025, 6); }); });
        }
        Kind::Reader => {
            for (i, x) in [-0.45, -0.15, 0.40, 0.66].into_iter().enumerate() {
                roller(s, [x, 0.80, 0.0], 0.055, 0.86, -t * 3.0 + i as f32 * 0.4, STEEL);
            }
            // Two cards are always on their way below the feelers.
            for i in 0..2 {
                let k = fract(t * 0.4 + i as f32 * 0.5);
                let x = mix(PATH[0], PATH[1], k);
                s.paint(CARD).of(skin::PLAIN).block([x, PATH[2], 0.0], [0.27, 0.010, 0.60]);
                s.paint(COAL).of(skin::PLAIN);
                for c in 0..8 {
                    let r = hash(c + 17 * (floor(t * 0.4 + i as f32 * 0.5) as u32)) % 7;
                    s.block([x - 0.10 + r as f32 * 0.033, PATH[2] + 0.009, -0.25 + c as f32 * 0.07], [0.022, 0.003, 0.012]);
                }
            }
            s.within(moved([-0.42, 0.46, 0.52]), |s| { s.within(turned(2, t * 1.5), |s| { s.paint(BRASS).gear(0.21, 0.05, 14); }); });
            s.within(moved([-0.08, 0.46, 0.52]), |s| { s.within(turned(2, -t * 2.1 + 0.2), |s| { s.paint(COPPER).gear(0.15, 0.05, 10); }); });
            for (i, z) in [-0.3, -0.1, 0.1, 0.3].into_iter().enumerate() {
                let on = hash(floor(t * 5.0) as u32 * 4 + i as u32) % 2;
                s.paint([0.35, 1.0, 0.50, 1.0 + 0.9 * light * on as f32]).ball([0.30, 1.22, z], [0.028; 3], 6);
            }
        }
        Kind::SmallReader => {
            // A drum carries the small cards round.
            s.within(mul(&moved([-0.12, 0.94, -0.10]), &turned(1, t * 1.2)), |s| {
                s.paint(BRASS).post([0.0; 3], 0.04, 0.40, 20).post([0.0, 0.26, 0.0], 0.03, 0.40, 20);
                s.paint(IRON).post([0.0, 0.04, 0.0], 0.30, 0.05, 8);
                for k in 0..12 {
                    s.within(turned(1, k as f32 * TAU / 12.0), |s| { s.paint(CARD).of(skin::PLAIN).block([0.26, 0.05, 0.0], [0.22, 0.18, 0.012]); });
                }
            });
            s.paint([0.35, 1.0, 0.50, 1.0 + 0.9 * light * beat(fract(t * 1.6))]).ball([-0.12, 1.34, -0.10], [0.05; 3], 8);
        }
        _ => {}
    }
}

/// Steam or smoke, and whether it is dark.
pub fn vents(kind: Kind) -> &'static [(V3, bool)] {
    match kind {
        Kind::Puncher => &[([-0.62, 1.9, -0.62], true)],
        Kind::Reader => &[([1.16, 1.15, -0.62], false)],
        Kind::SmallReader => &[([-0.60, 1.05, -0.55], false)],
        _ => &[],
    }
}
