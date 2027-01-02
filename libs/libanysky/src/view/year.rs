//! What a season leaves on an isle: blossoms along the fields, sails over the
//! playgrounds, leaves in the lanes and carts full of the harvest, hoar frost,
//! bright windows at school and a sledge.

use super::ground::{lean, TILE};
use super::motion::{Age, Deed, Pose, PACE};
use super::scene::{middle, quarter_matrix};
use super::shape::*;
use super::skin::*;
use super::actors;
use crate::math::*;
use crate::rules::island::{Ground, Top};
use crate::rules::sites::Site;
use crate::rules::{Kind, World};

const STRAW: Paint = [0.62, 0.50, 0.24, 0.0];
const FROST: Paint = [0.66, 0.71, 0.76, 0.05];
const SAIL: [Paint; 2] = [[0.78, 0.66, 0.44, 0.0], [0.64, 0.34, 0.20, 0.0]];
/// Warm light that can be seen by day.
const GLOW: Paint = [1.0, 0.70, 0.34, 1.55];

/// All of it on one tile of the ground.
pub(super) fn tile(world: &World, at: [i32; 2], season: usize, how: Detail) -> Shape {
    let mut shape = Shape::new(how);
    let s = &mut shape;
    // Nobody sees a leaf from that far.
    if !how.fine || how.dot > 0.02 || world.site == Site::Orbit { return shape; }
    let green = !matches!(world.site, Site::Glass | Site::Storm | Site::Launch);
    for y in at[1] * TILE..(at[1] + 1) * TILE {
        for x in at[0] * TILE..(at[0] + 1) * TILE {
            let f = world.field(x, y);
            let h = hash2(x, y, 631 + season as u32);
            let free = f.ground == Ground::Rock && f.building == 0 && f.top == Top::Free && f.above == 0 && !world.overbuilt(x, y);
            let road = f.top == Top::Road && f.ground != Ground::Sky && !world.departs(x, y, 0);
            if free && season == 0 && green && (by_field(world, x, y) || h % 9 == 0) {
                s.within(lean(world, x, y), |s| blossoms(s, x, y, h));
            }
            if free && season == 3 && h % 10 < 7 {
                s.within(lean(world, x, y), |s| frost(s, x, y, h));
            }
            if road && season == 2 && green && h % 3 > 0 {
                s.within(lean(world, x, y), |s| leaves(s, x, y, h));
            }
        }
    }
    for (n, b) in world.all().filter(|(_, b)| b.x.div_euclid(TILE) == at[0] && b.y.div_euclid(TILE) == at[1]) {
        let m = mul(&moved(middle(world, b)), &quarter_matrix(b.turn));
        match (b.kind, season) {
            (Kind::Playground, 1) => { s.within(m, sails); }
            (Kind::School, 3) => { s.within(m, lit); }
            (Kind::Acre, 2) => {
                let around = b.around().map(|(p, _)| p).filter(|[x, y]| { let f = world.field(*x, *y); f.building == 0 && f.top == Top::Free && f.above == 0 && f.ground == Ground::Rock && !world.overbuilt(*x, *y) });
                let list: alloc::vec::Vec<_> = around.collect();
                if let Some([x, y]) = list.get(hash(u32::from(n)) as usize % list.len().max(1)) {
                    let m = mul(&lean(world, *x, *y), &mul(&moved([*x as f32 + 0.5, 0.0, *y as f32 + 0.5]), &turned(1, (hash(u32::from(n) ^ 5) % 4) as f32 * PI / 2.0 + 0.3)));
                    s.within(m, |s| harvest(s, hash(u32::from(n))));
                }
            }
            _ => {}
        }
    }
    shape
}

/// Next to something that grows.
fn by_field(world: &World, x: i32, y: i32) -> bool {
    (-1..=1).any(|b| (-1..=1).any(|a| world.field(x + a, y + b).building.checked_sub(1).and_then(|n| world.building(n)).is_some_and(|b| b.kind == Kind::Acre)))
}

