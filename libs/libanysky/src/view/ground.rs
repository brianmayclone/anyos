//! The island itself with all that lies flat or runs across it: rock, decks,
//! roads, belts, pipes and cables.

use alloc::vec;
use alloc::vec::Vec;

use super::shape::*;
use crate::math::*;
use crate::rules::island::{Ground, Top, CABLE, PIPE, SIDE};
use crate::rules::{Kind, World};

pub const BELT_HEIGHT: f32 = 0.2;
pub const PIPE_HEIGHT: f32 = 0.62;
pub const CABLE_HEIGHT: f32 = 0.95;

/// How far each corner between the fields is from the open sky.
fn depth(world: &World) -> Vec<f32> {
    let n = SIDE as usize + 1;
    let mut far = vec![0u8; n * n];
    let rock = |x: i32, y: i32| world.field(x, y).ground == Ground::Rock;
    let mut all: Vec<usize> = (0..n * n).filter(|i| { let (x, y) = ((i % n) as i32, (i / n) as i32); rock(x, y) && rock(x - 1, y) && rock(x, y - 1) && rock(x - 1, y - 1) }).collect();
    let mut step = 1;
    while !all.is_empty() && step < 30 {
        all.iter().for_each(|i| far[*i] = step);
        let deep = |i: usize| [i - 1, i + 1, i - n, i + n].iter().all(|k| far[*k] >= step);
        all = all.iter().copied().filter(|i| deep(*i)).collect();
        step += 1;
    }
    far.iter().enumerate()
        .map(|(i, d)| {
            let (x, y) = ((i % n) as f32, (i / n) as f32);
            let d = f32::from(*d);
            0.55 + noise(x * 0.9, y * 0.9, 5) * 0.8 + d * 0.95 + noise(x * 0.35, y * 0.35, 9) * d * 0.75
        })
        .collect()
}

