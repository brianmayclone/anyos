//! What every building looks like. `model` is the part that stands still,
//! `moving` everything that turns, strikes or bubbles while it works.

mod print;

pub(super) use print::delivered;

use super::dials::{mounted, Dial};
use super::shape::*;
use super::tanks;
use crate::math::*;
use crate::rules::Kind;

const UP: M4 = ONE;
/// The shaft of a windmill. Its sails clear the highest pylon.
const HUB: f32 = 4.7;

/// How far a building goes from its middle on the ground, for what is in sight.
pub(super) fn reach(kind: Kind) -> f32 {
    if kind == Kind::Wind { HUB + 1.6 } else { super::scene::REACH }
}

pub(super) fn plinth(s: &mut Shape, w: f32, d: f32) {
    s.paint(STONE).taper([0.0, 0.0, 0.0], [w - 0.06, 0.12, d - 0.06], 0.97);
}

/// Walls with posts at the corners, a plinth, pillars and a cornice.
pub(super) fn hall(s: &mut Shape, at: V3, [w, h, d]: V3, wall: Paint, beam: Paint) {
    s.paint(wall).block(at, [w, h, d]);
    for (sx, sz) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
        s.paint(beam).block([at[0] + sx * w / 2.0, at[1], at[2] + sz * d / 2.0], [0.09, h + 0.02, 0.09]);
    }
    s.block([at[0], at[1] + h - 0.05, at[2]], [w + 0.1, 0.08, d + 0.1]);
    if !s.fine {
        return;
    }
    s.paint(STONE).taper([at[0], at[1], at[2]], [w + 0.07, 0.09, d + 0.07], 0.985);
    if wall == BRICK || wall == SOOT_BRICK {
        // Rows of standing bricks below the eaves.
        for (y, k) in [(0.17, 0.035), (0.125, 0.055), (0.08, 0.075)] {
            s.paint(wall).block([at[0], at[1] + h - y, at[2]], [w + k, 0.045, d + k]);
        }
        let teeth = |s: &mut Shape, long: f32, out: f32, side: f32| {
            let n = (long / 0.085) as usize;
            s.within(mul(&moved([at[0], at[1] + h - 0.215, at[2]]), &turned(1, side)), |s| {
                for i in 0..n {
                    s.block([(i as f32 + 0.5) / n as f32 * long - long / 2.0, 0.0, out], [0.04, 0.045, 0.045]);
                }
            });
        };
        for side in [0.0, PI] {
            teeth(s, w - 0.1, d / 2.0, side);
            teeth(s, d - 0.1, w / 2.0, side + PI / 2.0);
        }
    } else if wall == IRON || wall == BOILER {
        s.paint(BRASS);
        for (long, out, side) in [(w, d / 2.0, 0.0), (w, d / 2.0, PI), (d, w / 2.0, PI / 2.0), (d, w / 2.0, -PI / 2.0)] {
            s.within(mul(&moved(at), &turned(1, side)), |s| {
                let n = (long / 0.12) as usize;
                for i in 0..n {
                    for y in [0.13, h - 0.09] {
                        s.ball([(i as f32 + 0.5) / n as f32 * long - long / 2.0, y, out], [0.014; 3], 5);
                    }
                }
            });
        }
    }
}
/// Windows along a wall that looks to +z or, turned, to another side. Real
/// cards show an arch of bricks, a keystone, a sill and many small panes.
pub(super) fn windows(s: &mut Shape, side: u8, at: V3, count: usize, gap: f32, [w, h]: [f32; 2]) {
    s.within(mul(&moved(at), &turned(1, f32::from(side) * PI / 2.0)), |s| {
        for i in 0..count {
            let x = (i as f32 - (count - 1) as f32 / 2.0) * gap;
            if !s.fine {
                s.paint(BRASS).block([x, -0.03, 0.0], [w + 0.06, h + 0.06, 0.05]);
                s.paint(WINDOW).block([x, 0.0, 0.01], [w, h, 0.06]);
                s.paint(IRON).block([x, 0.0, 0.02], [0.018, h, 0.06]).block([x, h * 0.55, 0.02], [w, 0.018, 0.06]);
                continue;
            }
            const N: usize = 8;
            let (r, rise) = (w / 2.0, w * 0.34);
            let arch = |k: usize, more: f32| { let a = PI * (1.0 - k as f32 / N as f32); [x + cos(a) * (r + more), h - rise + sin(a) * (rise + more)] };
            let z = 0.022;
            // Glass, below square, above round.
            s.paint(WINDOW).quad([[x - r, 0.0, z], [x + r, 0.0, z], [x + r, h - rise, z], [x - r, h - rise, z]]);
            for k in 0..N {
                let (p, q) = (arch(k, 0.0), arch(k + 1, 0.0));
                s.paint(WINDOW).tri([[x, h - rise, z], [q[0], q[1], z], [p[0], p[1], z]], [[0.0, 0.0, 1.0]; 3]);
                // The arch, brick by brick.
                let (a, b) = (arch(k, 0.012), arch(k + 1, 0.012));
                let (c, d) = (arch(k, 0.058), arch(k + 1, 0.058));
                s.paint(SOOT_BRICK).of(super::skin::LIME);
                let f = 0.042;
                s.quad([[a[0], a[1], f], [b[0], b[1], f], [d[0], d[1], f], [c[0], c[1], f]]);
                s.quad([[c[0], c[1], f], [d[0], d[1], f], [d[0], d[1], 0.0], [c[0], c[1], 0.0]]);
                s.quad([[p[0], p[1], 0.0], [q[0], q[1], 0.0], [b[0], b[1], f], [a[0], a[1], f]]);
            }
            s.paint(STONE).block([x, h - 0.012, 0.028], [0.042, 0.085, 0.05]).block([x, -0.045, 0.03], [w + 0.09, 0.035, 0.075]);
            s.paint(IRON).of(super::skin::BRUSHED);
            for side in [-1.0, 1.0] {
                s.block([x + side * r, 0.0, 0.02], [0.018, h - rise, 0.04]);
            }
            for k in 1..3 {
                s.block([x - r + w * k as f32 / 3.0, 0.0, 0.022], [0.009, h - rise * 0.18, 0.018]);
            }
            let rows = ((h / 0.085) as usize).max(3);
            for k in 1..rows {
                s.block([x, (h - rise * 0.6) * k as f32 / (rows - 1) as f32, 0.022], [w, 0.009, 0.018]);
            }
        }
    });
}
pub(super) fn door(s: &mut Shape, side: u8, at: V3) {
    s.within(mul(&moved(at), &turned(1, f32::from(side) * PI / 2.0)), |s| {
        s.paint(BRASS).block([0.0, 0.0, 0.0], [0.34, 0.56, 0.05]);
        s.paint(DARK_WOOD).block([0.0, 0.0, 0.01], [0.27, 0.51, 0.06]);
        s.paint(LAMP).block([0.0, 0.62, 0.05], [0.07, 0.09, 0.07]);
    });
}
pub(super) fn stack(s: &mut Shape, at: V3, h: f32, r: f32, paint: Paint) {
    if s.fine {
        // Wider at foot and mouth, with hoops and a black throat.
        s.paint(paint).lathe(at, &[[0.0, r * 1.28], [h * 0.05, r * 1.28], [h * 0.07, r * 1.04], [h * 0.86, r * 0.80], [h * 0.88, r * 0.95], [h * 0.95, r * 1.08], [h, r * 1.08], [h, r * 0.7]], 10, false);
        s.paint(COAL).of(super::skin::PLAIN).lathe([at[0], at[1] + h - 0.02, at[2]], &[[0.0, r * 0.72], [0.0, 0.0]], 10, false);
        s.paint(IRON).of(super::skin::BRUSHED);
        for k in [0.22, 0.45, 0.68] {
            let q = r * mix(1.04, 0.80, (k - 0.07) / 0.79);
            s.lathe([at[0], at[1] + h * k, at[2]], &[[0.0, q], [0.0, q + 0.008], [0.022, q + 0.008], [0.022, q]], 10, false);
        }
        return;
    }
    s.paint(paint).tube(at, [at[0], at[1] + h, at[2]], r, r * 0.8, 10);
    let top = [at[0], at[1] + h - 0.04, at[2]];
    s.paint(BRASS).ring(top, r * 0.86, r * 0.2, 10).ring([at[0], at[1] + h * 0.45, at[2]], r * 0.92, r * 0.12, 10);
}
/// A steam gauge on a wall, like the one in the bar above.
pub(super) fn gauge(s: &mut Shape, side: u8, at: V3, r: f32) {
    mounted(s, Dial::Steam, side, at, r);
}
/// A standing kettle with hoops and a round top.
pub(super) fn kettle(s: &mut Shape, at: V3, r: f32, h: f32, paint: Paint) {
    s.paint(paint).post(at, h, r, 14).dome([at[0], at[1] + h, at[2]], [r, r * 0.55, r], 14);
    s.paint(BRASS);
    for k in [0.12, 0.88] {
        s.ring([at[0], at[1] + h * k, at[2]], r, 0.03, 14);
    }
    s.rivets([at[0], at[1] + h * 0.5, at[2]], r + 0.005, 0.035, 12);
}
pub(super) fn saw_roof(s: &mut Shape, [x, y, z]: V3, [w, h, d]: V3, teeth: usize) {
    let step = w / teeth as f32;
    for i in 0..teeth {
        let a = x - w / 2.0 + i as f32 * step;
        let b = a + step;
        let (f, k) = (z + d / 2.0, z - d / 2.0);
        s.paint(SHEET_ROOF).quad([[a, y, f], [b, y + h, f], [b, y + h, k], [a, y, k]]);
        s.paint([1.0, 0.75, 0.38, 2.7]).quad([[b, y, k], [b, y + h, k], [b, y + h, f], [b, y, f]]);
        s.paint(IRON).tri([[a, y, f], [b, y, f], [b, y + h, f]], [[0.0, 0.0, 1.0]; 3]);
        s.tri([[b, y, k], [a, y, k], [b, y + h, k]], [[0.0, 0.0, -1.0]; 3]);
    }
}
/// A lamp on a pole.
pub fn lantern(s: &mut Shape, at: V3) {
    s.paint(IRON).post(at, 0.72, 0.022, 5).block([at[0], 0.0, at[2]], [0.09, 0.06, 0.09]);
    s.paint(LAMP).block([at[0], at[1] + 0.72, at[2]], [0.09, 0.12, 0.09]);
    s.paint(BRASS).taper([at[0], at[1] + 0.84, at[2]], [0.13, 0.06, 0.13], 0.2);
}
pub(super) fn crate_box(s: &mut Shape, at: V3, k: f32) {
    s.paint(WOOD).block(at, [k, k, k]);
    s.paint(BRASS).block([at[0], at[1] + k * 0.42, at[2]], [k * 1.04, k * 0.14, k * 1.04]);
}

