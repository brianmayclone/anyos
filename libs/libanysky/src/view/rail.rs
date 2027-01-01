//! The railway in the game: track with bends and junctions, wagons, stations
//! and where each part of a train is. The engines themselves are in `loco`;
//! here they are a little smaller, so that they get around the bends.

use alloc::vec::Vec;

use super::scene::Craft;
use super::shape::*;
use super::ship::cable;
use super::skin::*;
use super::{loco, vehicles};
use crate::math::*;
use crate::rules::island::{place, Top, AROUND};
use crate::rules::rails::Train;
use crate::rules::{goods, Good, World};

/// Size of the engines beside those in `loco`.
pub const SIZE: f32 = 0.75;
/// Half the distance of the two rails.
const GAUGE: f32 = 0.20 * SIZE;
const RAIL_TOP: f32 = 0.066;

/// The way through one field from one side to another, `k` from 0 to 1: where
/// that is, seen from its middle, and the direction.
fn bend(from: u8, to: u8, k: f32) -> ([f32; 2], [f32; 2]) {
    let side = |s: u8| AROUND[s as usize % 4].map(|v| v as f32 * 0.5);
    let (a, b) = (side(from), side(to));
    if (from + 2) % 4 == to || from == to {
        let b = if from == to { [-a[0], -a[1]] } else { b };
        return ([mix(a[0], b[0], k), mix(a[1], b[1], k)], [(b[0] - a[0]), (b[1] - a[1])]);
    }
    let (s, c) = (sin(k * PI / 2.0), cos(k * PI / 2.0));
    ([a[0] * (1.0 - s) + b[0] * (1.0 - c), a[1] * (1.0 - s) + b[1] * (1.0 - c)], [b[0] * s - a[0] * c, b[1] * s - a[1] * c])
}

/// A length of track through a field. `bed`: with stones and sleepers.
fn piece(s: &mut Shape, from: u8, to: u8, seed: u32, bed: bool) {
    let straight = (from + 2) % 4 == to;
    let steps = if straight { 1 } else if s.fine { 8 } else { 4 };
    let put = |k: f32| {
        let (p, d) = bend(from, to, k);
        mul(&moved([p[0], 0.0, p[1]]), &turned(1, atan2(-d[1], d[0])))
    };
    let long = if straight { 1.0 } else { PI / 4.0 };
    if bed {
        for i in 0..steps {
            let k = (i as f32 + 0.5) / steps as f32;
            s.within(put(k), |s| {
                let l = long / steps as f32 * if straight { 1.0 } else { 1.38 };
                s.paint([0.36, 0.35, 0.33, 0.0]).of(ROUGH).taper([0.0, 0.002 + 0.0006 * i as f32, 0.0], [l, 0.026, 0.62], 0.94);
            });
        }
        let count = if straight { 6 } else { 5 };
        for i in 0..count {
            let shift = unit(hash(seed + i)) * 0.03 - 0.015;
            s.within(put((i as f32 + 0.5) / count as f32), |s| {
                s.paint([0.20, 0.165, 0.14, 0.0]).of(PLANKS).block([0.0, 0.010, shift], [0.07, 0.030, 0.48]);
                for z in if s.fine { &[-GAUGE, GAUGE][..] } else { &[] } {
                    s.paint(IRON).of(BRUSHED).block([0.0, 0.038, *z], [0.04, 0.008, 0.055]);
                }
            });
        }
    }
    for z in [-GAUGE, GAUGE] {
        for i in 0..steps {
            let k = (i as f32 + 0.5) / steps as f32;
            // Rails outside a bend are longer than those inside.
            let right = (from + 1) % 4 == to;
            let r = if straight { 0.0 } else if right { -z } else { z };
            let l = if straight { 1.0 } else { (0.5 + r) * PI / 2.0 / steps as f32 + 0.004 };
            s.within(put(k), |s| {
                s.paint(STEEL).block([0.0, 0.038, z], [l, 0.022, 0.015]).block([0.0, 0.056, z], [l, 0.010, 0.026]);
            });
        }
    }
}