/// Little tufts of flowers, each of one kind.
fn blossoms(s: &mut Shape, x: i32, y: i32, h: u32) {
    const COLORS: [Paint; 5] = [[0.82, 0.46, 0.56, 0.0], [0.86, 0.82, 0.72, 0.0], [0.84, 0.62, 0.16, 0.0], [0.46, 0.36, 0.66, 0.0], [0.76, 0.24, 0.20, 0.0]];
    let mut h = h;
    let mut next = || { h = hash(h); unit(h) };
    for _ in 0..if s.dot > 0.0 { 3 } else { 5 } {
        let (cx, cz, c) = (x as f32 + 0.1 + next() * 0.8, y as f32 + 0.1 + next() * 0.8, COLORS[(next() * 4.99) as usize]);
        for _ in 0..if s.dot > 0.0 { 4 } else { 7 } {
            let (px, pz, tall) = (cx + (next() - 0.5) * 0.20, cz + (next() - 0.5) * 0.20, 0.05 + next() * 0.06);
            let top = [px + (next() - 0.5) * 0.02, tall, pz + (next() - 0.5) * 0.02];
            s.paint([0.22, 0.30, 0.10, 0.0]).of(PLAIN).tube([px, 0.0, pz], top, 0.003, 0.002, 3);
            s.paint(c).dome([top[0], top[1] - 0.004, top[2]], [0.014 + next() * 0.006, 0.010, 0.016], 5);
            s.paint(STRAW).ball([top[0], top[1] + 0.006, top[2]], [0.005; 3], 4);
        }
    }
}

/// Copper leaves, and a small heap of them where the wind leaves them.
fn leaves(s: &mut Shape, x: i32, y: i32, h: u32) {
    const COLORS: [Paint; 4] = [[0.56, 0.24, 0.08, 0.0], [0.66, 0.40, 0.10, 0.0], [0.42, 0.16, 0.07, 0.0], [0.70, 0.52, 0.16, 0.0]];
    let mut h = h;
    let mut next = || { h = hash(h); unit(h) };
    let heap = next() < 0.35;
    let (cx, cz) = (x as f32 + if next() < 0.5 { 0.10 } else { 0.90 }, y as f32 + 0.2 + next() * 0.6);
    for k in 0..if s.dot > 0.0 { 16 } else { 34 } {
        let (px, pz, py) = if heap && k % 3 > 0 { (cx + (next() - 0.5) * 0.16, cz + (next() - 0.5) * 0.24, 0.036 + next() * 0.03) } else { (x as f32 + next(), y as f32 + next(), 0.036) };
        let (a, r, lift) = (next() * TAU, 0.014 + next() * 0.010, next() * 0.008);
        let (u, v) = ([cos(a) * r, lift, sin(a) * r], [-sin(a) * r * 0.55, 0.0, cos(a) * r * 0.55]);
        let p = [px, py, pz];
        s.paint(COLORS[(next() * 3.99) as usize]).of(PLAIN).quad_n([sub(p, u), add(p, v), add(p, u), sub(p, v)], [[0.0, 1.0, 0.0]; 4]);
    }
}

/// A white breath over the ground, and needles of ice on what stands up.
fn frost(s: &mut Shape, x: i32, y: i32, h: u32) {
    let mut h = h;
    let mut next = || { h = hash(h); unit(h) };
    let up = [0.0, 1.0, 0.0];
    // Many small flecks, so that no edge can be seen.
    for _ in 0..if s.dot > 0.0 { 9 } else { 16 } {
        let (cx, cz, r) = (x as f32 + 0.06 + next() * 0.88, y as f32 + 0.06 + next() * 0.88, 0.02 + next() * next() * 0.07);
        let white = 0.62 + next() * 0.30;
        let rim: [V3; 7] = core::array::from_fn(|k| { let a = k as f32 * TAU / 7.0; let r = r * (0.65 + next() * 0.4); [cx + cos(a) * r, 0.006, cz - sin(a) * r] });
        s.paint([FROST[0] * white, FROST[1] * white, FROST[2] * white, 0.05]).of(PLAIN);
        for k in 0..7 { s.tri([[cx, 0.010, cz], rim[k], rim[(k + 1) % 7]], [up; 3]); }
    }
    for _ in 0..if s.dot > 0.0 { 5 } else { 12 } {
        let (px, pz, a, tall) = (x as f32 + next(), y as f32 + next(), next() * TAU, 0.05 + next() * 0.07);
        let (dx, dz) = (cos(a) * 0.006, sin(a) * 0.006);
        let tip = [px + (next() - 0.5) * 0.05, tall, pz + (next() - 0.5) * 0.05];
        s.paint([0.80, 0.86, 0.92, 0.3]).of(PLAIN);
        s.tri([[px - dx, 0.0, pz - dz], [px + dx, 0.0, pz + dz], tip], [up; 3]);
        s.tri([[px + dx, 0.0, pz + dz], [px - dx, 0.0, pz - dz], tip], [up; 3]);
    }
}

