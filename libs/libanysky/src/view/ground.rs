//! The island itself with all that lies flat or runs across it: rock, decks,
//! roads, belts, pipes and cables.

use alloc::vec;
use alloc::vec::Vec;

use super::shape::*;
use super::skin::*;
use crate::math::*;
use crate::rules::island::{Ground, Top, CABLE, PIPE, SIDE};
use crate::rules::{Kind, World};

pub const BELT_HEIGHT: f32 = 0.2;
pub const PIPE_HEIGHT: f32 = 0.62;
pub const CABLE_HEIGHT: f32 = 0.95;

/// Fields along each side of a tile.
pub const TILE: i32 = 16;

/// The shape of the rock, for all tiles.
pub struct Land {
    deep: Vec<f32>,
    pub deepest: f32,
    /// How many corners away the open sky is.
    far: Vec<u8>,
}

impl Land {
    pub fn new(world: &World) -> Land {
        let (deep, far) = depth(world);
        Land { deepest: deep.iter().fold(0.0, |a, b| a.max(*b)), deep, far }
    }
}

/// How far each corner between the fields is from the open sky.
fn depth(world: &World) -> (Vec<f32>, Vec<u8>) {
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
    let deep = far.iter().enumerate()
        .map(|(i, d)| {
            let (x, y) = ((i % n) as f32, (i / n) as f32);
            let d = f32::from(*d);
            0.55 + noise(x * 0.9, y * 0.9, 5) * 0.8 + d * 0.95 + noise(x * 0.35, y * 0.35, 9) * d * 0.75
        })
        .collect();
    (deep, far)
}

/// The fields of a tile.
fn fields([x, y]: [i32; 2]) -> impl Iterator<Item = [i32; 2]> {
    (0..TILE * TILE).map(move |i| [x * TILE + i % TILE, y * TILE + i / TILE])
}