pub fn island(world: &World) -> Shape {
    let mut shape = Shape::default();
    let s = &mut shape;
    let n = SIDE as usize + 1;
    let deep = depth(world);
    let low = |x: i32, y: i32| {
        let i = y as usize * n + x as usize;
        let k = |seed| (unit(hash2(x, y, seed)) - 0.5) * 0.35;
        [x as f32 + k(1), -deep[i], y as f32 + k(2)]
    };
    let soil = |x: i32, y: i32| -> Paint {
        let g = noise(x as f32 * 0.31, y as f32 * 0.31, world.seed);
        let k = unit(hash2(x, y, 3)) * 0.05;
        let c = mix3([0.24, 0.27, 0.14], [0.40, 0.35, 0.24], smooth(0.35, 0.75, g));
        [c[0] + k, c[1] + k, c[2] + k * 0.6, 0.0]
    };
    for y in 0..SIDE {
        for x in 0..SIDE {
            let (fx, fz) = (x as f32, y as f32);
            let f = world.field(x, y);
            if f.ground == Ground::Sky {
                continue;
            }
            let deck = f.ground == Ground::Deck;
            if deck {
                s.paint(WOOD);
                for i in 0..4 {
                    let k = unit(hash2(x * 4 + i, y, 8)) * 0.10;
                    s.paint([0.38 + k, 0.25 + k * 0.7, 0.15 + k * 0.4, 0.0]);
                    let a = fz + i as f32 * 0.25;
                    s.quad([[fx, 0.0, a + 0.235], [fx + 1.0, 0.0, a + 0.235], [fx + 1.0, 0.0, a], [fx, 0.0, a]]);
                }
                s.paint(IRON).quad([[fx, -0.03, fz + 1.0], [fx + 1.0, -0.03, fz + 1.0], [fx + 1.0, -0.03, fz], [fx, -0.03, fz]]);
                s.paint(IRON).block([fx + 0.5, -0.28, fz + 0.5], [1.0, 0.12, 0.1]).block([fx + 0.5, -0.28, fz + 0.5], [0.1, 0.12, 1.0]);
                s.quad([[fx, -0.16, fz], [fx + 1.0, -0.16, fz], [fx + 1.0, -0.16, fz + 1.0], [fx, -0.16, fz + 1.0]]);
            } else {
                // Four paints meet in the corners, so no squares show.
                let c = [[0, 1], [1, 1], [1, 0], [0, 0]].map(|[a, b]| ([fx + a as f32, 0.0, fz + b as f32], soil(x + a, y + b)));
                for t in [[0, 1, 2], [0, 2, 3]] {
                    for i in t {
                        s.paint(c[i].1);
                        let p = c[i].0;
                        s.v.extend_from_slice(&[p[0], p[1], p[2], 0.0, 1.0, 0.0]);
                        let paint = s.paint;
                        s.v.extend_from_slice(&paint);
                    }
                }
                let k = unit(hash2(x, y, 4)) * 0.07;
                s.paint([0.30 + k, 0.25 + k, 0.22 + k, 0.0]);
                s.quad([low(x, y), low(x + 1, y), low(x + 1, y + 1), low(x, y + 1)]);
            }
            for (side, a, b) in [(0u8, [1, 1], [1, 0]), (1, [0, 1], [1, 1]), (2, [0, 0], [0, 1]), (3, [1, 0], [0, 0])] {
                let [nx, ny] = World::neighbour(x, y, side);
                let other = world.field(nx, ny).ground;
                if other != Ground::Sky && (deck || other == Ground::Rock) {
                    continue;
                }
                let at = |c: [i32; 2], h: f32| [fx + c[0] as f32, h, fz + c[1] as f32];
                if deck {
                    s.paint(BRASS).quad([at(a, -0.16), at(b, -0.16), at(b, 0.0), at(a, 0.0)]);
                } else {
                    // Turf above, rock below.
                    let (la, lb) = (low(x + a[0], y + a[1]), low(x + b[0], y + b[1]));
                    let k = unit(hash2(x + side as i32 * 99, y, 6)) * 0.08;
                    let (ma, mb) = (at(a, -0.16), at(b, -0.16));
                    s.paint([0.24, 0.24, 0.13, 0.0]).quad([ma, mb, at(b, 0.0), at(a, 0.0)]);
                    s.paint([0.36 + k, 0.30 + k, 0.26 + k, 0.0]).quad([la, lb, mb, ma]);
                }
            }
            if !deck && f.building == 0 && f.top == Top::Free && f.above == 0 {
                let h = hash2(x, y, world.seed);
                let at = [fx + 0.2 + unit(h) * 0.6, 0.0, fz + 0.2 + unit(hash(h)) * 0.6];
                match h % 23 {
                    0 | 1 => { s.paint([0.36, 0.34, 0.33, 0.0]).ball(at, [0.12, 0.08, 0.1], 5); }
                    2..=5 => {
                        for k in 0..4 {
                            let a = k as f32 * 1.9 + unit(h);
                            s.paint([0.26, 0.36, 0.14, 0.0]).tube(at, [at[0] + cos(a) * 0.09, 0.14, at[2] + sin(a) * 0.09], 0.02, 0.0, 3);
                        }
                    }
                    6 => tree(s, at, h),
                    7 => {
                        // A forgotten gear.
                        s.within(mul(&moved([at[0], 0.03, at[2]]), &turned(0, PI / 2.0 - 0.25)), |s| { s.paint([0.45, 0.27, 0.17, 0.3]).gear(0.16, 0.05, 8); });
                    }
                    _ => {}
                }
            }
        }
    }
    // The machine that carries it all looks out below.
    let mid = SIDE as f32 / 2.0 + 0.5;
    s.within(moved([mid, 0.0, mid]), |s| {
        s.paint(IRON).tube([0.0, -7.0, 0.0], [0.0, -13.5, 0.0], 2.6, 1.5, 14);
        s.paint(BRASS).ring([0.0, -9.5, 0.0], 2.4, 0.22, 20).ring([0.0, -11.8, 0.0], 2.0, 0.18, 20).ring([0.0, -13.5, 0.0], 1.6, 0.2, 20);
        s.paint([0.35, 0.92, 0.85, 1.75]).cap([0.0, -13.6, 0.0], [1.2, 1.9, 1.2], 10, 3, -1.0, 0.0);
    });
    shape
}

fn tree(s: &mut Shape, at: V3, look: u32) {
    let k = 0.8 + unit(hash(look)) * 0.5;
    s.within(mul(&moved(at), &sized([k; 3])), |s| {
        s.paint(DARK_WOOD).tube([0.0; 3], [0.03, 0.42, 0.0], 0.05, 0.03, 5);
        for (i, (x, y, z, r)) in [(0.0, 0.62, 0.0, 0.26), (0.16, 0.5, 0.08, 0.18), (-0.12, 0.52, -0.1, 0.19), (0.02, 0.8, -0.02, 0.17)].into_iter().enumerate() {
            let c = i as f32 * 0.025;
            s.paint([0.42 + c, 0.36 - c, 0.13, 0.0]).ball([x, y, z], [r, r * 0.85, r], 7);
        }
    });
}

fn joins(world: &World, x: i32, y: i32, line: u8) -> bool {
    let f = world.field(x, y);
    f.above & line != 0
        || f.building.checked_sub(1).and_then(|n| world.building(n)).is_some_and(|b| {
            let s = b.kind.spec();
            if line == PIPE { s.steam > 0 || b.kind == Kind::Boiler } else { s.power > 0 || matches!(b.kind, Kind::Turbine | Kind::Wind | Kind::Solar) }
        })
}