/// Two sails on masts over the lot of a playground.
fn sails(s: &mut Shape) {
    let masts = [[-1.40, 1.86, -0.88], [-0.10, 1.62, 0.90], [-1.40, 1.50, 0.90], [1.40, 1.62, -0.88], [1.40, 1.90, 0.90], [-0.10, 1.95, -0.90]];
    for [x, y, z] in masts {
        s.paint(DARK_WOOD).of(PLANKS).tube([x, 0.12, z], [x, y + 0.05, z], 0.034, 0.026, 6);
        s.paint(BRASS).of(BRUSHED).ball([x, y + 0.07, z], [0.035; 3], 6).ring([x, y - 0.02, z], 0.032, 0.008, 7);
    }
    for (corners, paint) in [([0, 2, 1, 5], SAIL[0]), ([5, 1, 4, 3], SAIL[1])] {
        let [a, b, c, d] = corners.map(|k: usize| masts[k]);
        const N: usize = 7;
        // The cloth hangs a little, and its seams curve inwards.
        let p = |u: f32, v: f32| {
            let (w, e) = (0.5 - u, 0.5 - v);
            let (u, v) = (0.5 - w * (1.0 - 0.20 * (1.0 - 4.0 * e * e)), 0.5 - e * (1.0 - 0.20 * (1.0 - 4.0 * w * w)));
            let q = mix3(mix3(a, b, v), mix3(d, c, v), u);
            [q[0], q[1] - 0.95 * u * (1.0 - u) * v * (1.0 - v) * 2.0, q[2]]
        };
        for i in 0..N {
            for j in 0..N {
                let at = |i: usize, j: usize| p(i as f32 / N as f32, j as f32 / N as f32);
                let q = [at(i, j), at(i, j + 1), at(i + 1, j + 1), at(i + 1, j)];
                let n = normalize(cross(sub(q[1], q[0]), sub(q[3], q[0])));
                s.paint(paint).of(CLOTH).quad_n(q, [n; 4]).quad_n([q[3], q[2], q[1], q[0]], [n; 4]);
            }
        }
    }
}

/// The tall windows of a school shine early in the day.
fn lit(s: &mut Shape) {
    let mut pane = |side: u8, at: V3, count: usize, gap: f32, [w, h]: [f32; 2]| {
        s.within(mul(&moved(at), &turned(1, f32::from(side) * PI / 2.0)), |s| {
            for i in 0..count {
                let x = (i as f32 - (count - 1) as f32 / 2.0) * gap;
                for (dx, y) in [(-0.25, 0.04), (0.25, 0.04), (-0.25, 0.44), (0.25, 0.44)] {
                    s.paint(GLOW).of(PLAIN).block([x + dx * w, y * h, 0.0235], [w * 0.40, h * 0.34, 0.004]);
                }
            }
        });
    };
    for (side, sign) in [(1, 1.0), (3, -1.0)] {
        for y in [0.31, 0.83] {
            pane(side, [sign * 1.255, y, -0.33], 3, 0.48, [0.26, 0.36]);
            pane(0, [sign * 0.85, y, 0.54], 2, 0.40, [0.24, 0.36]);
        }
    }
    pane(2, [0.0, 0.31, -1.20], 5, 0.46, [0.24, 0.43]);
}

