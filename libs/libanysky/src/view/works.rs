//! What came with other isles, LOTSE and the way to the stars: stores for
//! energy, wheels at the stream, farms, yards, computers and launch towers.
//! As in `buildings`, `model` stands still and `moving` is alive.

use super::buildings::*;
use super::shape::*;
use super::{skin, tanks};
use crate::math::*;
use crate::rules::Kind;

/// Rotor, sun and flame.
const PLASMA: Paint = [0.55, 0.80, 1.0, 1.9];
const ENAMEL: Paint = [0.72, 0.70, 0.64, 0.45];
const EARTH: Paint = [0.24, 0.16, 0.10, 0.0];

fn lying(at: V3) -> M4 {
    mul(&moved(at), &turned(2, PI / 2.0))
}
/// A pipe with a flange at both ends.
fn pipe(s: &mut Shape, a: V3, b: V3, r: f32) {
    s.paint(COPPER).tube(a, b, r, r, 8);
    s.paint(BRASS).ball(a, [r * 1.35; 3], 6).ball(b, [r * 1.35; 3], 6);
}
/// Lamps in rows on a dark plate that looks to +z.
fn lamps(s: &mut Shape, at: V3, [cols, rows]: [usize; 2], step: f32) {
    let [w, h] = [cols as f32 * step, rows as f32 * step];
    s.paint(COAL).of(skin::PLAIN).block([at[0], at[1], at[2]], [w + 0.05, h + 0.04, 0.03]);
    for i in 0..cols * rows {
        let on = hash(i as u32 * 7 + 1) % 3 != 0;
        s.paint(if on { GREEN_LIGHT } else { GREEN_TUBE }).block([at[0] + ((i % cols) as f32 + 0.5) * step - w / 2.0, at[1] + 0.02 + (i / cols) as f32 * step, at[2] + 0.012], [step * 0.45, step * 0.45, 0.03]);
    }
}
/// Rings of a coil around a post.
fn coil(s: &mut Shape, at: V3, h: f32, r: f32, turns: usize) {
    s.paint(COPPER);
    for k in 0..turns {
        s.ring([at[0], at[1] + (k as f32 + 0.5) * h / turns as f32, at[2]], r, h / turns as f32 * 0.42, 12);
    }
}

/// Homes of signallers and orbitalists.
pub fn home(s: &mut Shape, level: u8, look: u32) {
    if level == 3 {
        let tall = 1.75 + unit(look) * 0.35;
        hall(s, [0.0, 0.1, 0.0], [1.55, 0.85, 1.4], SOOT_BRICK, BRASS);
        hall(s, [-0.2, 0.95, 0.0], [1.05, tall - 0.85, 1.05], BRICK, COPPER);
        s.paint(COPPER_ROOF).taper([-0.2, 0.1 + tall, 0.0], [1.2, 0.5, 1.2], 0.12);
        for (side, x, z) in [(0u8, 0.0, 0.70), (2, 0.0, -0.70)] {
            windows(s, side, [x + if side == 0 { 0.25 } else { 0.0 }, 0.38, z], 3 - usize::from(side == 0), 0.44, [0.2, 0.32]);
        }
        windows(s, 1, [0.775, 0.38, 0.0], 2, 0.5, [0.2, 0.32]);
        windows(s, 3, [-0.775, 0.38, 0.0], 2, 0.5, [0.2, 0.32]);
        for side in 0..4u8 {
            let a = f32::from(side) * PI / 2.0;
            windows(s, side, [-0.2 + sin(a) * 0.525, 1.25, cos(a) * 0.525], 2, 0.42, [0.18, 0.34]);
        }
        door(s, 0, [-0.5, 0.1, 0.70]);
        // Its own mast with wires to the roof.
        s.paint(IRON).post([0.55, 0.95, -0.45], 1.55, 0.025, 6);
        for (k, y) in [(0.34, 1.75), (0.26, 2.05), (0.18, 2.32)] {
            s.paint(BRASS).block([0.55, y, -0.45], [k, 0.018, 0.018]).paint(PLASTER).ball([0.55 - k / 2.0, y, -0.45], [0.025; 3], 5).ball([0.55 + k / 2.0, y, -0.45], [0.025; 3], 5);
        }
        s.paint(COAL).tube([0.42, 2.32, -0.45], [-0.2, 0.55 + tall, 0.0], 0.008, 0.008, 3);
        s.paint(GREEN_LIGHT).ball([0.55, 2.54, -0.45], [0.05; 3], 6).post([0.62, 0.98, 0.5], 0.42, 0.025, 6);
        gauge(s, 0, [0.35, 1.0, 0.62], 0.13);
        return;
    }
    // A dome of glass and copper on a round tower.
    s.paint(ENAMEL).of(skin::PLATE).post([0.0, 0.1, 0.0], 1.05, 0.78, 18);
    s.paint(BRASS).ring([0.0, 0.16, 0.0], 0.80, 0.05, 20).ring([0.0, 1.15, 0.0], 0.80, 0.06, 20).rivets([0.0, 0.62, 0.0], 0.79, 0.035, 18);
    for k in 0..8 {
        let a = k as f32 * TAU / 8.0 + 0.39;
        s.within(mul(&turned(1, a), &moved([0.0, 0.72, 0.77])), |s| {
            s.within(turned(0, PI / 2.0), |s| { s.paint(BRASS).ring([0.0, 0.0, 0.0], 0.13, 0.03, 12); });
            s.paint(WINDOW).tube([0.0, 0.0, -0.02], [0.0, 0.0, 0.02], 0.12, 0.12, 12);
        });
    }
    s.paint(COPPER).dome([0.0, 1.15, 0.0], [0.74, 0.34, 0.74], 16);
    s.paint([0.60, 0.88, 0.85, 3.28]).of(skin::PLAIN).dome([0.0, 1.17, 0.0], [0.77, 0.86, 0.77], 18);
    s.paint(LEAVES).ball([-0.2, 1.52, 0.1], [0.20, 0.17, 0.20], 7).ball([0.22, 1.50, -0.12], [0.16, 0.15, 0.16], 7);
    for k in 0..4 {
        s.within(turned(1, k as f32 * PI / 4.0), |s| {
            s.within(mul(&moved([0.0, 1.17, 0.0]), &turned(0, PI / 2.0)), |s| { s.paint(BRASS).ring([0.0; 3], 0.785, 0.022, 28); });
        });
    }
    door(s, 0, [0.0, 0.1, 0.78]);
    if look & 1 == 0 {
        s.paint(BRASS).tube([0.52, 1.55, 0.35], [0.95, 1.98, 0.6], 0.085, 0.065, 10).tube([0.95, 1.98, 0.6], [1.01, 2.04, 0.635], 0.095, 0.095, 10);
    }
}

fn spring_well(s: &mut Shape) {
    hall(s, [-0.35, 0.1, 0.0], [0.95, 0.85, 1.3], WOOD, BRASS);
    s.paint(VERDIGRIS).gable([-0.35, 0.95, 0.0], [1.15, 0.45, 1.5]);
    windows(s, 0, [-0.35, 0.4, 0.65], 1, 1.0, [0.3, 0.34]);
}