/// The track on one field, as its neighbours want it.
pub fn field(s: &mut Shape, world: &World, x: i32, y: i32) {
    let here = world.field(x, y).top;
    let links = [0u8, 1, 2, 3].map(|side| { let [a, b] = World::neighbour(x, y, side); world.field(a, b).top.rail() && world.joins(x, y, side) });
    let sides: Vec<u8> = (0..4).filter(|s| links[*s as usize]).collect();
    let seed = hash2(x, y, 41);
    let bed = here == Top::Rail;
    s.within(moved([x as f32 + 0.5, if bed { 0.0 } else { -0.012 }, y as f32 + 0.5]), |s| {
        match sides[..] {
            [] => piece(s, 2, 0, seed, bed),
            [a] => {
                piece(s, (a + 2) % 4, a, seed, bed);
                buffer(s, (a + 2) % 4);
            }
            [a, b] => piece(s, a, b, seed, bed),
            [a, b, c] => {
                // The straight way and both bends of the junction.
                let (p, q, side) = if a + 2 == b { (a, b, c) } else if a + 2 == c { (a, c, b) } else { (b, c, a) };
                let (p, q, side) = if (p + 2) % 4 == q { (p, q, side) } else { (p, side, q) };
                piece(s, p, q, seed, bed);
                piece(s, p, side, seed, bed);
                piece(s, side, q, seed + 7, bed);
                lever(s, side);
            }
            _ => {
                piece(s, 0, 2, seed, bed);
                piece(s, 1, 3, seed, bed);
                for k in 0..4 {
                    piece(s, k, (k + 1) % 4, seed, false);
                }
            }
        }
        if !bed {
            crossing(s, sides.first().copied().unwrap_or(0));
        }
    });
}

/// Where the track ends.
fn buffer(s: &mut Shape, side: u8) {
    s.within(turned(1, -f32::from(side) * PI / 2.0), |s| {
        for z in [-GAUGE, GAUGE] {
            s.paint(IRON).tube([0.12, 0.05, z], [0.40, 0.24, z], 0.018, 0.018, 5).block([0.40, 0.0, z], [0.05, 0.28, 0.05]);
            s.paint(BRASS).tube([0.36, 0.22, z], [0.27, 0.22, z], 0.022, 0.022, 8).tube([0.27, 0.22, z], [0.255, 0.22, z], 0.045, 0.045, 10);
        }
        s.paint([0.42, 0.13, 0.10, 0.0]).of(PLANKS).block([0.40, 0.17, 0.0], [0.07, 0.10, 0.50]);
    });
}
/// Somebody has to set the points.
fn lever(s: &mut Shape, side: u8) {
    s.within(turned(1, -f32::from(side) * PI / 2.0), |s| {
        s.paint(IRON).block([-0.38, 0.0, 0.0], [0.10, 0.05, 0.10]).tube([-0.38, 0.05, 0.0], [-0.42, 0.27, 0.0], 0.010, 0.008, 5);
        s.paint(BRASS).ball([-0.42, 0.28, 0.0], [0.020; 3], 6);
        s.paint([0.42, 0.13, 0.10, 0.0]).block([-0.38, 0.05, 0.05], [0.04, 0.09, 0.02]);
    });
}
/// Boards between the rails and a sign beside the road.
fn crossing(s: &mut Shape, side: u8) {
    s.within(turned(1, -f32::from(side) * PI / 2.0), |s| {
        s.paint([0.27, 0.22, 0.18, 0.0]).of(PLANKS).block([0.0, 0.024, 0.0], [0.84, 0.036, GAUGE * 2.0 - 0.06]).block([0.0, 0.024, 0.235], [0.84, 0.034, 0.12]).block([0.0, 0.024, -0.235], [0.84, 0.034, 0.12]);
        for (x, z) in [(-0.44, -0.38), (0.44, 0.38)] {
            s.paint(IRON).post([x, 0.0, z], 0.50, 0.013, 6);
            for a in [0.7, -0.7] {
                s.within(mul(&moved([x, 0.46, z + 0.018]), &turned(2, a)), |s| { s.paint(PLASTER).of(PLAIN).block([0.0, -0.014, 0.0], [0.22, 0.03, 0.012]); });
            }
            s.paint([1.0, 0.25, 0.12, 1.9]).ball([x, 0.35, z + 0.03], [0.022, 0.022, 0.014], 8);
        }
    });
}

/// Length of a wagon with its couplings.
const WAGON: f32 = 1.10;