/// Rock and decks of one tile.
pub fn island(world: &World, land: &Land, tile: [i32; 2], how: Detail) -> Shape {
    let mut shape = Shape::new(how);
    let s = &mut shape;
    let n = SIDE as usize + 1;
    let deep = &land.deep;
    let low = |x: i32, y: i32| {
        let i = y as usize * n + x as usize;
        let k = |seed| (unit(hash2(x, y, seed)) - 0.5) * 0.35;
        [x as f32 + k(1), -deep[i], y as f32 + k(2)]
    };
    let soil = |x: i32, y: i32| -> Paint {
        let g = noise(x as f32 * 0.31, y as f32 * 0.31, world.seed);
        let k = unit(hash2(x, y, 3)) * 0.05;
        let c = mix3([0.24, 0.27, 0.17], [0.36, 0.33, 0.26], smooth(0.35, 0.75, g));
        [c[0] + k, c[1] + k, c[2] + k * 0.6, 0.0]
    };
    {
        for [x, y] in fields(tile) {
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
                for i in [0, 1, 2, 0, 2, 3] {
                    let (p, paint) = c[i];
                    s.paint(paint).of(GRASS).corner(p, [0.0, 1.0, 0.0], [p[0] / SIZES[11], -p[2] / SIZES[11]], [1.0, 0.0, 0.0]);
                }
                // Below the middle nobody can look.
                let k = unit(hash2(x, y, 4)) * 0.07;
                let hidden = land.far[y as usize * n + x as usize] > 4;
                s.paint([0.42 + k, 0.38 + k, 0.35 + k, 0.0]).of(ROCK);
                let q = [[x, y], [x + 1, y], [x + 1, y + 1], [x, y + 1]].map(|[a, b]| {
                    let d = |a: i32, b: i32| deep[b.clamp(0, SIDE) as usize * n + a.clamp(0, SIDE) as usize];
                    (low(a, b), normalize([d(a - 1, b) - d(a + 1, b), -1.6, d(a, b - 1) - d(a, b + 1)]))
                });
                for i in if hidden { &[][..] } else { &[0, 1, 2, 0, 2, 3] } {
                    let (p, dir) = q[*i];
                    s.corner(p, dir, [p[0] / SIZES[12], p[2] / SIZES[12]], [1.0, 0.0, 0.0]);
                }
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
                    s.paint([0.30, 0.29, 0.17, 0.0]).of(GRASS).quad([ma, mb, at(b, 0.0), at(a, 0.0)]);
                    s.paint([0.44 + k, 0.40 + k, 0.36 + k, 0.0]).of(ROCK);
                    let out = [nx as f32 - fx, -0.35, ny as f32 - fz];
                    let run = if nx == x { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] };
                    for i in [0, 1, 2, 0, 2, 3] {
                        let p = [la, lb, mb, ma][i];
                        s.corner(p, out, [(p[0] + p[2]) / SIZES[12], p[1] / SIZES[12]], run);
                    }
                }
            }
            if !deck && f.building == 0 && f.top == Top::Free && f.above == 0 {
                let h = hash2(x, y, world.seed);
                let at = [fx + 0.2 + unit(h) * 0.6, 0.0, fz + 0.2 + unit(hash(h)) * 0.6];
                if how.fine && !s.far() {
                    tufts(s, [fx, 0.0, fz], h, soil(x, y));
                }
                match h % 23 {
                    0 | 1 => { s.paint([0.36, 0.34, 0.33, 0.0]).ball(at, [0.12, 0.08, 0.1], 5); }
                    2..=5 => {
                        for k in 0..4 {
                            let a = k as f32 * 1.9 + unit(h);
                            s.paint([0.33, 0.38, 0.18, 0.0]).tube(at, [at[0] + cos(a) * 0.07, 0.11, at[2] + sin(a) * 0.07], 0.012, 0.0, 3);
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
    shape
}

/// The machine that carries it all looks out below.
pub fn keel(how: Detail) -> Shape {
    let mut s = Shape::new(how);
    let mid = SIDE as f32 / 2.0 + 0.5;
    s.within(moved([mid, 0.0, mid]), |s| {
        s.paint(IRON).tube([0.0, -7.0, 0.0], [0.0, -13.5, 0.0], 2.6, 1.5, 14);
        s.paint(BRASS).ring([0.0, -9.5, 0.0], 2.4, 0.22, 20).ring([0.0, -11.8, 0.0], 2.0, 0.18, 20).ring([0.0, -13.5, 0.0], 1.6, 0.2, 20);
        s.paint([0.35, 0.92, 0.85, 1.75]).cap([0.0, -13.6, 0.0], [1.2, 1.9, 1.2], 10, 3, -1.0, 0.0);
    });
    s
}

/// Blades of grass, a few in every place.
fn tufts(s: &mut Shape, at: V3, seed: u32, soil: Paint) {
    let mut h = seed;
    let mut next = || { h = hash(h); unit(h) };
    for _ in 0..if s.dot > 0.0 { 3 } else { 5 } {
        let (cx, cz) = (at[0] + next(), at[2] + next());
        for _ in 0..4 {
            let (x, z, a, tall) = (cx + next() * 0.10 - 0.05, cz + next() * 0.10 - 0.05, next() * TAU, 0.04 + next() * 0.07);
            let (dx, dz) = (cos(a) * 0.007, sin(a) * 0.007);
            let tip = [x + (next() - 0.5) * 0.06, tall, z + (next() - 0.5) * 0.06];
            let k = 0.9 + next() * 0.4;
            s.paint([soil[0] * k, soil[1] * k * 1.08, soil[2] * k, 0.0]).of(PLAIN);
            let up = [0.0, 1.0, 0.0];
            s.tri([[x - dx, 0.0, z - dz], [x + dx, 0.0, z + dz], tip], [up; 3]);
            s.tri([[x + dx, 0.0, z + dz], [x - dx, 0.0, z - dz], tip], [up; 3]);
        }
    }
}

fn tree(s: &mut Shape, at: V3, look: u32) {
    let k = 0.8 + unit(hash(look)) * 0.5;
    s.within(mul(&moved(at), &sized([k; 3])), |s| {
        s.paint(DARK_WOOD).tube([0.0; 3], [0.03, 0.42, 0.0], 0.05, 0.03, 6);
        s.tube([0.02, 0.32, 0.0], [0.17, 0.55, 0.08], 0.022, 0.012, 5).tube([0.02, 0.30, 0.0], [-0.13, 0.55, -0.10], 0.022, 0.012, 5).tube([0.03, 0.4, 0.0], [0.02, 0.78, -0.02], 0.028, 0.010, 5);
        let mut h = look;
        for (i, (x, y, z, r)) in [(0.0f32, 0.62f32, 0.0f32, 0.26f32), (0.16, 0.5, 0.08, 0.18), (-0.12, 0.52, -0.1, 0.19), (0.02, 0.8, -0.02, 0.17)].into_iter().enumerate() {
            let c = i as f32 * 0.02;
            if !s.fine {
                s.paint([0.42 + c, 0.36 - c, 0.13, 0.0]).ball([x, y, z], [r, r * 0.85, r], 7);
                continue;
            }
            // Dark inside, leaves all around.
            s.paint([0.13, 0.14, 0.07, 0.0]).of(ROUGH).ball([x, y, z], [r * 0.72, r * 0.60, r * 0.72], 5);
            // Fewer but larger leaves where nobody can count them.
            let coarse = 1.0 + s.dot * 60.0;
            for _ in 0..(r * 2100.0 / (coarse * coarse)) as u32 {
                let mut next = || { h = hash(h); unit(h) };
                let (a, up) = (next() * TAU, next() * 2.0 - 1.0);
                let flat = sqrt(1.0 - up * up);
                let n = [cos(a) * flat, up, sin(a) * flat];
                let out = r * (0.70 + next() * 0.38);
                let p = [x + n[0] * out, y + n[1] * out * 0.85, z + n[2] * out];
                let (b, d) = (next() * TAU, (0.015 + next() * 0.013) * coarse);
                let u = normalize([cos(b), next() - 0.5, sin(b)]);
                let v = scale(normalize(cross(n, u)), d * 0.6);
                let u = scale(u, d);
                let (k, warm) = (0.75 + next() * 0.5, next() * 0.10);
                s.paint([(0.27 + warm + c) * k, (0.29 - warm * 0.3) * k, 0.13 * k, 0.0]).of(PLAIN);
                // Leaves take the light of the whole crown.
                let n = normalize(add(n, [0.0, 0.35, 0.0]));
                let q = [sub(p, u), sub(p, v), add(p, u), add(p, v)];
                s.quad_n(q, [n; 4]).quad_n([q[3], q[2], q[1], q[0]], [n; 4]);
            }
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

/// Roads, belts, pipes and cables of one tile.
pub fn lines(world: &World, tile: [i32; 2], how: Detail) -> Shape {
    let mut shape = Shape::new(how);
    let s = &mut shape;
    for [x, y] in fields(tile) {
        let f = world.field(x, y);
        let (cx, cz) = (x as f32 + 0.5, y as f32 + 0.5);
        match f.top {
            Top::Free | Top::Rail => {}
            Top::Road | Top::Crossing => {
                let (fx, fz) = (x as f32, y as f32);
                s.paint(if how.fine { [0.42, 0.42, 0.42, 0.0] } else { [0.17, 0.155, 0.145, 0.0] }).of(COBBLE);
                for (px, pz) in [(fx, fz + 1.0), (fx + 1.0, fz + 1.0), (fx + 1.0, fz), (fx, fz + 1.0), (fx + 1.0, fz), (fx, fz)] {
                    s.corner([px, 0.02, pz], [0.0, 1.0, 0.0], [px / SIZES[13], -pz / SIZES[13]], [1.0, 0.0, 0.0]);
                }
                if !how.fine {
                    // No surfaces there, so the stones are laid one by one.
                    let n = if s.dot > 0.03 { 2 } else { 4 };
                    let one = 1.0 / n as f32;
                    for k in 0..n * n {
                        let (a, b) = (k % n, k / n);
                        let shift = if b % 2 == 0 { 0.0 } else { 0.06 };
                        let c = 0.30 + unit(hash2(x * 4 + a, y * 4 + b, 2)) * 0.12;
                        let (px, pz) = (fx + 0.02 + a as f32 * (one - 0.005) + shift, fz + 0.02 + b as f32 * one);
                        let w = one - 0.04;
                        let (w, l) = (if a == n - 1 { w - shift } else { w }, w);
                        s.paint([c, c * 0.95, c * 0.9, 0.0]).quad([[px, 0.03, pz + l], [px + w, 0.03, pz + l], [px + w, 0.03, pz], [px, 0.03, pz]]);
                    }
                }
                // Kerbs where the road ends.
                for side in if how.fine { 0..4 } else { 0..0 } {
                    let [a, b] = World::neighbour(x, y, side);
                    let g = world.field(a, b);
                    if g.top.road() || g.building != 0 {
                        continue;
                    }
                    let [a, b] = World::neighbour(0, 0, side).map(|v| v as f32);
                    for k in 0..3 {
                        let (along, tone) = (k as f32 / 3.0 - 0.333, unit(hash2(x * 3 + k, y * 5 + i32::from(side), 12)) * 0.08);
                        s.paint([0.46 + tone, 0.45 + tone, 0.43 + tone, 0.0]).of(ASHLAR);
                        s.block([cx + a * 0.47 + b.abs() * along, 0.0, cz + b * 0.47 + a.abs() * along], [0.055 + b.abs() * 0.27, 0.045, 0.055 + a.abs() * 0.27]);
                    }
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
        if f.top.rail() {
            super::rail::field(s, world, x, y);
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