pub fn model(s: &mut Shape, kind: Kind) {
    match kind {
        Kind::SteamTank => {
            s.paint(BRICK).block([-0.45, 0.1, 0.0], [0.3, 0.3, 1.1]).block([0.45, 0.1, 0.0], [0.3, 0.3, 1.1]);
            s.within(lying([0.0, 0.88, 0.0]), |s| {
                s.paint(BOILER).post([0.0, -0.62, 0.0], 1.24, 0.56, 18);
                s.within(moved([0.0, 0.62, 0.0]), |s| { s.dome([0.0; 3], [0.56, 0.22, 0.56], 18); });
                s.within(mul(&moved([0.0, -0.62, 0.0]), &turned(0, PI)), |s| { s.dome([0.0; 3], [0.56, 0.22, 0.56], 18); });
                s.paint(BRASS);
                for y in [-0.6, -0.2, 0.2, 0.6] {
                    s.ring([0.0, y, 0.0], 0.565, 0.035, 18).rivets([0.0, y + 0.06, 0.0], 0.565, 0.035, 14);
                }
            });
            s.paint(COPPER).post([0.0, 1.4, 0.0], 0.25, 0.13, 10).dome([0.0, 1.65, 0.0], [0.13, 0.12, 0.13], 10);
            pipe(s, [0.4, 1.35, 0.0], [0.4, 1.62, 0.0], 0.05);
            pipe(s, [0.4, 1.62, 0.0], [0.78, 1.62, 0.0], 0.05);
            pipe(s, [0.78, 1.62, 0.0], [0.78, 0.15, 0.0], 0.05);
            gauge(s, 0, [0.0, 0.88, 0.55], 0.22);
        }
        Kind::RepairShop => {
            // Two service bays, a glazed roof monitor and a brass hoist.
            hall(s, [0.0, 0.1, -0.12], [2.72, 1.04, 1.46], BRICK, COPPER);
            hall(s, [0.0, 1.14, -0.15], [1.95, 0.32, 0.68], BOILER, COPPER_ROOF);
            windows(s, 0, [0.0, 1.19, 0.20], 6, 0.30, [0.21, 0.19]);
            for x in [-0.64, 0.64] {
                s.paint(IRON).block([x, 0.1, 0.64], [1.05, 0.85, 0.08]);
                for i in 0..6 {
                    s.paint(BOILER).block([x, 0.12 + i as f32 * 0.125, 0.69], [0.94, 0.11, 0.04]);
                }
                s.paint(BRASS).block([x, 0.95, 0.67], [1.14, 0.075, 0.25]);
                s.paint(GREEN_LIGHT).ball([x, 1.04, 0.73], [0.055; 3], 6);
            }
            s.paint(IRON).post([-1.16, 1.1, -0.5], 0.94, 0.075, 8);
            s.paint(BRASS).tube([-1.16, 2.0, -0.5], [-1.16, 2.0, 0.8], 0.055, 0.055, 8);
            s.paint(COAL).post([-1.16, 1.38, 0.78], 0.62, 0.013, 5);
            s.paint(COPPER).ball([-1.16, 1.38, 0.78], [0.075; 3], 6);
        }
        Kind::ElectricBoiler => {
            // An upright kettle, its heating coil behind glass and no chimney.
            s.paint(BRICK).block([0.0, 0.1, 0.0], [1.5, 0.2, 1.4]);
            s.paint(COPPER).post([-0.2, 0.3, 0.0], 1.15, 0.5, 18).dome([-0.2, 1.45, 0.0], [0.5, 0.3, 0.5], 18);
            s.paint(BRASS);
            for y in [0.34, 0.92, 1.45] {
                s.ring([-0.2, y, 0.0], 0.505, 0.035, 18).rivets([-0.2, y + 0.07, 0.0], 0.505, 0.03, 14);
            }
            s.paint(COAL).block([-0.2, 0.44, 0.46], [0.46, 0.4, 0.1]);
            gauge(s, 0, [-0.2, 1.18, 0.51], 0.14);
            // Where the cable ends: three insulators on a cupboard.
            s.paint(IRON).block([0.58, 0.3, 0.0], [0.3, 0.75, 0.95]);
            for z in [-0.3, 0.0, 0.3] {
                s.paint(PLASTER).post([0.58, 1.05, z], 0.2, 0.05, 8).ball([0.58, 1.15, z], [0.08, 0.03, 0.08], 8);
                s.paint(BRASS).ball([0.58, 1.28, z], [0.05; 3], 6);
                s.paint(COAL).tube([0.58, 1.28, z], [0.18, 1.1, z * 0.8], 0.02, 0.02, 5);
            }
            pipe(s, [-0.2, 1.7, 0.0], [-0.2, 1.9, 0.0], 0.06);
            pipe(s, [-0.2, 1.9, 0.0], [-0.2, 1.9, -0.66], 0.06);
            pipe(s, [-0.2, 1.9, -0.66], [-0.2, 0.2, -0.66], 0.06);
        }
        Kind::Battery => {
            s.paint(DARK_WOOD).block([0.0, 0.1, 0.0], [1.6, 0.22, 1.4]);
            s.paint(BRASS).block([0.0, 0.3, 0.0], [1.66, 0.04, 1.46]);
            for i in 0..6 {
                let (x, z) = ((i % 3) as f32 * 0.52 - 0.52, (i / 3) as f32 * 0.66 - 0.33);
                tanks::vessel(s, [x, 0.38, z], 0.20, 0.58, 4, [0.35, 0.75, 0.95, 3.55], 0.8);
                s.paint(COPPER).post([x, 0.40, z], 0.62, 0.05, 6);
                s.paint(BRASS).post([x, 1.0, z], 0.12, 0.10, 8).ball([x, 1.17, z], [0.06; 3], 6);
            }
            s.paint(COPPER).tube([-0.52, 1.17, -0.33], [0.52, 1.17, -0.33], 0.028, 0.028, 6).tube([-0.52, 1.17, 0.33], [0.52, 1.17, 0.33], 0.028, 0.028, 6).tube([0.52, 1.17, -0.33], [0.52, 1.17, 0.33], 0.028, 0.028, 6);
            gauge(s, 0, [0.0, 0.21, 0.70], 0.09);
        }
        Kind::WaterWheel => {
            s.paint(STONE).block([-0.45, 0.1, 0.0], [0.9, 0.35, 1.4]);
            hall(s, [-0.5, 0.45, 0.0], [0.75, 0.8, 1.2], WOOD, BRASS);
            s.paint(COPPER_ROOF).gable([-0.5, 1.25, 0.0], [0.95, 0.42, 1.4]);
            windows(s, 0, [-0.5, 0.7, 0.6], 1, 1.0, [0.26, 0.3]);
            for z in [-0.32, 0.72] {
                s.paint(DARK_WOOD).tube([0.12, 0.1, z], [0.40, 0.95, z], 0.05, 0.05, 6).tube([0.72, 0.1, z], [0.40, 0.95, z], 0.05, 0.05, 6);
            }
            s.paint(PLASTER).ball([-0.75, 1.58, -0.4], [0.07, 0.1, 0.07], 8);
        }
        Kind::Pump => {
            spring_well(s);
            s.paint(IRON).post([0.45, 0.1, 0.0], 0.75, 0.17, 12).paint(BRASS).ring([0.45, 0.82, 0.0], 0.17, 0.03, 12).ring([0.45, 0.2, 0.0], 0.18, 0.03, 12);
            pipe(s, [0.45, 0.55, 0.15], [0.45, 0.55, 0.62], 0.06);
            pipe(s, [0.45, 0.55, 0.62], [0.45, 0.12, 0.8], 0.06);
            s.paint(WOOD).post([0.8, 0.1, -0.6], 0.36, 0.17, 10).paint(BRASS).ring([0.8, 0.36, -0.6], 0.175, 0.015, 10);
        }
        Kind::Paver => {
            s.paint(IRON);
            for (x, z) in [(-0.8, -0.75), (0.8, -0.75), (-0.8, 0.7), (0.8, 0.7)] {
                s.block([x, 0.1, z], [0.09, 1.05, 0.09]);
            }
            s.paint(BRICK).block([0.0, 0.1, -0.76], [1.6, 1.0, 0.1]).block([-0.8, 0.1, -0.25], [0.1, 1.0, 1.0]);
            saw_roof(s, [0.0, 1.15, 0.0], [1.85, 0.36, 1.7], 2);
            s.paint([0.36, 0.33, 0.31, 0.0]).of(skin::ROUGH).ball([0.55, 0.1, -0.35], [0.36, 0.34, 0.32], 9).ball([0.35, 0.1, -0.05], [0.2, 0.17, 0.2], 7);
            s.paint(STONE).block([-0.45, 0.1, 0.72], [0.4, 0.13, 0.28]).block([-0.42, 0.23, 0.72], [0.36, 0.12, 0.26]);
            gauge(s, 0, [0.0, 1.02, 0.76], 0.12);
        }
        Kind::BusYard => super::bus::yard(s),
        _ if kind.leisure() => super::leisure::model(s, kind),
        Kind::TractorYard => {
            hall(s, [-0.55, 0.1, -0.15], [1.65, 1.0, 1.35], BRICK, DARK_WOOD);
            s.paint(SHEET_ROOF).gable([-0.55, 1.1, -0.15], [1.85, 0.62, 1.6]);
            for x in [-0.95, -0.15] {
                s.paint(DARK_WOOD).block([x, 0.1, 0.52], [0.66, 0.78, 0.05]).paint(IRON).block([x, 0.3, 0.55], [0.66, 0.04, 0.03]).block([x, 0.68, 0.55], [0.66, 0.04, 0.03]);
            }
            windows(s, 3, [-1.375, 0.45, -0.15], 2, 0.5, [0.26, 0.36]);
            stack(s, [0.05, 1.3, -0.5], 0.7, 0.09, BRICK);
            // Plough and a barrel of oil.
            s.paint(IRON).block([0.85, 0.28, 0.35], [0.9, 0.05, 0.06]);
            for k in 0..4 {
                s.paint(STEEL).within(mul(&moved([0.5 + k as f32 * 0.22, 0.1, 0.35]), &turned(1, 0.6)), |s| { s.taper([0.0; 3], [0.18, 0.2, 0.04], 0.4); });
            }
            s.paint(COPPER).post([1.1, 0.1, -0.55], 0.5, 0.22, 12).paint(IRON).ring([1.1, 0.24, -0.55], 0.225, 0.018, 12).ring([1.1, 0.46, -0.55], 0.225, 0.018, 12);
            lantern(s, [0.5, 0.1, -0.75]);
        }
        Kind::Acre => {
            s.paint(EARTH).of(skin::ROUGH).block([0.0, 0.0, 0.0], [3.86, 0.05, 3.86]);
            for k in 0..12 {
                let z = k as f32 * 0.31 - 1.70;
                s.paint([0.30, 0.20, 0.13, 0.0]).of(skin::ROUGH).within(mul(&moved([0.0, 0.05, z]), &turned(1, PI / 2.0)), |s| { s.taper([0.0; 3], [0.2, 0.05, 3.7], 0.4); });
            }
            s.paint(DARK_WOOD);
            // Open at the corners: there one gets in, and on to the next field.
            for (x, z) in [(-1.3, -1.965), (1.3, -1.965), (-1.965, -1.3), (-1.965, 1.3), (1.965, -1.3), (1.965, 1.3)] {
                s.block([x, 0.0, z], [0.06, 0.34, 0.06]);
            }
            for (x, z, l, d) in [(0.0, -1.965, 2.6, 0.03), (-1.965, 0.0, 0.03, 2.6), (1.965, 0.0, 0.03, 2.6)] {
                s.block([x, 0.22, z], [l, 0.04, d]);
            }
        }
        Kind::Bakery => {
            hall(s, [0.0, 0.1, 0.0], [1.5, 0.85, 1.35], BRICK, DARK_WOOD);
            s.paint(CLAY).gable([0.0, 0.95, 0.0], [1.7, 0.6, 1.6]);
            s.paint(BRICK).dome([0.62, 0.1, 0.55], [0.38, 0.6, 0.36], 12);
            s.paint(FIRE).block([0.62, 0.2, 0.86], [0.2, 0.17, 0.08]);
            windows(s, 0, [-0.05, 0.4, 0.68], 1, 1.0, [0.34, 0.34]);
            windows(s, 3, [-0.75, 0.4, 0.0], 2, 0.5, [0.24, 0.32]);
            door(s, 0, [-0.5, 0.1, 0.68]);
            stack(s, [0.5, 1.1, -0.3], 0.95, 0.13, BRICK);
            // A pretzel of brass above the door.
            s.within(mul(&moved([-0.5, 1.02, 0.86]), &turned(0, PI / 2.0)), |s| { s.paint(BRASS).ring([-0.06, 0.0, 0.0], 0.07, 0.02, 10).ring([0.06, 0.0, 0.0], 0.07, 0.02, 10); });
        }
        Kind::Drones => {
            s.paint(IRON);
            for (x, z) in [(-0.6, -0.6), (0.6, -0.6), (-0.6, 0.6), (0.6, 0.6)] {
                s.tube([x, 0.1, z], [x * 0.55, 1.9, z * 0.55], 0.05, 0.04, 6);
            }
            hall(s, [0.0, 0.1, 0.0], [0.75, 0.65, 0.75], WOOD, BRASS);
            door(s, 0, [0.0, 0.1, 0.38]);
            coil(s, [0.0, 0.8, 0.0], 0.85, 0.17, 9);
            for (y, r) in [(1.12, 0.62), (1.9, 0.80)] {
                s.paint(COPPER).post([0.0, y, 0.0], 0.06, r, 18).paint(BRASS).ring([0.0, y + 0.03, 0.0], r, 0.035, 20);
            }
            for k in 0..4 {
                let a = k as f32 * PI / 2.0 + PI / 4.0;
                s.paint(LAMP).ball([cos(a) * 0.80, 2.02, sin(a) * 0.80], [0.05; 3], 6);
            }
            s.paint(IRON).post([0.0, 1.96, 0.0], 0.7, 0.03, 6).paint(GREEN_LIGHT).ball([0.0, 2.68, 0.0], [0.07; 3], 8);
        }
        Kind::Yard => {
            s.paint(WOOD).block([0.0, 0.1, 0.35], [3.9, 0.07, 2.2]);
            hall(s, [-0.2, 0.1, -1.0], [3.3, 1.2, 0.85], SOOT_BRICK, IRON);
            saw_roof(s, [-0.2, 1.3, -1.0], [3.4, 0.36, 1.0], 4);
            windows(s, 0, [-0.2, 0.5, -0.575], 6, 0.52, [0.3, 0.46]);
            stack(s, [1.65, 0.1, -1.2], 2.6, 0.16, BRICK);
            // Ribs that wait for their skin, on a slip of beams.
            for x in [-1.75, 1.75] {
                for z in [-0.35, 1.2] {
                    s.paint(IRON).block([x, 0.1, z], [0.11, 2.5, 0.11]);
                }
                s.block([x, 2.5, 0.42], [0.11, 0.11, 1.7]);
            }
            for z in [-0.35, 1.2] {
                s.paint(IRON).block([0.0, 2.55, z], [3.6, 0.08, 0.08]);
            }
            for x in [-1.1, 0.0, 1.1] {
                s.paint(DARK_WOOD).block([x, 0.17, 0.42], [0.14, 0.24, 1.0]);
            }
            crate_box(s, [1.6, 0.17, 1.25], 0.3);
            s.paint(CANVAS).tube([-1.75, 0.3, 1.38], [-0.9, 0.3, 1.38], 0.12, 0.12, 8);
        }
        Kind::Computer => {
            hall(s, [0.0, 0.1, 0.0], [2.6, 1.05, 1.55], IRON, BRASS);
            s.paint(COPPER).block([0.0, 1.15, 0.0], [2.75, 0.08, 1.7]);
            for x in [-0.85, 0.0, 0.85] {
                lamps(s, [x, 0.42, 0.79], [6, 4], 0.115);
                lamps(s, [x, 0.42, -0.83], [6, 4], 0.115);
            }
            for i in 0..8 {
                let (x, z) = ((i % 4) as f32 * 0.6 - 0.9, (i / 4) as f32 * 0.7 - 0.35);
                s.paint(BRASS).post([x, 1.23, z], 0.08, 0.15, 10).paint([1.0, 0.62, 0.28, 1.9]).post([x, 1.31, z], 0.24, 0.02, 5).paint([1.0, 0.72, 0.42, 3.30]).of(skin::PLAIN).post([x, 1.30, z], 0.24, 0.12, 10).dome([x, 1.54, z], [0.12, 0.12, 0.12], 10);
            }
            for x in [-1.38, 1.38] {
                pipe(s, [x, 0.2, -0.5], [x, 0.95, -0.5], 0.05);
                pipe(s, [x, 0.95, -0.5], [x, 0.95, 0.5], 0.05);
                pipe(s, [x, 0.95, 0.5], [x, 0.2, 0.5], 0.05);
            }
        }
        Kind::RadioShop => {
            hall(s, [0.0, 0.1, 0.0], [1.6, 0.9, 1.35], WOOD, BRASS);
            s.paint(COPPER_ROOF).gable([0.0, 1.0, 0.0], [1.8, 0.5, 1.6]);
            door(s, 0, [-0.55, 0.1, 0.68]);
            windows(s, 0, [0.25, 0.42, 0.68], 2, 0.45, [0.3, 0.34]);
            windows(s, 2, [0.0, 0.42, -0.68], 3, 0.45, [0.26, 0.34]);
            s.paint(IRON).post([0.55, 1.2, 0.0], 1.35, 0.03, 6);
            for (y, r) in [(1.75, 0.22), (2.05, 0.17), (2.32, 0.11)] {
                s.paint(BRASS).ring([0.55, y, 0.0], r, 0.018, 12);
                s.block([0.55, y, 0.0], [r * 2.0, 0.014, 0.014]).block([0.55, y, 0.0], [0.014, 0.014, r * 2.0]);
            }
            // A loudspeaker of brass.
            s.paint(BRASS).tube([-0.35, 1.32, 0.35], [-0.35, 1.42, 0.86], 0.05, 0.22, 12);
        }
        Kind::Greenhouse => {
            s.paint(BRICK).block([0.0, 0.1, 0.0], [2.7, 0.3, 1.6]);
            s.paint(EARTH).block([0.0, 0.38, 0.0], [2.5, 0.06, 1.4]);
            for i in 0..14 {
                let (x, z) = ((i % 7) as f32 * 0.36 - 1.08, (i / 7) as f32 * 0.66 - 0.33);
                let k = 0.8 + unit(hash(i + 3)) * 0.5;
                s.paint([0.28, 0.42 + 0.05 * k, 0.17, 0.0]).ball([x, 0.52, z], [0.13 * k, 0.17 * k, 0.13 * k], 6);
                s.paint(if i % 3 == 0 { [0.65, 0.35, 0.75, 1.15] } else { [0.45, 0.65, 0.30, 0.0] }).ball([x + 0.05, 0.68 * k.min(1.05), z], [0.05; 3], 5);
            }
            let glass = [0.62, 0.92, 0.80, 3.20];
            s.paint(glass).of(skin::PLAIN);
            s.within(mul(&moved([0.0, 0.42, 0.0]), &sized([1.0, 1.15, 1.0])), |s| {
                s.quad([[-1.3, 0.0, 0.76], [1.3, 0.0, 0.76], [1.3, 0.5, 0.70], [-1.3, 0.5, 0.70]]).quad([[-1.3, 0.5, 0.70], [1.3, 0.5, 0.70], [1.3, 0.95, 0.0], [-1.3, 0.95, 0.0]]);
                s.quad([[1.3, 0.0, -0.76], [-1.3, 0.0, -0.76], [-1.3, 0.5, -0.70], [1.3, 0.5, -0.70]]).quad([[1.3, 0.5, -0.70], [-1.3, 0.5, -0.70], [-1.3, 0.95, 0.0], [1.3, 0.95, 0.0]]);
                s.paint(VERDIGRIS);
                for k in 0..8 {
                    let x = k as f32 * 2.6 / 7.0 - 1.3;
                    for z in [1.0, -1.0] {
                        s.tube([x, 0.0, z * 0.77], [x, 0.5, z * 0.71], 0.02, 0.02, 4).tube([x, 0.5, z * 0.71], [x, 0.96, 0.0], 0.02, 0.02, 4);
                    }
                }
                s.paint(BRASS).tube([-1.36, 0.96, 0.0], [1.36, 0.96, 0.0], 0.035, 0.035, 6).tube([-1.32, 0.5, 0.71], [1.32, 0.5, 0.71], 0.02, 0.02, 4).tube([-1.32, 0.5, -0.71], [1.32, 0.5, -0.71], 0.02, 0.02, 4);
            });
        }
        Kind::Pharmacy => {
            hall(s, [-0.15, 0.1, 0.0], [1.35, 1.05, 1.35], PLASTER, BRASS);
            s.paint(VERDIGRIS).taper([-0.15, 1.15, 0.0], [1.5, 0.42, 1.5], 0.35);
            door(s, 0, [-0.5, 0.1, 0.68]);
            windows(s, 0, [0.12, 0.45, 0.68], 1, 1.0, [0.36, 0.4]);
            windows(s, 3, [-0.825, 0.45, 0.0], 2, 0.5, [0.24, 0.38]);
            // The still: kettle, neck and worm.
            s.paint(COPPER).ball([0.75, 0.52, 0.35], [0.25, 0.27, 0.25], 12).tube([0.75, 0.72, 0.35], [0.75, 1.08, 0.35], 0.09, 0.035, 8).tube([0.75, 1.08, 0.35], [0.75, 0.9, -0.3], 0.035, 0.03, 8);
            coil(s, [0.75, 0.35, -0.38], 0.5, 0.13, 6);
            s.paint(BRICK).post([0.75, 0.1, 0.35], 0.2, 0.24, 10);
            tanks::flask(s, [0.75, 0.12, -0.72], 0.08, 0.2, [0.85, 0.25, 0.35, 3.75]);
            // A cross that glows, so that everybody finds it.
            s.paint(GREEN_LIGHT).block([-0.15, 1.22, 0.72], [0.09, 0.27, 0.05]).block([-0.15, 1.31, 0.72], [0.27, 0.09, 0.05]);
        }
        Kind::SuitShop => {
            hall(s, [0.0, 0.1, -0.1], [1.65, 0.95, 1.3], BRICK, BRASS);
            s.paint(SHEET_ROOF).gable([0.0, 1.05, -0.1], [1.85, 0.5, 1.55]);
            windows(s, 0, [0.3, 0.32, 0.55], 1, 1.0, [0.75, 0.58]);
            door(s, 0, [-0.55, 0.1, 0.55]);
            // One of them stands in front, with a round helmet.
            s.within(moved([0.3, 0.1, 0.82]), |s| {
                s.paint(LEATHER).taper([0.0, 0.22, 0.0], [0.24, 0.32, 0.15], 0.95).block([-0.065, 0.0, 0.0], [0.09, 0.24, 0.11]).block([0.065, 0.0, 0.0], [0.09, 0.24, 0.11]).tube([-0.15, 0.5, 0.0], [-0.2, 0.26, 0.04], 0.045, 0.04, 6).tube([0.15, 0.5, 0.0], [0.2, 0.26, 0.04], 0.045, 0.04, 6);
                s.paint(BRASS).ring([0.0, 0.55, 0.0], 0.09, 0.025, 10).ball([0.0, 0.67, 0.0], [0.115; 3], 10);
                s.paint([0.4, 0.9, 0.8, 1.5]).ball([0.0, 0.68, 0.05], [0.082; 3], 8);
            });
            stack(s, [-0.55, 1.2, -0.45], 0.7, 0.09, COPPER);
        }
        Kind::HullShop => {
            hall(s, [-0.45, 0.1, 0.0], [1.95, 1.1, 1.6], BRICK, IRON);
            saw_roof(s, [-0.45, 1.2, 0.0], [2.05, 0.42, 1.7], 3);
            windows(s, 0, [-0.45, 0.45, 0.8], 4, 0.45, [0.28, 0.46]);
            windows(s, 2, [-0.45, 0.45, -0.8], 4, 0.45, [0.28, 0.46]);
            stack(s, [-1.15, 1.3, -0.5], 1.0, 0.14, IRON);
            // The ring of a rocket on its cradle.
            s.paint(DARK_WOOD).block([1.0, 0.1, -0.35], [0.75, 0.16, 0.12]).block([1.0, 0.1, 0.35], [0.75, 0.16, 0.12]);
            s.within(mul(&moved([1.0, 0.72, 0.0]), &turned(0, PI / 2.0)), |s| {
                s.paint(ENAMEL).of(skin::PLATE).lathe([0.0, -0.42, 0.0], &[[0.0, 0.46], [0.84, 0.46], [0.84, 0.41], [0.0, 0.41], [0.0, 0.46]], 18, false);
                s.paint(BRASS).ring([0.0, -0.42, 0.0], 0.44, 0.035, 18).ring([0.0, 0.42, 0.0], 0.44, 0.035, 18);
            });
        }
        Kind::FuelShop => {
            s.paint(IRON).block([0.0, 0.1, 0.0], [1.7, 0.12, 1.6]);
            for (x, z, h) in [(-0.45, -0.35, 1.5), (0.1, -0.42, 1.15)] {
                kettle(s, [x, 0.22, z], 0.24, h, STEEL);
                s.paint(COPPER).tube([x, 0.5 + h, z], [x, 0.62 + h, z], 0.05, 0.05, 6);
            }
            s.paint(COPPER).tube([-0.45, 2.12, -0.35], [0.1, 1.77, -0.42], 0.05, 0.05, 6);
            s.paint(ENAMEL).ball([0.55, 0.72, 0.3], [0.42; 3], 16).paint(BRASS).ring([0.55, 0.72, 0.3], 0.425, 0.02, 18);
            for (x, z) in [(0.25, 0.0), (0.85, 0.0), (0.25, 0.6), (0.85, 0.6)] {
                s.paint(IRON).post([x, 0.1, z], 0.55, 0.03, 5);
            }
            tanks::vessel(s, [-0.45, 0.28, 0.45], 0.22, 0.62, 4, [1.0, 0.62, 0.15, 3.7], 0.85);
            pipe(s, [-0.2, 0.42, 0.45], [0.3, 0.42, 0.4], 0.045);
        }
        Kind::Pad => {
            s.paint(STONE).post([0.0, 0.1, 0.0], 0.3, 1.75, 20);
            s.paint(IRON).ring([0.0, 0.4, 0.0], 1.0, 0.08, 20).ring([0.0, 0.4, 0.0], 1.7, 0.05, 24);
            s.paint(COAL).of(skin::ROUGH).post([0.0, 0.38, 0.0], 0.035, 0.85, 16);
            // The tower with its arms.
            for (x, z) in [(-1.55, -0.35), (-1.0, -0.35), (-1.55, 0.35), (-1.0, 0.35)] {
                s.paint(IRON).block([x, 0.1, z], [0.09, 4.2, 0.09]);
            }
            for k in 0..8 {
                let y = 0.5 + k as f32 * 0.52;
                for z in [-0.35, 0.35] {
                    s.paint(IRON).block([-1.275, y, z], [0.62, 0.05, 0.05]).tube([-1.55, y, z], [-1.0, y + 0.5, z], 0.018, 0.018, 4);
                }
                s.block([-1.55, y, 0.0], [0.05, 0.05, 0.72]).block([-1.0, y, 0.0], [0.05, 0.05, 0.72]);
            }
            s.paint(BRASS).block([-1.275, 4.28, 0.0], [0.75, 0.1, 0.9]);
            s.paint(LAMP).ball([-1.55, 4.45, 0.35], [0.07; 3], 6).ball([-1.0, 4.45, -0.35], [0.07; 3], 6);
            for y in [1.5, 2.9] {
                s.paint(COPPER).tube([-1.0, y, 0.0], [-0.36, y, 0.0], 0.06, 0.06, 6);
            }
            kettle(s, [1.45, 0.1, 1.45], 0.3, 0.9, ENAMEL);
            kettle(s, [1.45, 0.1, -1.45], 0.3, 0.9, ENAMEL);
            hall(s, [-1.4, 0.1, 1.45], [0.8, 0.6, 0.7], BRICK, BRASS);
            s.paint(COPPER).dome([-1.4, 0.7, 1.45], [0.46, 0.3, 0.42], 12);
        }
        Kind::SynthHall => {
            hall(s, [0.0, 0.1, -0.1], [2.6, 1.15, 1.45], IRON, COPPER);
            s.within(lying([0.0, 1.22, -0.1]), |s| { s.paint(VERDIGRIS).post([0.0, -1.32, 0.0], 2.64, 0.62, 18); });
            for i in 0..5 {
                let x = i as f32 * 0.5 - 1.0;
                // Niches where they rest and load.
                s.paint(COAL).of(skin::PLAIN).block([x, 0.16, 0.63], [0.32, 0.72, 0.03]);
                s.paint(BRASS).block([x, 0.86, 0.65], [0.38, 0.06, 0.08]);
                if i % 2 == 0 {
                    s.within(moved([x, 0.16, 0.70]), |s| synth(s, 0.0));
                } else {
                    s.paint(GREEN_TUBE).block([x, 0.3, 0.65], [0.16, 0.42, 0.03]);
                }
            }
            for x in [-1.42, 1.42] {
                coil(s, [x, 0.15, 0.35], 0.95, 0.11, 8);
                s.paint(GREEN_LIGHT).ball([x, 1.2, 0.35], [0.09; 3], 8);
            }
        }
        Kind::Radiator => {
            s.paint(IRON).post([0.0, 0.1, 0.0], 0.55, 0.16, 10);
            s.within(mul(&moved([0.0, 0.62, 0.0]), &turned(0, 0.12)), |s| {
                s.paint(COPPER).tube([-0.92, 0.0, 0.0], [0.92, 0.0, 0.0], 0.055, 0.055, 8);
                for k in 0..9 {
                    let x = k as f32 * 0.21 - 0.84;
                    s.paint(ENAMEL).block([x, 0.0, 0.0], [0.03, 1.2, 1.5]);
                    s.paint([1.0, 0.45, 0.18, 1.25]).block([x, 0.35, 0.0], [0.036, 0.05, 1.4]).block([x, 0.75, 0.0], [0.036, 0.05, 1.4]);
                }
                s.paint(BRASS).tube([-0.92, 1.2, 0.72], [0.92, 1.2, 0.72], 0.03, 0.03, 6).tube([-0.92, 1.2, -0.72], [0.92, 1.2, -0.72], 0.03, 0.03, 6);
            });
        }
        Kind::CrystalOven => {
            s.paint(IRON).post([0.0, 0.1, 0.0], 0.45, 1.25, 20);
            s.paint(BRASS).ring([0.0, 0.55, 0.0], 1.25, 0.07, 24).rivets([0.0, 0.32, 0.0], 1.26, 0.05, 20);
            tanks::vessel(s, [0.0, 0.62, 0.0], 0.62, 1.25, 6, [0.45, 0.78, 1.0, 3.22], 0.98);
            s.paint(COPPER).post([0.0, 1.9, 0.0], 0.2, 0.5, 14).dome([0.0, 2.1, 0.0], [0.5, 0.35, 0.5], 14);
            for k in 0..4 {
                s.within(turned(1, k as f32 * PI / 2.0 + PI / 4.0), |s| {
                    pipe(s, [1.05, 0.5, 0.0], [1.05, 1.65, 0.0], 0.06);
                    pipe(s, [1.05, 1.65, 0.0], [0.5, 2.1, 0.0], 0.06);
                });
            }
            gauge(s, 0, [0.0, 0.33, 1.25], 0.13);
        }
        Kind::Salvage => {
            // Old cabinets half in the ground, a derrick above them.
            for (x, z, a, h) in [(-1.0, -0.9, 0.12, 0.85), (-0.35, -1.0, -0.06, 0.6), (1.0, 0.9, -0.15, 0.7), (1.05, 0.2, 0.08, 0.45)] {
                s.within(mul(&moved([x, 0.08, z]), &turned(2, a)), |s| {
                    s.paint([0.22, 0.24, 0.25, 0.5]).of(skin::PLATE).block([0.0; 3], [0.5, h, 0.42]);
                    lamps(s, [0.0, h * 0.4, 0.21], [4, 2], 0.09);
                });
            }
            for (x, z) in [(-0.7, -0.7), (0.7, -0.7), (-0.7, 0.7), (0.7, 0.7)] {
                s.paint(DARK_WOOD).tube([x, 0.1, z], [x * 0.22, 2.75, z * 0.22], 0.06, 0.05, 6);
            }
            for k in 1..4 {
                let (y, r) = (0.1 + k as f32 * 0.65, 0.7 - k as f32 * 0.135);
                s.paint(IRON);
                for z in [-r, r] {
                    s.block([0.0, y, z], [r * 2.0, 0.05, 0.05]).block([z, y, 0.0], [0.05, 0.05, r * 2.0]);
                }
            }
            s.paint(BRASS).block([0.0, 2.72, 0.0], [0.45, 0.12, 0.45]);
            s.paint(COAL).of(skin::PLAIN).post([0.0, 0.1, 0.0], 0.03, 0.42, 14).paint(IRON).ring([0.0, 0.12, 0.0], 0.44, 0.06, 16);
            hall(s, [-0.95, 0.1, 0.95], [0.75, 0.6, 0.7], WOOD, BRASS);
            s.paint(SHEET_ROOF).gable([-0.95, 0.7, 0.95], [0.9, 0.3, 0.85]);
        }
        Kind::Fusion => {
            s.paint(IRON).post([0.0, 0.1, 0.0], 0.5, 1.8, 24);
            s.paint(BRASS).ring([0.0, 0.6, 0.0], 1.8, 0.08, 28).rivets([0.0, 0.35, 0.0], 1.81, 0.06, 28);
            s.paint(ENAMEL).of(skin::PLATE).ring([0.0, 1.2, 0.0], 1.15, 0.42, 28);
            for k in 0..8 {
                s.within(turned(1, k as f32 * TAU / 8.0), |s| {
                    s.within(mul(&moved([1.15, 1.2, 0.0]), &turned(0, PI / 2.0)), |s| { s.paint(COPPER).ring([0.0; 3], 0.47, 0.075, 16); });
                    s.paint(IRON).block([1.62, 0.55, 0.0], [0.16, 0.8, 0.2]);
                });
            }
            s.paint(COPPER).post([0.0, 0.6, 0.0], 1.35, 0.36, 14).dome([0.0, 1.95, 0.0], [0.36, 0.3, 0.36], 14);
            for (x, z) in [(-1.65, -1.65), (1.65, -1.65), (-1.65, 1.65), (1.65, 1.65)] {
                s.paint(IRON).post([x, 0.1, z], 1.4, 0.07, 8).paint(PLASTER).ball([x, 1.6, z], [0.1, 0.15, 0.1], 8);
            }
            gauge(s, 0, [0.0, 0.36, 1.8], 0.16);
        }
        _ => {}
    }
}