/// 0: open, for everything dry. 1: a tank.
pub fn wagon(kind: u8, how: Detail) -> Shape {
    let mut shape = Shape::new(how);
    let s = &mut shape;
    s.paint(IRON).block([0.0, 0.125, 0.10], [0.96, 0.045, 0.04]).block([0.0, 0.125, -0.10], [0.96, 0.045, 0.04]);
    for x in [-0.49f32, 0.49] {
        s.paint([0.42, 0.13, 0.10, 0.0]).of(PLANKS).block([x * 0.98, 0.115, 0.0], [0.03, 0.07, 0.36]);
        for z in [-0.12, 0.12] {
            s.paint(IRON).of(BRUSHED).tube([x, 0.15, z], [x * 1.09, 0.15, z], 0.011, 0.011, 6).tube([x * 1.09, 0.15, z], [x * 1.12, 0.15, z], 0.026, 0.026, 8);
        }
        s.paint(IRON).of(BRUSHED).tube([x, 0.14, 0.0], [x * 1.13, 0.14, 0.0], 0.012, 0.012, 5);
    }
    for x in [-0.30, 0.30] {
        for z in [-1.0f32, 1.0] {
            // Springs and boxes of the axles.
            s.paint(IRON).taper([x, 0.055, 0.185 * z], [0.06, 0.07, 0.03], 0.7);
            s.within(mul(&moved([x, 0.142, 0.182 * z]), &sized([1.0, 1.0, 1.0])), |s| { s.paint(IRON).of(BRUSHED).block([0.0; 3], [0.22, 0.008, 0.022]).block([0.0, -0.010, 0.0], [0.15, 0.010, 0.022]); });
        }
    }
    if kind == 0 {
        s.paint(DARK_WOOD).block([0.0, 0.17, 0.0], [0.98, 0.03, 0.44]);
        for z in [-0.215, 0.215] {
            for row in 0..3 {
                s.paint(WOOD).block([0.0, 0.20 + row as f32 * 0.062, z], [0.98, 0.056, 0.022]);
            }
            for x in [-0.47, -0.16, 0.16, 0.47] {
                s.paint(IRON).block([x, 0.15, z * 1.07], [0.035, 0.245, 0.016]);
                if s.fine {
                    s.paint(BRASS).ball([x, 0.23, z * 1.12], [0.008; 3], 5).ball([x, 0.35, z * 1.12], [0.008; 3], 5);
                }
            }
        }
        for x in [-0.48, 0.48] {
            s.paint(WOOD).block([x, 0.20, 0.0], [0.022, 0.18, 0.41]);
        }
        s.paint(BRASS).block([0.0, 0.385, 0.215], [1.0, 0.012, 0.034]).block([0.0, 0.385, -0.215], [1.0, 0.012, 0.034]);
    } else {
        s.paint(IRON).block([-0.28, 0.17, 0.0], [0.06, 0.09, 0.30]).block([0.28, 0.17, 0.0], [0.06, 0.09, 0.30]);
        s.within(mul(&moved([0.0, 0.36, 0.0]), &turned(2, -PI / 2.0)), |s| {
            s.paint(COPPER).lathe([0.0; 3], &[[-0.47, 0.0], [-0.45, 0.11], [-0.39, 0.165], [0.39, 0.165], [0.45, 0.11], [0.47, 0.0]], 16, false);
            s.paint(BRASS);
            for x in [-0.36, -0.14, 0.14, 0.36] {
                s.lathe([0.0; 3], &[[x - 0.014, 0.165], [x - 0.014, 0.174], [x + 0.014, 0.174], [x + 0.014, 0.165]], 16, false).rivets([0.0, x, 0.0], 0.174, 0.010, 14);
            }
        });
        s.paint(BRASS).post([0.0, 0.51, 0.0], 0.06, 0.06, 10).ring([0.0, 0.57, 0.0], 0.06, 0.010, 10);
        s.paint(GREEN_LIGHT).tube([-0.06, 0.36, 0.172], [0.06, 0.36, 0.172], 0.018, 0.018, 8);
        s.paint(IRON).of(BRUSHED);
        cable(s, &[[0.06, 0.55, 0.05], [0.10, 0.50, 0.12], [0.10, 0.36, 0.19], [0.10, 0.20, 0.19]], 0.009, 5);
    }
    shape
}