/// A cart with sheaves and pumpkins that waits for its horse of steam.
fn harvest(s: &mut Shape, look: u32) {
    const R: f32 = 0.10;
    for x in [-0.17, 0.17] {
        s.paint(IRON).of(PLAIN).tube([x, R, -0.17], [x, R, 0.17], 0.014, 0.014, 5);
        for z in [-0.17, 0.17] { s.within(moved([x, R, z]), |s| { s.paint(WOOD).wheel(R, 0.028, 8); }); }
    }
    s.paint(WOOD).of(PLANKS).block([0.0, 0.13, 0.0], [0.58, 0.03, 0.28]);
    for z in [-0.145, 0.145] { s.within(mul(&moved([0.0, 0.16, z]), &turned(0, 0.18 * z.signum())), |s| { s.paint(DARK_WOOD).of(PLANKS).block([0.0, 0.0, 0.0], [0.60, 0.035, 0.016]).block([0.0, 0.065, 0.0], [0.60, 0.035, 0.016]); }); }
    for x in [-0.28, 0.28] { s.paint(DARK_WOOD).of(PLANKS).block([x, 0.15, 0.0], [0.02, 0.10, 0.28]); }
    s.paint(DARK_WOOD).tube([0.29, 0.14, 0.0], [0.56, 0.03, 0.0], 0.014, 0.012, 5);
    // Sheaves lie across, each tied in the middle.
    for (i, (x, y, z)) in [(-0.20, 0.215, 0.0), (-0.08, 0.215, 0.01), (-0.14, 0.300, -0.01)].into_iter().enumerate() {
        let d = 0.02 * (i as f32 - 1.0);
        s.paint(STRAW).of(ROUGH).tube([x - d, y, z - 0.20], [x, y, z], 0.066, 0.036, 9).tube([x, y, z], [x + d, y, z + 0.20], 0.036, 0.070, 9);
        s.paint(DARK_WOOD).of(PLAIN).tube([x, y, z - 0.012], [x, y, z + 0.012], 0.040, 0.040, 9);
    }
    let mut h = look;
    let mut next = || { h = hash(h); unit(h) };
    for (x, y, z) in [(0.06, 0.205, -0.07), (0.07, 0.200, 0.07), (0.19, 0.205, 0.0), (0.20, 0.195, -0.10), (0.20, 0.195, 0.10), (0.13, 0.280, 0.01), (0.42, 0.045, 0.17), (-0.10, 0.045, 0.27)] {
        let r = 0.046 + next() * 0.016;
        let k = 0.85 + next() * 0.3;
        for i in 0..6 {
            let a = i as f32 * TAU / 6.0;
            s.paint([0.72 * k, 0.33 * k, 0.07, 0.0]).of(PLAIN).ball([x + cos(a) * r * 0.45, y, z + sin(a) * r * 0.45], [r * 0.66, r * 0.80, r * 0.66], 6);
        }
        s.paint([0.26, 0.30, 0.10, 0.0]).tube([x, y + r * 0.6, z], [x + 0.008, y + r * 1.15, z], 0.008, 0.006, 4);
    }
}

/// In winter one child pulls another one round the playground.
pub(super) fn sledge(s: &mut Shape, world: &World, n: u16, t: f32) {
    let Some(b) = world.building(n) else { return };
    let m = mul(&moved(middle(world, b)), &quarter_matrix(b.turn));
    // Round a rectangle with soft corners, inside the lot.
    let way = |u: f32| { let a = u * TAU; let soft = |v: f32| v.signum() * sqrt(v.abs()); [1.28 * soft(cos(a)), 0.145, 0.78 * soft(sin(a)) ] };
    let turn = |u: f32| { let d = sub(way(u + 0.004), way(u - 0.004)); -atan2(d[2], d[0]) };
    let u = fract(t / 21.0);
    s.within(m, |s| {
        let (a, b) = (way(u), way(u - 0.055));
        let step = u * 6.6 * PACE / 0.66;
        s.within(mul(&moved(a), &turned(1, turn(u))), |s| actors::act(s, 1, 93, &Pose { step, time: t, age: Age::Child, ..Pose::STILL }));
        s.within(mul(&moved(b), &turned(1, turn(u - 0.055))), |s| {
            for z in [-0.055, 0.055] {
                s.paint(IRON).of(BRUSHED).tube([-0.13, 0.008, z], [0.10, 0.008, z], 0.006, 0.006, 5).tube([0.10, 0.008, z], [0.155, 0.055, z], 0.006, 0.006, 5);
                for x in [-0.09, 0.06] { s.paint(DARK_WOOD).of(PLANKS).block([x, 0.008, z], [0.016, 0.046, 0.014]); }
            }
            for z in [-0.045, 0.0, 0.045] { s.paint(WOOD).of(PLANKS).block([-0.015, 0.054, z], [0.25, 0.012, 0.036]); }
            s.within(moved([-0.03, 0.0, 0.0]), |s| actors::act(s, 1, 32, &Pose { deed: Deed::Sit(1.0), age: Age::Child, time: t, ..Pose::STILL }));
        });
        s.paint(LEATHER).of(PLAIN).tube(add(b, [0.0, 0.08, 0.0]), add(a, [0.0, 0.13, 0.0]), 0.004, 0.004, 4);
    });
}