/// A worker of clockwork with a face of china.
pub fn synth(s: &mut Shape, step: f32) {
    let swing = 0.05 * sin(step);
    s.paint(BRASS).block([-0.035 , 0.0, swing], [0.045, 0.19, 0.05]).block([0.035, 0.0, -swing], [0.045, 0.19, 0.05]);
    s.paint(COPPER).taper([0.0, 0.18, 0.0], [0.13, 0.19, 0.09], 1.15);
    s.paint(GREEN_LIGHT).ball([0.0, 0.29, 0.045], [0.026; 3], 6);
    s.paint(IRON).tube([-0.085, 0.35, 0.0], [-0.1, 0.19, -swing], 0.018, 0.016, 5).tube([0.085, 0.35, 0.0], [0.1, 0.19, swing], 0.018, 0.016, 5);
    s.paint([0.86, 0.84, 0.78, 0.35]).ball([0.0, 0.435, 0.0], [0.05, 0.06, 0.05], 8);
    s.paint(BRASS).ring([0.0, 0.375, 0.0], 0.03, 0.012, 8).dome([0.0, 0.45, -0.006], [0.054, 0.052, 0.054], 8);
    s.paint(GREEN_LIGHT).ball([-0.019, 0.44, 0.043], [0.009; 3], 4).ball([0.019, 0.44, 0.043], [0.009; 3], 4);
}