/// Roads, belts, pipes and cables. Rebuilt whenever something is laid.
pub fn lines(world: &World) -> Shape {
    let mut shape = Shape::default();
    let s = &mut shape;
    for (i, f) in world.fields.iter().enumerate() {
        let (x, y) = (i as i32 % SIDE, i as i32 / SIDE);
        let (cx, cz) = (x as f32 + 0.5, y as f32 + 0.5);
        match f.top {
            Top::Free => {}
            Top::Road => {
                let (fx, fz) = (x as f32, y as f32);
                s.paint([0.17, 0.155, 0.145, 0.0]).quad([[fx, 0.012, fz + 1.0], [fx + 1.0, 0.012, fz + 1.0], [fx + 1.0, 0.012, fz], [fx, 0.012, fz]]);
                for k in 0..16 {
                    let (a, b) = (k % 4, k / 4);
                    let shift = if b % 2 == 0 { 0.0 } else { 0.06 };
                    let c = 0.30 + unit(hash2(x * 4 + a, y * 4 + b, 2)) * 0.12;
                    let (px, pz) = (fx + 0.02 + a as f32 * 0.245 + shift, fz + 0.02 + b as f32 * 0.25);
                    let w = if a == 3 { 0.21 - shift } else { 0.21 };
                    s.paint([c, c * 0.95, c * 0.9, 0.0]).quad([[px, 0.022, pz + 0.21], [px + w, 0.022, pz + 0.21], [px + w, 0.022, pz], [px, 0.022, pz]]);
                }
                if hash2(x, y, 77) % 9 == 0 && f.above == 0 {
                    let open = (0..4).find(|&n| { let [a, b] = World::neighbour(x, y, n); let g = world.field(a, b); g.top == Top::Free && g.building == 0 && g.ground != Ground::Sky });
                    if let Some(n) = open {
                        let [a, b] = World::neighbour(0, 0, n);
                        super::buildings::lantern(s, [cx + a as f32 * 0.46, 0.0, cz + b as f32 * 0.46]);
                    }
                }
            }
            Top::Belt(to) | Top::Splitter(to) => {
                let splitter = matches!(f.top, Top::Splitter(_));
                s.within(mul(&moved([cx, 0.0, cz]), &turned(1, -f32::from(to) * PI / 2.0)), |s| {
                    s.paint([0.10, 0.09, 0.09, 0.15]).block([0.0, 0.08, 0.0], [1.0, 0.1, 0.46]);
                    for z in [-0.26, 0.26] {
                        s.paint(BRASS).block([0.0, 0.09, z], [1.0, 0.13, 0.05]);
                        s.paint(IRON).block([-0.3, 0.0, z], [0.06, 0.1, 0.06]).block([0.3, 0.0, z], [0.06, 0.1, 0.06]);
                    }
                    if splitter {
                        s.paint(COPPER).block([0.0, 0.02, 0.0], [0.72, 0.2, 0.72]);
                        s.paint(BRASS).block([0.0, 0.42, 0.0], [0.5, 0.06, 0.5]);
                        for (a, b) in [(-0.2, -0.2), (0.2, -0.2), (-0.2, 0.2), (0.2, 0.2)] {
                            s.post([a, 0.2, b], 0.24, 0.025, 5);
                        }
                    }
                });
            }
        }
        for (line, h) in [(PIPE, PIPE_HEIGHT), (CABLE, CABLE_HEIGHT)] {
            if f.above & line == 0 {
                continue;
            }
            let pipe = line == PIPE;
            let c = if pipe { [cx, h, cz] } else { [cx + 0.3, h, cz + 0.3] };
            let links = [0u8, 1, 2, 3].map(|side| { let [a, b] = World::neighbour(x, y, side); joins(world, a, b, line) });
            let straight = links == [true, false, true, false] || links == [false, true, false, true];
            for (side, linked) in links.into_iter().enumerate() {
                if !linked {
                    continue;
                }
                let [a, b] = World::neighbour(0, 0, side as u8);
                let to = [c[0] + a as f32 * 0.5, h - if pipe { 0.0 } else { 0.06 }, c[2] + b as f32 * 0.5];
                if pipe {
                    s.paint(COPPER).tube(c, to, 0.075, 0.075, 8);
                    s.paint(BRASS).tube([to[0] - a as f32 * 0.05, h, to[2] - b as f32 * 0.05], to, 0.1, 0.1, 8);
                } else {
                    s.paint(COAL).tube(c, to, 0.018, 0.018, 4);
                }
            }
            if pipe {
                if !straight {
                    s.paint(BRASS).ball(c, [0.11; 3], 8);
                }
                if !straight || (x + y) % 3 == 0 {
                    // The feet stand beside roads and belts.
                    s.paint(IRON).block([cx - 0.46, 0.0, cz - 0.46], [0.05, h - 0.08, 0.05]).block([cx + 0.46, 0.0, cz + 0.46], [0.05, h - 0.08, 0.05]);
                    s.tube([cx - 0.46, h - 0.1, cz - 0.46], [cx + 0.46, h - 0.1, cz + 0.46], 0.02, 0.02, 4);
                }
            } else if !straight || (x + y) % 3 == 0 {
                s.paint(DARK_WOOD).post([c[0], 0.0, c[2]], h - 0.05, 0.03, 5);
                s.paint(PLASTER).ball([c[0], h, c[2]], [0.045, 0.06, 0.045], 6);
            }
        }
    }
    shape
}