fn wheels(s: &mut Shape, roll: f32) {
    const R: f32 = 0.075;
    for x in [-0.30, 0.30] {
        for z in [-GAUGE, GAUGE] {
            s.within(mul(&moved([x, RAIL_TOP + R, z]), &turned(2, -roll / R)), |s| { s.paint(IRON).of(BRUSHED).wheel(R, 0.026, 6); });
        }
    }
}

/// A place on the way, `at` fields from its beginning.
fn on(way: &[u16], at: f32) -> [f32; 2] {
    let last = way.len() - 1;
    let i = (at.max(0.0) as usize).min(last);
    let k = at - i as f32;
    let spot = |i: usize| place(way[i] as usize);
    let side = |a: [i32; 2], b: [i32; 2]| AROUND.iter().position(|d| *d == [b[0] - a[0], b[1] - a[1]]).unwrap_or(0) as u8;
    let here = spot(i);
    let from = if i > 0 { side(here, spot(i - 1)) } else { (side(here, spot(1.min(last))) + 2) % 4 };
    let to = if i < last { side(here, spot(i + 1)) } else { (from + 2) % 4 };
    let ([x, y], _) = bend(from, to, k);
    [here[0] as f32 + 0.5 + x, here[1] as f32 + 0.5 + y]
}

/// One part of a train: what it is, where, turned how far, and which part of
/// the load is in it.
pub struct Part {
    pub craft: Craft,
    pub at: V3,
    pub turn: f32,
    pub good: Option<Good>,
}

/// All parts of a train, the engine first.
pub fn parts(world: &World, t: &Train, now: u64) -> Vec<Part> {
    // How long each part is, and where its middle is in its own shape.
    let engine: &[(Craft, f32, f32)] = if t.large { &[(Craft::Engine, 1.93, 0.15), (Craft::Tender, 0.72, 0.0)] } else { &[(Craft::Tram, 1.30, 0.03)] };
    let count = if t.large { 3 } else { 2 };
    // The wagons share the load, the most of it first.
    let mut load: Vec<(u16, usize)> = t.load.iter().copied().enumerate().filter(|l| l.1 > 0).map(|(g, n)| (n, g)).collect();
    load.sort_unstable_by(|a, b| b.cmp(a));
    let front = t.front(now);
    let (mut at, step) = if t.pulls { (front, -1.0) } else { (front - Train::length(t.large) as f32, 1.0) };
    let mut list = Vec::new();
    let mut put = |craft, long: f32, middle: f32, good| {
        let mid = at + step * long / 2.0;
        // Two places on the rails carry it.
        let (a, b) = (on(&t.way, mid + step * long * 0.28), on(&t.way, mid - step * long * 0.28));
        let turn = atan2(-(b[1] - a[1]), b[0] - a[0]);
        let (c, s) = (cos(turn), -sin(turn));
        let high = (world.height_at(a[0], a[1]) + world.height_at(b[0], b[1])) / 2.0;
        list.push(Part { craft, at: [(a[0] + b[0]) / 2.0 - c * middle, high, (a[1] + b[1]) / 2.0 - s * middle], turn, good });
        at += step * long;
    };
    for (craft, long, middle) in engine {
        put(*craft, *long, *middle, None);
    }
    for i in 0..count {
        let good = if load.is_empty() { None } else { goods::ALL.get(load[i % load.len()].1).copied() };
        put(Craft::Wagon(u8::from(matches!(good, Some(Good::Water | Good::Algae)))), WAGON, 0.0, good);
    }
    list
}