/// The rocket, standing on its nozzles. The one that goes far away has rings
/// of crystal and four tanks at its sides.
pub fn rocket(s: &mut Shape, far: bool) {
    if far {
        s.within(sized([1.25; 3]), |s| {
            rocket(s, false);
            for y in [1.3, 1.75] {
                s.paint(BRASS).ring([0.0, y, 0.0], 0.82, 0.06, 28);
                s.paint([0.45, 0.85, 1.0, 1.8]).ring([0.0, y + 0.06, 0.0], 0.82, 0.03, 28);
            }
            for k in 0..4 {
                s.within(turned(1, k as f32 * PI / 2.0 + PI / 4.0), |s| {
                    s.paint(COPPER).post([0.60, 0.35, 0.0], 0.8, 0.17, 12).dome([0.60, 1.15, 0.0], [0.17, 0.16, 0.17], 12);
                    s.paint(IRON).tube([0.34, 1.5, 0.0], [0.8, 1.5, 0.0], 0.03, 0.03, 5);
                });
            }
        });
        return;
    }
    s.paint(COPPER).lathe([0.0; 3], &[[0.0, 0.30], [0.22, 0.17], [0.30, 0.17]], 14, true);
    s.paint(ENAMEL).of(skin::PLATE).lathe([0.0, 0.28, 0.0], &[[0.0, 0.30], [0.15, 0.36], [1.5, 0.36], [2.1, 0.30], [2.55, 0.18], [2.85, 0.03]], 18, true);
    s.paint(BRASS);
    for y in [0.42, 1.05, 1.72] {
        s.ring([0.0, y, 0.0], 0.365, 0.028, 20);
    }
    s.rivets([0.0, 0.72, 0.0], 0.362, 0.03, 16).post([0.0, 3.1, 0.0], 0.32, 0.018, 6);
    for k in 0..4 {
        s.within(turned(1, k as f32 * PI / 2.0), |s| {
            s.paint(VERDIGRIS).of(skin::PLATE);
            s.quad([[0.32, 0.35, 0.02], [0.72, 0.0, 0.02], [0.72, 0.28, 0.02], [0.34, 1.05, 0.02]]).quad([[0.34, 1.05, -0.02], [0.72, 0.28, -0.02], [0.72, 0.0, -0.02], [0.32, 0.35, -0.02]]);
            s.quad([[0.72, 0.0, 0.02], [0.72, 0.0, -0.02], [0.72, 0.28, -0.02], [0.72, 0.28, 0.02]]);
            s.within(mul(&moved([0.0, 1.98, 0.35]), &turned(0, PI / 2.0 - 0.12)), |s| { s.paint(BRASS).ring([0.0; 3], 0.095, 0.025, 12); });
            s.paint(WINDOW).tube([0.0, 1.98, 0.30], [0.0, 1.98, 0.355], 0.09, 0.09, 10);
        });
    }
}