/// The look of a fusion chamber from an older game, and how much smaller it is.
pub(super) const SMALL: u32 = 2;
pub(super) const SHRUNK: f32 = 0.8;

pub fn model(kind: Kind, level: u8, look: u32, how: Detail) -> Shape {
    build(Shape::new(how), kind, level, look)
}

/// The same for the isle, where the needles of its instruments move.
pub(super) fn live(kind: Kind, level: u8, look: u32, how: Detail) -> Shape {
    build(Shape::live(how), kind, level, look)
}

fn build(mut shape: Shape, kind: Kind, level: u8, look: u32) -> Shape {
    let s = &mut shape;
    if kind == Kind::Fusion && look == SMALL {
        s.m = sized([SHRUNK; 3]);
    }
    let [w, d] = kind.spec().size.map(|v| v as f32);
    if !matches!(kind, Kind::Solar | Kind::Acre) {
        plinth(s, w, d);
    }
    match kind {
        Kind::Playground => super::campus::playground(s),
        Kind::Kindergarten => super::campus::kindergarten(s),
        Kind::School => super::campus::school(s),
        Kind::Heart => super::heart::model(s),
        Kind::Printworks => print::printworks(s),
        Kind::ReadingBox => print::reading_box(s),
        Kind::Depot => super::depot::model(s),
        Kind::Dock => {
            s.paint(WOOD).block([0.0, 0.1, 0.0], [2.9, 0.08, 2.9]);
            s.paint(IRON);
            for (x, z) in [(-0.4, -0.4), (0.4, -0.4), (-0.4, 0.4), (0.4, 0.4)] {
                s.tube([x, 0.1, z], [x * 0.3, 3.4, z * 0.3], 0.05, 0.035, 6);
            }
            for k in 1..6 {
                let (y, r) = (0.1 + k as f32 * 0.55, 0.42 - k as f32 * 0.047);
                s.block([0.0, y, r], [r * 2.0, 0.04, 0.04]).block([0.0, y, -r], [r * 2.0, 0.04, 0.04]);
                s.block([r, y, 0.0], [0.04, 0.04, r * 2.0]).block([-r, y, 0.0], [0.04, 0.04, r * 2.0]);
            }
            s.paint(BRASS).ring([0.0, 3.4, 0.0], 0.22, 0.05, 12).post([0.0, 3.4, 0.0], 0.5, 0.05, 8);
            s.paint(LAMP).ball([0.0, 3.98, 0.0], [0.1; 3], 8);
            hall(s, [-0.9, 0.15, 0.9], [0.9, 0.7, 0.9], WOOD, BRASS);
            s.paint(VERDIGRIS).dome([-0.9, 0.85, 0.9], [0.56, 0.4, 0.56], 12);
            windows(s, 0, [-0.9, 0.42, 1.36], 2, 0.38, [0.2, 0.26]);
            for (x, z, k) in [(0.9, 0.9, 0.36), (1.15, 0.5, 0.26), (0.7, 1.2, 0.24), (0.95, 0.9, 0.0)] {
                if k > 0.0 { crate_box(s, [x, 0.18, z], k); }
            }
        }
        Kind::House if level == 2 => {
            let tall = 1.15 + unit(look) * 0.35;
            hall(s, [0.0, 0.1, 0.0], [1.5, tall, 1.3], if look & 1 == 0 { BRICK } else { SOOT_BRICK }, BRASS);
            s.paint(COPPER_ROOF).gable([0.0, 0.1 + tall, 0.0], [1.66, 0.66, 1.5]);
            windows(s, 0, [0.28, 0.35, 0.65], 2, 0.42, [0.2, 0.3]);
            windows(s, 0, [0.0, 0.88, 0.65], 3, 0.42, [0.2, 0.28]);
            windows(s, 2, [0.0, 0.5, -0.65], 3, 0.44, [0.2, 0.36]);
            windows(s, 1, [0.75, 0.6, 0.0], 2, 0.5, [0.2, 0.34]);
            windows(s, 3, [-0.75, 0.6, 0.0], 2, 0.5, [0.2, 0.34]);
            door(s, 0, [-0.46, 0.1, 0.65]);
            gauge(s, 0, [0.0, 0.42 + tall, 0.52], 0.17);
            stack(s, [0.52, 0.5 + tall, -0.3], 0.62, 0.09, BRICK);
            super::life::bench(s);
            s.paint(BRASS).tube([-0.83, 0.1, 0.45], [-0.83, 0.2 + tall, 0.45], 0.04, 0.04, 6);
        }
        Kind::House if level < 2 => {
            // A hut from an old kettle, a boat or boards.
            match look % 3 {
                0 => {
                    s.paint(BOILER).within(mul(&moved([0.0, 0.62, 0.0]), &turned(2, PI / 2.0)), |s| { s.post([0.0, -0.72, 0.0], 1.44, 0.6, 14); });
                    s.paint(BRASS);
                    for x in [-0.72, 0.0, 0.72] {
                        s.within(mul(&moved([x, 0.62, 0.0]), &turned(2, PI / 2.0)), |s| { s.ring([0.0; 3], 0.6, 0.035, 14); });
                    }
                    s.paint(STONE).block([0.0, 0.1, 0.0], [1.3, 0.2, 0.9]);
                    windows(s, 1, [0.73, 0.55, 0.0], 1, 1.0, [0.34, 0.3]);
                }
                1 => {
                    hall(s, [0.0, 0.1, 0.0], [1.35, 0.72, 1.15], WOOD, DARK_WOOD);
                    s.paint(SHEET_ROOF).gable([0.0, 0.82, 0.0], [1.55, 0.52, 1.4]);
                    windows(s, 1, [0.68, 0.36, 0.0], 2, 0.45, [0.2, 0.26]);
                }
                _ => {
                    hall(s, [0.0, 0.1, 0.0], [1.3, 0.62, 1.1], PLASTER, DARK_WOOD);
                    // The hull of a boat as a roof.
                    s.paint(DARK_WOOD).dome([0.0, 0.7, 0.0], [0.95, 0.55, 0.68], 12);
                    s.paint(COPPER).tube([-0.95, 0.73, 0.0], [0.95, 0.73, 0.0], 0.05, 0.05, 6);
                    windows(s, 3, [-0.65, 0.32, 0.0], 2, 0.42, [0.2, 0.24]);
                }
            }
            door(s, 0, [-0.25, 0.1, 0.58]);
            windows(s, 0, [0.32, 0.38, 0.58], 1, 1.0, [0.22, 0.24]);
            s.within(mul(&moved([0.42, 0.8, -0.3]), &turned(2, -0.08)), |s| stack(s, [0.0; 3], 0.75, 0.075, IRON));
            crate_box(s, [0.75, 0.12, 0.72], 0.2);
            super::life::bench(s);
        }
        Kind::Condenser => tanks::condenser(s),
        Kind::Tank => tanks::algae(s),
        Kind::Kitchen => {
            hall(s, [-0.1, 0.1, 0.0], [1.4, 0.8, 1.45], PLASTER, DARK_WOOD);
            s.paint(CLAY).gable([-0.1, 0.9, 0.0], [1.6, 0.62, 1.7]);
            windows(s, 0, [0.05, 0.38, 0.73], 2, 0.5, [0.26, 0.3]);
            windows(s, 3, [-0.8, 0.38, 0.0], 2, 0.55, [0.26, 0.3]);
            door(s, 0, [-0.55, 0.1, 0.73]);
            stack(s, [0.35, 0.9, -0.4], 1.1, 0.13, BRICK);
            s.paint(COPPER).ball([0.78, 0.42, 0.35], [0.26, 0.3, 0.26], 10);
            s.paint(IRON).post([0.78, 0.1, 0.35], 0.12, 0.2, 8);
            // A pot as the sign above the door.
            s.paint(BRASS).ball([-0.55, 1.0, 0.92], [0.13, 0.1, 0.13], 8).tube([-0.55, 1.1, 0.7], [-0.55, 1.1, 0.95], 0.02, 0.02, 4);
        }
        Kind::Press => {
            s.paint(IRON).block([0.0, 0.1, 0.0], [1.0, 0.3, 0.9]);
            for x in [-0.42, 0.42] {
                s.paint(BRASS).post([x, 0.4, 0.0], 1.35, 0.075, 8);
            }
            s.paint(IRON).block([0.0, 1.72, 0.0], [1.15, 0.24, 0.6]);
            s.paint(BRASS).rivets([0.0, 1.84, 0.0], 0.42, 0.06, 8);
            s.paint(WOOD).taper([0.72, 0.5, 0.45], [0.4, 0.5, 0.5], 1.4);
            s.paint(DARK_WOOD).post([0.72, 0.1, 0.45], 0.42, 0.06, 5);
            for (x, z, y) in [(-0.7, 0.6, 0.12), (-0.5, 0.72, 0.12), (-0.62, 0.66, 0.24)] {
                s.paint(COAL).block([x, y, z], [0.2, 0.12, 0.13]);
            }
        }
        Kind::Catcher => {
            s.paint(IRON).post([0.0, 0.1, 0.0], 0.35, 0.52, 14);
            s.paint(BRASS).ring([0.0, 0.45, 0.0], 0.5, 0.05, 16);
            s.paint(WOOD).block([-0.65, 0.1, 0.65], [0.55, 0.3, 0.5]);
            s.paint(STEEL).block([-0.7, 0.4, 0.62], [0.24, 0.12, 0.2]).block([-0.55, 0.38, 0.75], [0.16, 0.18, 0.12]);
            s.paint(COPPER).block([-0.6, 0.42, 0.55], [0.14, 0.1, 0.22]);
        }
        Kind::Sorter => {
            hall(s, [-0.4, 0.1, 0.0], [1.9, 0.95, 1.6], BRICK, IRON);
            saw_roof(s, [-0.4, 1.05, 0.0], [2.0, 0.42, 1.7], 3);
            windows(s, 0, [-0.4, 0.4, 0.8], 4, 0.44, [0.26, 0.4]);
            windows(s, 2, [-0.4, 0.4, -0.8], 4, 0.44, [0.26, 0.4]);
            s.paint(IRON).tube([0.85, 0.1, -0.35], [0.85, 0.9, -0.35], 0.05, 0.05, 6).tube([1.25, 0.1, -0.35], [1.25, 0.9, -0.35], 0.05, 0.05, 6);
            s.paint(COPPER).taper([1.05, 0.7, -0.35], [0.5, 0.5, 0.6], 1.35);
            crate_box(s, [0.95, 0.12, 0.62], 0.3);
            stack(s, [-1.05, 1.1, -0.45], 0.9, 0.12, IRON);
        }
        Kind::Foundry => {
            s.paint(BRICK).taper([-0.15, 0.1, -0.1], [1.3, 1.25, 1.3], 0.62);
            s.paint(IRON).block([-0.15, 1.33, -0.1], [0.9, 0.09, 0.9]).block([-0.15, 0.62, -0.1], [1.12, 0.07, 1.12]);
            stack(s, [-0.15, 1.4, -0.1], 0.95, 0.24, BRICK);
            s.paint(FIRE).block([-0.15, 0.16, 0.5], [0.42, 0.3, 0.12]);
            s.paint(IRON).block([-0.15, 0.46, 0.55], [0.56, 0.08, 0.1]);
            s.paint(IRON).block([0.68, 0.1, 0.3], [0.4, 0.16, 0.8]);
            s.paint(BRASS);
            for (x, y, z) in [(0.6, 0.26, 0.1), (0.76, 0.26, 0.1), (0.68, 0.34, 0.1), (0.6, 0.26, 0.45), (0.76, 0.26, 0.45)] {
                s.taper([x, y, z], [0.13, 0.08, 0.26], 0.75);
            }
        }
        Kind::GearShop => {
            hall(s, [0.0, 0.1, -0.1], [1.65, 1.0, 1.35], SOOT_BRICK, BRASS);
            s.paint(SHEET_ROOF).gable([0.0, 1.1, -0.1], [1.8, 0.5, 1.55]);
            windows(s, 1, [0.83, 0.42, -0.1], 2, 0.5, [0.26, 0.4]);
            windows(s, 3, [-0.83, 0.42, -0.1], 2, 0.5, [0.26, 0.4]);
            door(s, 0, [-0.55, 0.1, 0.58]);
            stack(s, [0.5, 1.2, -0.5], 0.75, 0.1, COPPER);
        }
        Kind::Weaver => {
            hall(s, [0.0, 0.1, 0.0], [1.6, 0.85, 1.4], WOOD, BRASS);
            s.paint(VERDIGRIS).gable([0.0, 0.95, 0.0], [1.78, 0.6, 1.62]);
            windows(s, 0, [0.2, 0.4, 0.7], 2, 0.5, [0.32, 0.36]);
            door(s, 0, [-0.52, 0.1, 0.7]);
            for (i, c) in [[0.62, 0.18, 0.16, 0.0], [0.20, 0.36, 0.42, 0.0], [0.78, 0.62, 0.30, 0.0]].into_iter().enumerate() {
                s.paint(c).block([-0.45 + i as f32 * 0.4, 0.55, -0.86], [0.3, 0.42, 0.03]);
            }
            s.paint(BRASS).tube([-0.75, 0.98, -0.86], [0.75, 0.98, -0.86], 0.025, 0.025, 5);
        }
        Kind::Smith => {
            s.paint(DARK_WOOD);
            for (x, z) in [(-0.8, -0.7), (0.8, -0.7), (-0.8, 0.7), (0.8, 0.7)] {
                s.block([x, 0.1, z], [0.11, 1.0, 0.11]);
            }
            s.paint(SHEET_ROOF).gable([0.0, 1.1, 0.0], [1.85, 0.5, 1.65]);
            s.paint(BRICK).block([-0.5, 0.1, -0.35], [0.6, 0.45, 0.6]);
            s.paint(FIRE).block([-0.5, 0.55, -0.35], [0.4, 0.05, 0.4]);
            stack(s, [-0.5, 1.2, -0.35], 0.85, 0.12, BRICK);
            s.paint(IRON).block([0.35, 0.1, 0.1], [0.36, 0.3, 0.36]).block([0.35, 0.4, 0.1], [0.5, 0.1, 0.24]);
            s.post([0.62, 0.1, 0.42], 0.3, 0.13, 8);
        }
        Kind::Boiler => {
            let lying = mul(&moved([0.0, 0.72, 0.0]), &turned(2, PI / 2.0));
            s.paint(IRON).within(lying, |s| {
                s.post([0.0, -0.7, 0.0], 1.4, 0.5, 16);
                s.paint(BRASS);
                for y in [-0.7, -0.25, 0.25, 0.7] {
                    s.ring([0.0, y, 0.0], 0.505, 0.035, 16);
                }
                s.rivets([0.0, 0.7, 0.0], 0.42, 0.05, 12);
            });
            s.paint(BRICK).block([0.0, 0.1, 0.0], [1.5, 0.34, 0.86]);
            s.paint(FIRE).block([-0.72, 0.16, 0.0], [0.1, 0.2, 0.34]);
            s.paint(IRON).block([-0.76, 0.36, 0.0], [0.08, 0.05, 0.46]);
            stack(s, [0.5, 1.1, 0.0], 1.35, 0.17, IRON);
            s.paint(COPPER).post([-0.25, 1.15, 0.0], 0.24, 0.16, 10).dome([-0.25, 1.39, 0.0], [0.16, 0.13, 0.16], 10);
            gauge(s, 3, [-0.72, 0.85, 0.0], 0.15);
            s.paint(COAL).ball([-0.55, 0.1, 0.72], [0.3, 0.2, 0.18], 8);
            s.paint(COPPER).tube([-0.25, 1.3, 0.0], [-0.25, 1.3, -0.65], 0.05, 0.05, 6).tube([-0.25, 1.3, -0.65], [-0.25, 0.5, -0.9], 0.05, 0.05, 6);
        }
        Kind::Turbine => {
            let lying = mul(&moved([0.0, 0.62, 0.0]), &turned(2, PI / 2.0));
            s.within(lying, |s| {
                s.paint(STEEL).tube([0.0, -0.7, 0.0], [0.0, 0.1, 0.0], 0.28, 0.5, 16);
                s.paint(COPPER).post([0.0, 0.1, 0.0], 0.62, 0.42, 16);
                s.paint(BRASS).ring([0.0, 0.1, 0.0], 0.5, 0.05, 16).ring([0.0, 0.72, 0.0], 0.42, 0.04, 16);
            });
            s.paint(IRON).block([0.0, 0.1, 0.0], [1.5, 0.18, 0.7]);
            s.paint(DARK_WOOD).block([-0.45, 0.1, 0.72], [0.7, 0.5, 0.24]);
            gauge(s, 0, [-0.62, 0.45, 0.84], 0.1);
            mounted(s, Dial::Power, 0, [-0.35, 0.45, 0.84], 0.1);
            for x in [0.35, 0.6] {
                s.paint(COPPER).post([x, 0.1, -0.7], 0.75, 0.05, 6);
                s.paint(PLASTER).ball([x, 0.9, -0.7], [0.09, 0.12, 0.09], 8);
            }
        }
        Kind::Wind => {
            let top = HUB - 0.1;
            s.paint(STONE).tube([0.0, 0.1, 0.0], [0.0, 1.0, 0.0], 0.66, 0.48, 12);
            s.paint(WOOD).tube([0.0, 1.0, 0.0], [0.0, top, 0.0], 0.40, 0.2, 10);
            s.paint(BRASS).ring([0.0, 1.0, 0.0], 0.48, 0.05, 14);
            for y in [2.2, 3.4] {
                s.ring([0.0, y, 0.0], 0.47 - y * 0.055, 0.03, 12);
            }
            s.paint(COPPER).dome([0.0, top, 0.0], [0.32, 0.3, 0.4], 12);
            door(s, 0, [0.0, 0.1, 0.61]);
            windows(s, 0, [0.0, 1.55, 0.35], 1, 1.0, [0.14, 0.24]);
            windows(s, 0, [0.0, 2.65, 0.29], 1, 1.0, [0.14, 0.24]);
        }
        Kind::Solar => {
            for (x, z) in [(-0.5, -0.5), (0.5, -0.5), (-0.5, 0.5), (0.5, 0.5)] {
                s.paint(IRON).post([x, 0.0, z], 0.35, 0.05, 6);
                s.within(mul(&moved([x, 0.42, z]), &turned(0, 0.42)), |s| {
                    s.paint(BRASS).block([0.0, -0.03, 0.0], [0.9, 0.05, 0.86]);
                    for i in 0..9 {
                        s.paint([0.07, 0.12, 0.30, 0.95]).block([(i % 3) as f32 * 0.28 - 0.28, 0.0, (i / 3) as f32 * 0.26 - 0.26], [0.25, 0.04, 0.23]);
                    }
                });
            }
        }
        Kind::DustTrap => {
            s.paint(IRON).block([0.0, 0.1, 0.0], [1.3, 0.3, 1.1]);
            for x in [-0.4, 0.4] {
                s.paint(COPPER);
                for k in 0..7 {
                    s.ring([x, 0.5 + k as f32 * 0.11, 0.0], 0.17, 0.045, 10);
                }
                s.paint(STEEL).ball([x, 1.42, 0.0], [0.2; 3], 10);
            }
            s.paint([0.86, 0.84, 0.90, 0.6]).tube([0.0, 0.1, 0.72], [0.0, 0.42, 0.72], 0.24, 0.05, 6);
            crate_box(s, [0.65, 0.12, 0.7], 0.24);
        }
        Kind::GlassWorks => {
            s.paint(BRICK).dome([-0.1, 0.1, -0.1], [0.75, 1.15, 0.75], 14);
            stack(s, [-0.1, 1.1, -0.1], 1.0, 0.2, BRICK);
            s.paint(IRON).ring([-0.1, 0.45, -0.1], 0.72, 0.04, 16);
            s.paint(FIRE).block([-0.1, 0.16, 0.6], [0.3, 0.28, 0.14]);
            s.paint(DARK_WOOD).block([0.72, 0.1, 0.35], [0.36, 0.34, 0.9]);
            for (z, c) in [(0.05, [0.30, 0.55, 0.75, 3.45]), (0.32, [0.25, 0.75, 0.40, 3.45]), (0.6, [0.95, 0.55, 0.20, 3.45])] {
                s.paint(c).of(super::skin::PLAIN).ball([0.72, 0.56, z], [0.1, 0.13, 0.1], 8).post([0.72, 0.66, z], 0.12, 0.03, 6);
            }
        }
        Kind::TubeShop => {
            hall(s, [0.0, 0.1, 0.0], [1.6, 0.8, 1.35], IRON, BRASS);
            s.paint(COPPER).block([0.0, 0.92, 0.0], [1.7, 0.07, 1.45]);
            windows(s, 0, [0.22, 0.36, 0.68], 3, 0.36, [0.24, 0.34]);
            door(s, 0, [-0.6, 0.1, 0.68]);
            for x in [-0.45, 0.1, 0.62] {
                s.paint(BRASS).post([x, 0.98, -0.1], 0.1, 0.19, 10);
                s.paint([1.0, 0.62, 0.28, 1.9]).post([x, 1.08, -0.1], 0.26, 0.022, 6).paint(BRASS).post([x, 1.36, -0.1], 0.06, 0.13, 10);
            }
        }
        Kind::CoreShop => {
            hall(s, [0.0, 0.1, 0.0], [2.5, 0.9, 2.5], IRON, BRASS);
            s.paint(COPPER).post([0.0, 1.0, 0.0], 0.25, 1.05, 18).dome([0.0, 1.25, 0.0], [1.0, 0.85, 1.0], 18);
            s.paint(BRASS).ring([0.0, 1.25, 0.0], 1.02, 0.06, 20).post([0.0, 2.05, 0.0], 0.5, 0.05, 8);
            for side in 0..4 {
                let a = f32::from(side) * PI / 2.0;
                windows(s, side, [sin(a) * 1.25, 0.4, cos(a) * 1.25], 4, 0.52, [0.3, 0.38]);
            }
            for (x, z) in [(-1.05, -1.05), (1.05, -1.05), (-1.05, 1.05), (1.05, 1.05)] {
                s.paint(IRON).post([x, 1.0, z], 0.55, 0.06, 6);
                s.paint(GREEN_LIGHT).post([x, 1.52, z], 0.18, 0.02, 6).paint(tanks::ALGAE).of(super::skin::PLAIN).ball([x, 1.62, z], [0.13, 0.17, 0.13], 10);
            }
        }
        Kind::Lifter => {
            s.paint(IRON).post([0.0, 0.1, 0.0], 0.4, 0.62, 14);
            s.paint(BRASS).ring([0.0, 0.5, 0.0], 0.6, 0.05, 16);
            for k in 0..6 {
                s.within(turned(1, k as f32 * TAU / 6.0), |s| { s.paint(IRON).tube([0.55, 0.45, 0.0], [0.62, 1.5, 0.0], 0.02, 0.02, 4); });
            }
            s.paint([0.55, 0.25, 0.19, 0.05]).of(super::skin::CLOTH).ball([0.0, 2.1, 0.0], [0.86, 0.8, 0.86], 16);
            s.paint(BRASS).ring([0.0, 2.1, 0.0], 0.87, 0.035, 20).ring([0.0, 1.5, 0.0], 0.6, 0.03, 16);
            gauge(s, 0, [0.0, 0.3, 0.6], 0.13);
        }
        Kind::Lab => {
            hall(s, [-0.45, 0.1, 0.0], [1.9, 0.95, 1.5], PLASTER, BRASS);
            s.paint(IRON).block([-0.45, 1.05, 0.0], [2.0, 0.07, 1.6]);
            windows(s, 0, [-0.25, 0.4, 0.75], 3, 0.45, [0.28, 0.4]);
            windows(s, 2, [-0.45, 0.4, -0.75], 4, 0.45, [0.28, 0.4]);
            door(s, 0, [-1.1, 0.1, 0.75]);
            s.paint(BRICK).post([1.0, 0.1, 0.0], 1.25, 0.42, 14);
            s.paint(BRASS).ring([1.0, 1.35, 0.0], 0.44, 0.05, 16);
            tanks::flask(s, [-0.9, 1.1, -0.3], 0.10, 0.32, tanks::ALGAE);
            s.paint([0.55, 0.35, 0.85, 1.4]).ball([-0.45, 1.25, -0.3], [0.15; 3], 10);
        }
        Kind::Station => super::rail::station(s),
        Kind::BrassLamp => super::ornaments::lamp(s),
        Kind::SteamFountain => super::ornaments::fountain(s),
        Kind::ClockColumn => super::ornaments::clock(s),
        Kind::AviatorStatue => super::statues::aviator(s),
        Kind::AutomatonStatue => super::statues::automaton(s),
        Kind::Puncher | Kind::Reader | Kind::SmallReader => super::cardroom::model(s, kind),
        k if k.digs() || matches!(k, Kind::Weir | Kind::Screw) => super::earthworks::model(s, k),
        Kind::Grabber | Kind::Crusher | Kind::Composter => super::quarry::model(s, kind),
        Kind::TipperShed => super::tipper::shed(s),
        Kind::BeamPump => super::springs::model(s),
        Kind::WasteYard | Kind::WastePlant => super::waste::model(s, kind),
        Kind::Council => super::council::model(s, level),
        Kind::GuardPost | Kind::Precinct => super::watch::model(s, kind),
        Kind::Practice | Kind::Ambulance | Kind::Hospital => super::care::model(s, kind),
        Kind::House if level >= 3 => super::works::home(s, level, look),
        _ => super::works::model(s, kind),
    }
    shape
}