/// Wheels, and what lies in the wagons.
pub fn moving(s: &mut Shape, p: &Part, roll: f32, full: f32) {
    let small = sized([SIZE; 3]);
    match p.craft {
        Craft::Engine => { s.within(mul(&moved([0.0, RAIL_TOP - 0.01, 0.0]), &small), |s| loco::engine_moving(s, roll / SIZE)); }
        Craft::Tender => { s.within(mul(&moved([1.55 * SIZE, RAIL_TOP - 0.01, 0.0]), &small), |s| loco::tender_moving(s, roll / SIZE)); }
        Craft::Tram => { s.within(mul(&moved([0.0, RAIL_TOP - 0.01, 0.0]), &small), |s| loco::small_moving(s, roll / SIZE)); }
        _ => {
            wheels(s, roll);
            if let Some(good) = p.good.filter(|_| p.craft == Craft::Wagon(0)) {
                let count = ((full * 9.0) as usize).clamp(2, 9);
                // None of them reaches through the boards at the ends.
                for i in 0..count {
                    let (a, b) = ((i % 5) as f32 * 0.155 - 0.31 + (i / 5) as f32 * 0.08, unit(hash(i as u32 + 9)) - 0.5);
                    s.within(mul(&moved([a, 0.20 + (i / 5) as f32 * 0.11, b * 0.12]), &mul(&turned(1, b * 0.8), &sized([1.05; 3]))), |s| vehicles::piece(s, good));
                }
            }
        }
    }
}

/// The parts of `loco`, as large as they are in the game.
pub fn shape(craft: Craft, how: Detail) -> Shape {
    let (model, x) = match craft {
        Craft::Engine => (loco::engine(how), 0.0),
        Craft::Tender => (loco::tender(how), 1.55 * SIZE),
        _ => (loco::small(how), 0.0),
    };
    let mut s = Shape::new(how);
    s.within(mul(&moved([x, RAIL_TOP - 0.01, 0.0]), &sized([SIZE; 3])), |s| s.append(&model));
    s
}

/// A hall of bricks, a platform below a roof of iron and glass, a clock and
/// the crane. Its track runs along +z.
pub fn station(s: &mut Shape) {
    s.paint(STONE).taper([0.0, 0.0, 0.55], [3.9, 0.16, 0.80], 0.99);
    s.paint(PLASTER).of(ASHLAR).block([0.0, 0.16, 0.90], [3.86, 0.012, 0.07]);
    let hall = [-0.75, 0.10, -0.42];
    super::buildings::hall(s, hall, [2.1, 0.85, 0.95], BRICK, IRON);
    s.paint(VERDIGRIS).gable([hall[0], 0.95, hall[2]], [2.26, 0.50, 1.16]);
    super::buildings::windows(s, 0, [-0.75, 0.38, 0.06], 4, 0.46, [0.24, 0.42]);
    super::buildings::windows(s, 2, [-0.75, 0.38, -0.90], 4, 0.46, [0.24, 0.42]);
    super::buildings::windows(s, 3, [-1.80, 0.38, -0.42], 1, 0.4, [0.28, 0.42]);
    // The tower with the clock.
    super::buildings::hall(s, [0.52, 0.10, -0.42], [0.55, 1.55, 0.55], BRICK, IRON);
    s.paint(VERDIGRIS).lathe([0.52, 1.64, -0.42], &[[0.0, 0.47], [0.05, 0.45], [0.22, 0.24], [0.30, 0.10], [0.62, 0.0]], 8, false);
    s.paint(BRASS).ball([0.52, 2.27, -0.42], [0.04; 3], 8);
    for side in 0..4 {
        let [a, b] = AROUND[side as usize].map(|v| v as f32 * 0.28);
        super::buildings::gauge(s, (5 - side) % 4, [0.52 + a, 1.36, -0.42 + b], 0.17);
    }
    // The roof of the platform.
    for x in [-1.75, -0.95, -0.15, 0.65] {
        s.paint(IRON).lathe([x, 0.16, 0.62], &[[0.0, 0.05], [0.04, 0.05], [0.07, 0.024], [0.68, 0.020], [0.72, 0.045], [0.76, 0.045]], 8, false);
        s.of(BRUSHED);
        for z in [-1.0, 1.0] {
            cable(s, &[[x, 0.70, 0.62], [x, 0.83, 0.62 + 0.06 * z], [x, 0.90, 0.62 + 0.24 * z]], 0.012, 5);
        }
    }
    s.paint(IRON).block([-0.55, 0.90, 0.62], [2.60, 0.035, 0.05]);
    s.paint(SHEET_ROOF).gable([-0.55, 0.92, 0.62], [2.70, 0.13, 0.66]);
    s.paint([0.95, 0.80, 0.50, 2.35]).block([-0.55, 1.045, 0.62], [2.5, 0.018, 0.12]);
    for x in [-1.35, -0.55, 0.25] {
        s.paint(IRON).post([x, 0.80, 0.62], 0.10, 0.008, 4).paint(LAMP).ball([x, 0.78, 0.62], [0.045; 3], 8);
    }
    for (x, z, k) in [(1.72, -0.60, 0.30), (1.40, -0.72, 0.22), (1.74, -0.25, 0.20)] {
        super::buildings::crate_box(s, [x, 0.10, z], k);
    }
    s.paint(WOOD).block([-1.2, 0.27, 0.36], [0.42, 0.025, 0.11]).block([-1.2, 0.34, 0.31], [0.42, 0.10, 0.02]).block([-0.2, 0.27, 0.36], [0.42, 0.025, 0.11]).block([-0.2, 0.34, 0.31], [0.42, 0.10, 0.02]);
    s.paint(IRON).block([-1.36, 0.16, 0.36], [0.02, 0.11, 0.10]).block([-1.04, 0.16, 0.36], [0.02, 0.11, 0.10]).block([-0.36, 0.16, 0.36], [0.02, 0.11, 0.10]).block([-0.04, 0.16, 0.36], [0.02, 0.11, 0.10]);
    // Foot of the crane, and the signal.
    s.paint(IRON).lathe([1.30, 0.10, 0.10], &[[0.0, 0.32], [0.10, 0.32], [0.14, 0.24], [0.20, 0.22]], 16, false);
    s.paint(BRASS).rivets([1.30, 0.21, 0.10], 0.28, 0.03, 12);
    s.paint(IRON).post([1.86, 0.16, 0.66], 1.05, 0.022, 6);
    s.paint(BRASS).ball([1.86, 1.23, 0.66], [0.035; 3], 8);
    s.within(mul(&moved([1.86, 1.08, 0.69]), &turned(2, 0.6)), |s| { s.paint([0.62, 0.14, 0.10, 0.0]).block([-0.17, 0.0, 0.0], [0.34, 0.06, 0.012]).paint(PLASTER).of(PLAIN).block([-0.27, -0.001, 0.0], [0.05, 0.062, 0.014]); });
    s.paint(GREEN_LIGHT).ball([1.86, 1.00, 0.70], [0.025; 3], 8);
}