pub fn moving(s: &mut Shape, kind: Kind, level: u8, t: f32, progress: f32, light: f32) {
    let up = |k: f32| 0.5 - 0.5 * cos(k * TAU);
    let gear = |s: &mut Shape, at: V3, side: f32, a: f32, r: f32, teeth: usize, paint: Paint| {
        s.within(mul(&moved(at), &turned(1, side)), |s| { s.within(turned(2, a), |s| { s.paint(paint).gear(r, r * 0.24, teeth); }); });
    };
    match kind {
        Kind::House if level >= 4 => {
            s.within(mul(&moved([0.0, 2.1, 0.0]), &turned(1, t * 0.4)), |s| { s.paint(BRASS).post([0.0; 3], 0.16, 0.02, 5).block([0.0, 0.14, 0.0], [0.4, 0.02, 0.05]); });
        }
        Kind::House => {
            s.paint([0.3, 1.0, 0.5, if fract(t * 0.7) < 0.5 { 1.95 } else { 1.1 }]).ball([0.55, 2.55, -0.45], [0.06; 3], 6);
        }
        Kind::WaterWheel => {
            s.within(mul(&moved([0.40, 0.88, 0.20]), &turned(2, -t * 1.3)), |s| {
                for z in [-0.26, 0.26] {
                    s.within(moved([0.0, 0.0, z]), |s| { s.paint(IRON).wheel(0.80, 0.07, 8); });
                }
                for k in 0..12 {
                    s.within(turned(2, k as f32 * TAU / 12.0), |s| { s.paint(WOOD).block([0.0, 0.58, 0.0], [0.05, 0.24, 0.56]); });
                }
                s.paint(BRASS).tube([0.0, 0.0, -0.55], [0.0, 0.0, 0.55], 0.06, 0.06, 8);
            });
            gear(s, [0.40, 0.88, 0.78], 0.0, -t * 1.3, 0.24, 9, BRASS);
        }
        Kind::Pump => {
            let y = 0.16 * sin(t * 3.0);
            s.paint(STEEL).post([0.45, 0.82, 0.0], 0.42 + y, 0.035, 6);
            s.paint(IRON).tube([-0.15, 1.35 - y * 0.8, 0.0], [0.55, 1.26 + y, 0.0], 0.045, 0.04, 6).tube([0.12, 0.8, 0.0], [0.12, 1.31, 0.0], 0.04, 0.04, 6);
        }
        Kind::TractorYard => gear(s, [0.29, 0.75, -0.1], PI / 2.0, t, 0.24, 9, BRASS),
        Kind::Acre => {
            // The corn grows from green to gold.
            let k = progress;
            let paint = match level {
                1 => [0.44, 0.51, 0.14, 0.0],
                2 => [0.15, 0.56, 0.22, 0.0],
                3 => [0.33, 0.44, 0.81, 0.0],
                4 => [0.45, 0.55, 0.26, 0.0],
                _ => [mix(0.24, 0.74, k), mix(0.42, 0.56, k), mix(0.12, 0.20, k), 0.0],
            };
            let (n, thick) = if s.far() { (7, 0.07) } else { (15, 0.035) };
            for row in 0..12 {
                let z = row as f32 * 0.31 - 1.70;
                for i in 0..n {
                    let h = hash(row * 40 + i);
                    let x = (i as f32 + 0.5) / n as f32 * 3.6 - 1.8 + unit(h) * 0.1;
                    if level == 1 {
                        s.paint(paint).ball([x, 0.09, z], [0.09, 0.05 + 0.08 * k, 0.10], 4);
                        continue;
                    }
                    if level == 4 && h % 4 != 0 { continue; }
                    let tall = (0.05 + if level == 2 { 0.42 } else { 0.24 } * k) * (0.8 + 0.4 * unit(hash(h)));
                    if level == 3 && k > 0.35 {
                        s.paint(paint).ball([x, 0.08 + tall, z], [0.04, 0.02, 0.04], 4);
                    }
                    if level == 2 && i % 4 == 0 {
                        s.paint(WOOD).post([x, 0.05, z], 0.55, 0.016, 4);
                    }
                    s.paint(paint).tube([x, 0.08, z], [x + 0.03 * sin(t * 1.3 + x * 2.0), 0.08 + tall, z], thick, 0.012, 3);
                }
            }
        }
        _ if kind.leisure() => super::leisure::moving(s, kind, t, light),
        Kind::BusYard => gear(s, [-0.35, 1.32, 0.585], 0.0, t * 0.4, 0.1, 8, COPPER),
        Kind::Bakery => gear(s, [0.77, 0.75, -0.25], PI / 2.0, t, 0.2, 8, COPPER),
        Kind::Drones => {
            s.within(mul(&moved([0.0, 2.35, 0.0]), &turned(1, t * 1.6)), |s| { s.paint(BRASS).ring([0.0; 3], 0.16, 0.015, 12).tube([0.0; 3], [0.3, 0.05, 0.0], 0.02, 0.05, 6); });
        }
        Kind::Yard => {
            let x = 1.2 * sin(t * 0.25);
            s.paint(BRASS).block([x, 2.47, 0.42], [0.2, 0.12, 1.55]);
            let low = 0.5 * up(fract(t * 0.05));
            s.paint(COAL).tube([x, 2.47, 0.42], [x, 1.95 - low, 0.42], 0.012, 0.012, 4).paint(STEEL).ball([x, 1.93 - low, 0.42], [0.06, 0.08, 0.06], 6);
            gear(s, [-1.4, 0.8, -0.54], 0.0, t, 0.26, 10, BRASS);
        }
        Kind::Computer => {
            // Thoughts run through the lamps.
            for x in [-0.85f32, 0.0, 0.85] {
                let i = hash(floor(t * 7.0) as i32 as u32 ^ (x * 100.0) as i32 as u32) % 24;
                s.paint([0.7, 1.0, 0.8, 1.0 + light * 0.95]).block([x + ((i % 6) as f32 + 0.5) * 0.115 - 0.345, 0.44 + (i / 6) as f32 * 0.115, 0.815], [0.06, 0.06, 0.02]);
            }
            for (x, a) in [(-1.34, t * 2.0), (1.34, -t * 2.0)] {
                gear(s, [x, 0.55, 0.0], PI / 2.0, a, 0.26, 10, BRASS);
            }
        }
        Kind::ElectricBoiler => {
            let k = light * (0.9 + 0.1 * sin(t * 9.0));
            s.paint([1.0, 0.30 + 0.25 * k, 0.10, 0.3 + 1.6 * k]);
            for i in 0..4 {
                let y = 0.50 + i as f32 * 0.09;
                s.tube([-0.38, y, 0.53], [-0.02, y + 0.04, 0.53], 0.02, 0.02, 6);
            }
        }
        Kind::RadioShop => {
            let k = fract(t * 0.8);
            s.paint([0.4, 1.0, 0.6, 1.0 + 0.9 * light * (1.0 - k)]).ring([0.55, 2.5, 0.0], 0.05 + 0.4 * k, 0.012, 12);
        }
        Kind::Greenhouse => {
            for i in 0..5 {
                let k = fract(t * 0.9 + i as f32 * 0.2);
                s.paint([0.6, 0.85, 1.0, 0.8]).ball([i as f32 * 0.5 - 1.0, 1.3 - k * 0.7, 0.0], [0.012, 0.03, 0.012], 4);
            }
        }
        Kind::Pharmacy => tanks::bubbles(s, [0.75, 0.14, -0.72], 0.06, 0.15, t, 5, [1.0, 0.6, 0.7, 1.6]),
        Kind::SuitShop => gear(s, [0.84, 0.65, -0.1], PI / 2.0, t * 1.5, 0.2, 8, BRASS),
        Kind::HullShop => {
            // The rivet hammer goes round the ring.
            s.within(mul(&moved([1.0, 0.72, 0.42]), &turned(2, t * 0.6)), |s| {
                let k = 0.46 + 0.06 * up(fract(t * 3.0));
                s.paint(STEEL).post([0.0, k, 0.0], 0.2, 0.04, 6).paint([1.0, 0.6, 0.2, 1.0 + 0.95 * light]).ball([0.0, 0.47, 0.0], [0.035; 3], 5);
            });
            gear(s, [0.54, 0.7, 0.0], PI / 2.0, t, 0.3, 11, COPPER);
        }
        Kind::FuelShop => tanks::bubbles(s, [-0.45, 0.3, 0.45], 0.2, 0.5, t, 12, [1.0, 0.85, 0.45, 1.8]),
        Kind::SynthHall => {
            for (i, x) in [-0.5, 0.5].into_iter().enumerate() {
                let k = 0.5 + 0.5 * sin(t * 1.7 + i as f32 * 2.0);
                s.paint([0.3, 1.0, 0.5, 1.0 + 0.9 * light * k]).block([x, 0.3, 0.66], [0.13, 0.42 * k + 0.02, 0.03]);
            }
            s.within(moved([1.15, 0.12, 1.05 - 0.1 * sin(t)]), |s| { s.within(turned(1, t * 0.4), |s| synth(s, t * 5.0)); });
        }
        Kind::CrystalOven => {
            s.within(mul(&moved([0.0, 0.75, 0.0]), &turned(1, t * 0.5)), |s| {
                let k = 0.25 + 0.75 * progress;
                s.paint([0.45, 0.85, 1.0, 1.45 + 0.4 * light]);
                s.tube([0.0, 0.0, 0.0], [0.0, 0.7 * k, 0.0], 0.13 * k, 0.17 * k, 6).tube([0.0, 0.7 * k, 0.0], [0.0, 1.05 * k, 0.0], 0.17 * k, 0.0, 6);
                for i in 0..3 {
                    let a = i as f32 * TAU / 3.0;
                    s.tube([0.0; 3], [cos(a) * 0.32 * k, 0.55 * k, sin(a) * 0.32 * k], 0.08 * k, 0.0, 5);
                }
            });
        }
        Kind::Salvage => {
            let y = 2.1 - 1.7 * up(progress);
            s.paint(COAL).tube([0.0, 2.72, 0.0], [0.0, y, 0.0], 0.014, 0.014, 4).paint(STEEL).block([0.0, y - 0.14, 0.0], [0.2, 0.14, 0.2]);
            if progress > 0.5 {
                s.paint(GREEN_LIGHT).block([0.0, y - 0.24, 0.0], [0.13, 0.08, 0.13]);
            }
            gear(s, [0.0, 2.85, 0.3], 0.0, progress * 12.0, 0.2, 8, BRASS);
        }
        Kind::Fusion => {
            let k = light * (0.9 + 0.1 * sin(t * 11.0));
            s.paint([PLASMA[0], PLASMA[1], PLASMA[2], 1.0 + 0.95 * k]).ring([0.0, 1.64, 0.0], 1.15, 0.05, 28);
            for i in 0..3 {
                let a = t * 2.2 + i as f32 * TAU / 3.0;
                s.paint([0.9, 0.95, 1.0, 1.0 + 0.98 * light]).ball([cos(a) * 1.15, 1.66, sin(a) * 1.15], [0.10, 0.06, 0.10], 7);
            }
            s.within(mul(&moved([0.0, 2.35, 0.0]), &turned(1, t * 0.8)), |s| { s.paint(BRASS).ring([0.0; 3], 0.3, 0.025, 16); });
        }
        _ => {}
    }
}

pub fn vents(kind: Kind) -> &'static [(V3, bool)] {
    match kind {
        Kind::SteamTank => &[([0.0, 1.75, 0.0], false)],
        Kind::ElectricBoiler => &[([-0.2, 1.98, 0.0], false)],
        Kind::TractorYard => &[([0.05, 2.0, -0.5], true)],
        _ if kind.leisure() => super::leisure::vents(kind),
        Kind::BusYard => &[([-1.05, 2.0, -0.45], true)],
        Kind::Bakery => &[([0.5, 2.05, -0.3], false)],
        Kind::Yard => &[([1.65, 2.7, -1.2], true)],
        Kind::Pharmacy => &[([0.75, 1.1, 0.35], false)],
        Kind::SuitShop => &[([-0.55, 1.9, -0.45], false)],
        Kind::HullShop => &[([-1.15, 2.3, -0.5], true)],
        Kind::FuelShop => &[([0.1, 1.85, -0.42], false)],
        _ => &[],
    }
}