/// Everything that turns. `t` is the time the machine has been running, in
/// seconds, so it stops where it is when the steam is gone.
pub fn moving(s: &mut Shape, kind: Kind, level: u8, t: f32, progress: f32, light: f32) {
    let up = |k: f32| 0.5 - 0.5 * cos(k * TAU);
    match kind {
        Kind::Playground => super::campus::rides(s, t, progress > 0.0),
        Kind::School => super::campus::hands(s, t),
        Kind::Heart => super::heart::moving(s, t),
        Kind::Printworks => print::moving(s, t),
        Kind::Depot => super::depot::moving(s, t),
        Kind::ClockColumn => super::ornaments::hands(s, t),
        Kind::House if level == 2 => {
            s.within(mul(&moved([-0.83, 0.75, -0.1]), &turned(1, PI / 2.0)), |s| { s.within(turned(2, t * 0.8), |s| { s.paint(BRASS).gear(0.2, 0.05, 8); }); });
        }
        Kind::Condenser => {
            s.within(mul(&moved([0.0, 1.95, 0.0]), &turned(1, t * 1.5)), |s| {
                s.paint(BRASS).post([0.0, -0.2, 0.0], 0.28, 0.04, 6);
                for k in 0..4 {
                    s.within(turned(1, k as f32 * PI / 2.0), |s| { s.within(mul(&moved([0.42, 0.0, 0.0]), &turned(0, 0.5)), |s| { s.block([0.0, 0.0, 0.0], [0.72, 0.02, 0.17]); }); });
                }
            });
        }
        Kind::Tank => {
            let (at, r, high) = tanks::TANK;
            tanks::bubbles(s, at, r, high * 0.78, t, if s.far() { 10 } else { 34 }, [0.80, 1.0, 0.55, 1.75]);
        }
        Kind::Kitchen => {
            s.within(mul(&moved([0.78, 0.74, 0.35]), &turned(1, t * 2.0)), |s| { s.paint(WOOD).tube([0.05, 0.0, 0.0], [0.14, 0.34, 0.0], 0.025, 0.025, 5); });
        }
        Kind::Press => {
            let y = 0.62 + 0.62 * up(progress);
            s.paint(STEEL).post([0.0, y, 0.0], 1.75 - y, 0.13, 10);
            s.paint(IRON).block([0.0, y - 0.12, 0.0], [0.72, 0.2, 0.6]);
            s.paint(COAL).block([0.0, 0.4, 0.0], [0.34, 0.12, 0.24]);
            for (x, a) in [(-0.62, t), (0.62, -t)] {
                s.within(mul(&moved([x, 1.84, 0.0]), &turned(1, PI / 2.0)), |s| { s.within(turned(2, a), |s| { s.paint(BRASS).gear(0.28, 0.07, 9); }); });
            }
        }
        Kind::Catcher => {
            let swing = 0.9 * sin(progress * TAU);
            let down = 0.35 + 1.1 * up(progress);
            s.within(mul(&moved([0.0, 0.45, 0.0]), &turned(1, swing + 2.35)), |s| {
                s.paint(BRICK).block([-0.15, 0.0, 0.0], [0.55, 0.5, 0.45]);
                s.paint(WINDOW).block([0.13, 0.15, 0.1], [0.03, 0.2, 0.18]);
                s.paint(IRON).tube([0.0, 0.25, -0.14], [1.65, 1.35, 0.0], 0.05, 0.035, 5).tube([0.0, 0.25, 0.14], [1.65, 1.35, 0.0], 0.05, 0.035, 5);
                s.within(moved([1.65, 1.35, 0.0]), |s| { s.within(turned(2, t * 3.0), |s| { s.paint(BRASS).gear(0.14, 0.05, 6); }); });
                s.paint(COAL).tube([1.72, 1.35, 0.0], [1.72, 1.35 - down, 0.0], 0.014, 0.014, 4);
                let y = 1.35 - down;
                s.paint(STEEL).post([1.72, y - 0.05, 0.0], 0.08, 0.09, 8);
                for k in 0..4 {
                    s.within(mul(&moved([1.72, y, 0.0]), &turned(1, k as f32 * PI / 2.0)), |s| { s.tube([0.05, 0.0, 0.0], [0.17, -0.14, 0.0], 0.02, 0.02, 4).tube([0.17, -0.14, 0.0], [0.06, -0.28, 0.0], 0.02, 0.01, 4); });
                }
            });
        }
        Kind::Sorter => {
            for (z, a) in [(-0.35, t * 2.0), (0.02, -t * 2.0 + 0.3)] {
                s.within(mul(&moved([0.62, 0.72, z]), &turned(1, PI / 2.0)), |s| { s.within(turned(2, a), |s| { s.paint(BRASS).gear(0.21, 0.07, 9); }); });
            }
            s.within(mul(&moved([1.05, 1.2, -0.35]), &turned(0, t * 2.5)), |s| { s.paint(STEEL).tube([-0.28, 0.0, 0.0], [0.28, 0.0, 0.0], 0.13, 0.13, 6); });
        }
        Kind::Foundry => {
            s.within(mul(&moved([0.62, 0.95, -0.35]), &turned(2, -0.9 * up((progress * 1.5).min(1.0)))), |s| {
                s.paint(IRON).tube([0.0, -0.18, 0.0], [0.0, 0.18, 0.0], 0.15, 0.21, 10);
                s.paint(FIRE).post([0.0, 0.15, 0.0], 0.04, 0.17, 10);
            });
            s.paint(IRON).post([0.62, 0.1, -0.62], 0.95, 0.04, 5).tube([0.62, 0.95, -0.62], [0.62, 0.95, -0.2], 0.03, 0.03, 5);
        }
        Kind::GearShop => {
            // The sign of the workshop is the workshop: three gears that mesh.
            s.within(moved([0.28, 0.62, 0.66]), |s| {
                s.within(turned(2, t), |s| { s.paint(BRASS).gear(0.38, 0.1, 12); });
                s.within(mul(&moved([0.5, 0.36, 0.0]), &turned(2, -t * 12.0 / 7.0 + 0.2)), |s| { s.paint(COPPER).gear(0.23, 0.1, 7); });
                s.within(mul(&moved([-0.48, 0.42, 0.0]), &turned(2, -t * 12.0 / 8.0)), |s| { s.paint(STEEL).gear(0.26, 0.1, 8); });
            });
        }
        Kind::Weaver => {
            let x = 0.55 * sin(t * 4.0);
            s.paint(BRASS).block([x, 0.5, -0.78], [0.16, 0.06, 0.08]);
            s.within(moved([0.92, 0.55, 0.2]), |s| { s.within(mul(&turned(1, PI / 2.0), &turned(2, t * 1.5)), |s| { s.paint(BRASS).wheel(0.34, 0.07, 6); }); });
        }
        Kind::Smith => {
            let y = 0.5 + 0.42 * up(fract(t * 0.8));
            s.paint(STEEL).block([0.35, y, 0.1], [0.24, 0.2, 0.22]).post([0.35, y + 0.2, 0.1], 1.25 - y, 0.05, 6);
            s.paint([1.0, 0.45, 0.12, 1.0 + 0.9 * light]).block([0.35, 0.5, 0.1], [0.28, 0.03, 0.07]);
        }
        Kind::Boiler => {
            // Flywheel and piston at its side.
            s.within(moved([0.2, 0.72, 0.62]), |s| { s.within(turned(2, t * 3.0), |s| { s.paint(BRASS).wheel(0.42, 0.08, 6); }); });
            let (px, py) = (0.2 + 0.22 * cos(t * 3.0), 0.72 + 0.22 * sin(t * 3.0));
            s.paint(STEEL).tube([px, py, 0.69], [-0.42 + 0.22 * cos(t * 3.0), 0.72, 0.69], 0.03, 0.03, 5);
            s.paint(IRON).tube([-0.82, 0.72, 0.69], [-0.45, 0.72, 0.69], 0.09, 0.09, 8);
        }
        Kind::Turbine => {
            s.within(mul(&moved([0.82, 0.62, 0.0]), &turned(1, PI / 2.0)), |s| { s.within(turned(2, t * 6.0), |s| { s.paint(BRASS).wheel(0.34, 0.1, 5); }); });
        }
        Kind::Wind => {
            s.within(mul(&moved([0.0, HUB, 0.42]), &turned(2, t * 1.8)), |s| {
                s.paint(BRASS).ball([0.0; 3], [0.12; 3], 8);
                for k in 0..6 {
                    s.within(turned(2, k as f32 * TAU / 6.0), |s| {
                        s.paint(DARK_WOOD).block([0.0, 0.0, 0.0], [0.04, 1.35, 0.04]);
                        s.within(mul(&moved([0.13, 0.35, 0.02]), &turned(1, 0.35)), |s| { s.paint(CANVAS).block([0.0, 0.0, 0.0], [0.26, 0.98, 0.02]); });
                    });
                }
            });
        }
        Kind::DustTrap => {
            // Sparks jump between the balls.
            if light > 0.0 && fract(t * 3.7) < 0.6 {
                let j = |k: f32| 0.12 * sin(floor(t * 14.0) * 2.4 + k * 5.0);
                let p = [[-0.22, 1.42, 0.0], [-0.08, 1.42 + j(1.0), j(2.0)], [0.08, 1.42 + j(3.0), j(4.0)], [0.22, 1.42, 0.0]];
                s.paint([0.65, 0.75, 1.0, 2.0]);
                for i in 0..3 {
                    s.tube(p[i], p[i + 1], 0.018, 0.018, 4);
                }
            }
        }
        Kind::GlassWorks => {
            let k = 0.06 + 0.13 * progress;
            s.paint([1.0, 0.55, 0.25, 1.6]).ball([0.3, 0.55, 0.85], [k; 3], 8);
            s.paint(IRON).tube([0.3, 0.55, 0.85], [0.75, 0.75, 0.85], 0.015, 0.015, 4);
        }
        Kind::TubeShop => {
            for (i, x) in [-0.45, 0.1, 0.62].into_iter().enumerate() {
                let glow = light * (0.6 + 0.4 * sin(t * 5.0 + i as f32 * 2.0));
                s.paint([1.0, 0.70 + 0.1 * glow, 0.38, 1.0 + 0.85 * glow]).within(UP, |s| { s.dome([x, 1.33, -0.1], [0.15, 0.16, 0.15], 10).post([x, 1.08, -0.1], 0.26, 0.15, 10); });
            }
        }
        Kind::CoreShop => {
            s.within(mul(&moved([0.0, 2.4, 0.0]), &turned(1, t)), |s| {
                s.paint(BRASS).ring([0.0; 3], 0.42, 0.03, 18);
                s.within(turned(0, 1.1), |s| { s.ring([0.0; 3], 0.34, 0.025, 16); });
                s.paint([0.3, 1.0, 0.5, 1.0 + 0.9 * light]).ball([0.0; 3], [0.15; 3], 8);
            });
        }
        Kind::Lifter => {
            s.paint(FIRE).tube([0.0, 0.5, 0.0], [0.0, 0.8 + 0.12 * sin(t * 17.0) + 0.3 * light, 0.0], 0.16 * light.max(0.2), 0.0, 8);
        }
        Kind::Lab => {
            // The dome of the telescope follows the sky.
            s.within(mul(&moved([1.0, 1.38, 0.0]), &turned(1, t * 0.15)), |s| {
                s.paint(VERDIGRIS).dome([0.0; 3], [0.43, 0.42, 0.43], 14);
                s.paint(BRASS).tube([0.1, 0.18, 0.0], [0.72, 0.62, 0.0], 0.11, 0.09, 10).tube([0.72, 0.62, 0.0], [0.8, 0.68, 0.0], 0.13, 0.13, 10);
            });
        }
        Kind::Puncher | Kind::Reader | Kind::SmallReader => super::cardroom::moving(s, kind, t, light),
        k if k.digs() || matches!(k, Kind::Weir | Kind::Screw) => super::earthworks::moving(s, k, t, light),
        Kind::Grabber | Kind::Crusher | Kind::Composter => super::quarry::moving(s, kind, t, progress),
        Kind::BeamPump => super::springs::moving(s, t, light),
        Kind::WasteYard | Kind::WastePlant => super::waste::moving(s, kind, t, progress, light),
        Kind::Council => super::council::moving(s, level, t),
        Kind::GuardPost | Kind::Precinct => super::watch::moving(s, kind, t),
        Kind::Practice | Kind::Ambulance | Kind::Hospital => super::care::moving(s, kind, t),
        _ => super::works::moving(s, kind, level, t, progress, light),
    }
}