/// The crane swings between the train and the other side while it loads.
pub fn crane(s: &mut Shape, t: f32, busy: f32) {
    let turn = PI / 2.0 - (0.5 - 0.5 * cos(t * 1.2)) * 2.4 * busy;
    let low = 0.5 + 0.5 * cos(t * 2.4);
    s.within(mul(&moved([1.30, 0.30, 0.10]), &turned(1, turn - PI)), |s| {
        s.paint(BOILER).block([0.06, 0.0, 0.0], [0.42, 0.32, 0.32]);
        s.paint(BRASS).block([0.06, 0.32, 0.0], [0.46, 0.03, 0.36]);
        s.within(mul(&moved([0.18, 0.44, 0.0]), &turned(1, 0.0)), |s| { s.paint(IRON).post([0.0, 0.0, 0.0], 0.24, 0.035, 8); });
        s.paint(IRON);
        for z in [-0.07, 0.07] {
            s.tube([-0.10, 0.20, z], [-0.72, 0.92, z * 0.4], 0.022, 0.014, 5);
        }
        for k in 1..5 {
            let f = k as f32 / 5.0;
            s.block([mix(-0.10, -0.72, f), mix(0.20, 0.92, f), 0.0], [0.016, 0.016, 0.14 * (1.0 - f * 0.6)]);
        }
        s.paint(STEEL).tube([0.10, 0.36, 0.0], [-0.70, 0.93, 0.0], 0.006, 0.006, 4);
        let y = mix(0.30, 0.62, 1.0 - low * busy);
        s.tube([-0.73, 0.92, 0.0], [-0.73, y, 0.0], 0.006, 0.006, 4);
        s.within(moved([-0.73, 0.92, 0.0]), |s| { s.paint(BRASS).gear(0.055, 0.03, 8); });
        s.paint(BRASS).ball([-0.73, y, 0.0], [0.03; 3], 6);
        if busy > 0.0 {
            s.paint(WOOD).block([-0.73, y - 0.17, 0.0], [0.15, 0.13, 0.15]);
        }
    });
}