/// Where smoke or steam leaves: place and whether it is dark.
pub fn vents(kind: Kind, level: u8) -> &'static [(V3, bool)] {
    match kind {
        Kind::Heart => super::heart::VENTS,
        Kind::Printworks => &[([-1.13, 1.94, -0.56], false)],
        Kind::Depot => super::depot::VENTS,
        Kind::SteamFountain => &[([0.0, 1.52, 0.0], false)],
        Kind::Kitchen => &[([0.35, 2.0, -0.4], false)],
        Kind::Sorter => &[([-1.05, 2.0, -0.45], false)],
        Kind::Foundry => &[([-0.15, 2.4, -0.1], true)],
        Kind::GearShop => &[([0.5, 1.95, -0.5], false)],
        Kind::Smith => &[([-0.5, 2.05, -0.35], true)],
        Kind::Boiler => &[([0.5, 2.5, 0.0], true), ([-0.25, 1.55, 0.0], false)],
        Kind::GlassWorks => &[([-0.1, 2.1, -0.1], true)],
        Kind::Turbine => &[([-0.7, 1.0, 0.0], false)],
        Kind::House if level >= 3 => &[],
        Kind::House if level == 2 => &[([0.52, 2.35, -0.3], false)],
        Kind::House => &[([0.48, 1.6, -0.3], false)],
        Kind::Puncher | Kind::Reader | Kind::SmallReader => super::cardroom::vents(kind),
        k if k.digs() => super::earthworks::vents(k),
        Kind::Grabber | Kind::Crusher | Kind::Composter => super::quarry::vents(kind),
        Kind::BeamPump => super::springs::VENTS,
        Kind::WasteYard | Kind::WastePlant => super::waste::vents(kind),
        Kind::Council => super::council::vents(level),
        Kind::GuardPost | Kind::Precinct => super::watch::vents(kind),
        Kind::Practice | Kind::Ambulance | Kind::Hospital => super::care::vents(kind),
        _ => super::works::vents(kind),
    }
}
