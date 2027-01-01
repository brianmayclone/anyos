//! The island itself with all that lies flat or runs across it: rock, decks,
//! roads, belts, pipes and cables.

use alloc::vec;
use alloc::vec::Vec;

use super::shape::*;
use super::skin::*;
use crate::math::*;
use crate::rules::island::{index, Ground, Top, BURIED, CABLE, PIPE, PYLON, SIDE, STATION, VOLTAGE};
use crate::rules::land::{high, Lie};
use crate::rules::sites::Site;
use crate::rules::World;

pub(crate) mod pylons;
pub use pylons::MAST_HEIGHT;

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
    let rock = |x: i32, y: i32| stone(world, x, y);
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
pub(super) fn fields([x, y]: [i32; 2]) -> impl Iterator<Item = [i32; 2]> {
    (0..TILE * TILE).map(move |i| [x * TILE + i % TILE, y * TILE + i / TILE])
}

/// Turns what is built on level ground at height 0 so that it lies on this
/// field, up and down with its slope.
pub(super) fn lean(world: &World, x: i32, y: i32) -> M4 {
    let [h, gx, gz] = world.plane(x, y);
    let mut m = ONE;
    (m[1], m[9], m[13]) = (gx, gz, h - gx * (x as f32 + 0.5) - gz * (y as f32 + 0.5));
    m
}

/// Direction of the ground at a corner, from the heights around it.
fn upright(world: &World, x: i32, y: i32) -> V3 {
    let h = |x: i32, y: i32| high(world.level(x, y));
    normalize([(h(x - 1, y) - h(x + 1, y)) / 2.0, 1.0, (h(x, y - 1) - h(x, y + 1)) / 2.0])
}

/// The corners of a field in the order of a quad seen from above, and which
/// of `World::corners` each one is.
const ROUND: [([i32; 2], usize); 4] = [([0, 1], 3), ([1, 1], 2), ([1, 0], 1), ([0, 0], 0)];

/// Whether there is grown rock in this field, seen or below a platform.
fn stone(world: &World, x: i32, y: i32) -> bool {
    let f = world.field(x, y);
    matches!(f.ground, Ground::Rock | Ground::Water) || f.posts
}

/// The colour of the grass at a corner.
pub(super) fn turf_paint(world: &World, x: i32, y: i32) -> Paint {
    let g = noise(x as f32 * 0.31, y as f32 * 0.31, world.seed);
    let k = unit(hash2(x, y, 3)) * 0.05;
    let [low, high] = turf(world.site);
    let c = mix3(low, high, smooth(0.35, 0.75, g));
    [c[0] + k, c[1] + k, c[2] + k * 0.6, 0.0]
}

/// Grass where it is gentle, bare rock where it is steep.
fn turf_at(s: &mut Shape, world: &World, [x, y]: [i32; 2], corners: [u8; 4], soil: impl Fn(i32, i32) -> Paint) {
    let level = corners == [corners[0]; 4];
    let f = world.field(x, y);
    let own = f.building > 0;
    let c = ROUND.map(|([a, b], k)| ([(x + a) as f32, high(corners[k]), (y + b) as f32], if own { [0.0, 1.0, 0.0] } else { upright(world, x + a, y + b) }, soil(x + a, y + b)));
    for t in [[0, 1, 2], [0, 2, 3]] {
        let flat = normalize(cross(sub(c[t[1]].0, c[t[0]].0), sub(c[t[2]].0, c[t[0]].0)));
        // 1 on the level, less than 0.8 where more than a step is climbed.
        let bare = 1.0 - smooth(0.62, 0.86, flat[1]);
        for i in t {
            let (p, n, paint) = c[i];
            if bare > 0.5 {
                let k = unit(hash2(p[0] as i32, p[2] as i32, 6)) * 0.08;
                // Along the wall, or the picture is drawn out.
                let uv = if flat[0].abs() > flat[2].abs() { [p[2], p[1] + p[0] * 0.4] } else { [p[0], p[1] + p[2] * 0.4] };
                s.paint(mix_paint(scale4(paint, 0.62), [0.23 + k, 0.215 + k, 0.20 + k, 0.0], 0.35 + bare * 0.35)).of(ROCK);
                s.corner(p, normalize(add(scale(n, 2.0), flat)), uv.map(|v| v / SIZES[12]), if flat[0].abs() > flat[2].abs() { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] });
            } else {
                s.paint(mix_paint(paint, [0.30, 0.28, 0.24, 0.0], bare)).of(GRASS);
                s.corner(p, if level && own { [0.0, 1.0, 0.0] } else { n }, [p[0] / SIZES[11], -p[2] / SIZES[11]], [1.0, 0.0, 0.0]);
            }
        }
    }
}
fn scale4(a: Paint, k: f32) -> Paint {
    [a[0] * k, a[1] * k, a[2] * k, a[3]]
}
fn mix_paint(a: Paint, b: Paint, k: f32) -> Paint {
    core::array::from_fn(|i| mix(a[i], b[i], k))
}

/// A platform: planks on a frame, in orbit riveted plates.
fn deck(s: &mut Shape, world: &World, x: i32, y: i32) {
    let (fx, fz) = (x as f32, y as f32);
    let f = world.field(x, y);
    let plates = world.site == Site::Orbit;
    if plates {
        // Nothing here may burn.
        let c = 0.40 + unit(hash2(x, y, 8)) * 0.07;
        s.paint([c, c, c * 0.97, 0.6]).of(PLATE).quad([[fx + 0.01, 0.0, fz + 0.99], [fx + 0.99, 0.0, fz + 0.99], [fx + 0.99, 0.0, fz + 0.01], [fx + 0.01, 0.0, fz + 0.01]]);
        if (x + y * 3) % 7 == 0 && f.building == 0 && f.top == Top::Free {
            s.paint([0.72, 0.58, 0.20, 0.2]).of(PLAIN).quad([[fx + 0.1, 0.004, fz + 0.52], [fx + 0.9, 0.004, fz + 0.52], [fx + 0.9, 0.004, fz + 0.48], [fx + 0.1, 0.004, fz + 0.48]]);
        }
    }
    for i in if plates { 0..0 } else { 0..4 } {
        let k = unit(hash2(x * 4 + i, y, 8)) * 0.10;
        s.paint([0.38 + k, 0.25 + k * 0.7, 0.15 + k * 0.4, 0.0]);
        let a = fz + i as f32 * 0.25;
        s.quad([[fx, 0.0, a + 0.235], [fx + 1.0, 0.0, a + 0.235], [fx + 1.0, 0.0, a], [fx, 0.0, a]]);
    }
    s.paint(IRON).quad([[fx, -0.03, fz + 1.0], [fx + 1.0, -0.03, fz + 1.0], [fx + 1.0, -0.03, fz], [fx, -0.03, fz]]);
    s.paint(IRON).block([fx + 0.5, -0.28, fz + 0.5], [1.0, 0.12, 0.1]).block([fx + 0.5, -0.28, fz + 0.5], [0.1, 0.12, 1.0]);
    s.quad([[fx, -0.16, fz], [fx + 1.0, -0.16, fz], [fx + 1.0, -0.16, fz + 1.0], [fx, -0.16, fz + 1.0]]);
    if f.posts {
        // Riveted posts down to the rock, with a brace where they are long.
        let foot = world.soil(x, y).map(|l| high(l) - high(f.level));
        for (([a, b], k), side) in ROUND.into_iter().zip([1.0f32, -1.0, 1.0, -1.0]) {
            let low = foot[k];
            if low > -0.2 || (x + a + y + b) % 2 != 0 {
                continue;
            }
            let p = [fx + a as f32, low - 0.1, fz + b as f32];
            s.paint(IRON).block(p, [0.09, -low, 0.09]).paint(STONE).taper([p[0], low - 0.15, p[2]], [0.26, 0.24, 0.26], 0.8);
            if low < -0.7 {
                s.paint(BRASS).tube([p[0], low * 0.45, p[2]], [p[0] + side * 0.38, -0.2, p[2]], 0.022, 0.022, 5);
            }
        }
    }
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
        // Below a pit there is still rock left.
        [x as f32 + k(1), high(world.level(x, y)).min(0.0) - deep[i], y as f32 + k(2)]
    };
    let soil = |x: i32, y: i32| turf_paint(world, x, y);
    for [x, y] in fields(tile) {
        let (fx, fz) = (x as f32, y as f32);
        let f = world.field(x, y);
        if f.ground == Ground::Sky {
            continue;
        }
        let own = world.corners(x, y);
        if f.ground == Ground::Water {
            s.within(moved([0.0, high(f.level), 0.0]), |s| stream(s, world, x, y));
            banks(s, world, [x, y], &soil);
        }
        if f.ground == Ground::Deck {
            s.within(moved([0.0, high(f.level), 0.0]), |s| deck(s, world, x, y));
        }
        if stone(world, x, y) {
            if f.ground != Ground::Water {
                turf_at(s, world, [x, y], if f.posts { world.soil(x, y) } else { own }, soil);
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
        // Clockwise ends of each side, and where they are in the corners.
        for (side, a, b, ka, kb) in [(0u8, [1, 1], [1, 0], 2, 1), (1, [0, 1], [1, 1], 3, 2), (2, [0, 0], [0, 1], 0, 3), (3, [1, 0], [0, 0], 1, 0)] {
            let [nx, ny] = World::neighbour(x, y, side);
            let next = world.field(nx, ny);
            let at = |c: [i32; 2], h: f32| [fx + c[0] as f32, h, fz + c[1] as f32];
            let out = [nx as f32 - fx, 0.0, ny as f32 - fz];
            let run = if nx == x { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] };
            let ends = if f.posts { world.soil(x, y) } else { own };
            let (ha, hb) = (high(ends[ka]), high(ends[kb]));
            if f.ground == Ground::Deck {
                let h = high(f.level);
                if next.ground != Ground::Deck || next.level != f.level {
                    s.paint(BRASS).quad([at(a, h - 0.16), at(b, h - 0.16), at(b, h), at(a, h)]);
                }
            }
            if !stone(world, x, y) {
                continue;
            }
            if stone(world, nx, ny) {
                // A step down to the neighbour is a wall.
                let theirs = if next.posts { world.soil(nx, ny) } else { world.corners(nx, ny) };
                // The same ends, as the neighbour counts them.
                let [ta, tb] = [[3, 0], [0, 1], [1, 2], [2, 3]].map(|k: [usize; 2]| k)[side as usize].map(|k| high(theirs[k]));
                if (ha > ta || hb > tb) && f.ground != Ground::Water {
                    let (ta, tb) = (ta.min(ha), tb.min(hb));
                    let walled = f.building > 0;
                    let k = unit(hash2(x + side as i32 * 99, y, 6)) * 0.08;
                    if walled { s.paint(STONE).of(ASHLAR) } else { s.paint([0.27 + k, 0.25 + k, 0.23 + k, 0.0]).of(ROCK) };
                    let size = SIZES[if walled { ASHLAR } else { ROCK } as usize];
                    let q = [at(a, ta), at(b, tb), at(b, hb), at(a, ha)];
                    for i in [0, 1, 2, 0, 2, 3] {
                        s.corner(q[i], out, [(q[i][0] + q[i][2]) / size, q[i][1] / size], run);
                    }
                    if walled {
                        // A ledge of cut stone around the base.
                        let mid = [fx + 0.5 + out[0] * 0.5, ha.min(hb) - 0.05, fz + 0.5 + out[2] * 0.5];
                        s.paint([0.50, 0.49, 0.46, 0.0]).of(ASHLAR).block(mid, [0.06 + out[2].abs() * 0.96, 0.07, 0.06 + out[0].abs() * 0.96]);
                    }
                }
                continue;
            }
            // Turf above, rock below.
            let (la, lb) = (low(x + a[0], y + a[1]), low(x + b[0], y + b[1]));
            let k = unit(hash2(x + side as i32 * 99, y, 6)) * 0.08;
            let (ma, mb) = (at(a, ha - 0.16), at(b, hb - 0.16));
            s.paint([0.30, 0.29, 0.17, 0.0]).of(GRASS).quad([ma, mb, at(b, hb), at(a, ha)]);
            // What was filled in is held by a wall, straight down to its foot.
            let (la, lb) = if f.made { (at(a, la[1]), at(b, lb[1])) } else { (la, lb) };
            let size = if f.made { s.paint([0.50 + k, 0.48 + k, 0.44 + k, 0.0]).of(ASHLAR); SIZES[9] } else { s.paint([0.44 + k, 0.40 + k, 0.36 + k, 0.0]).of(ROCK); SIZES[12] };
            for i in [0, 1, 2, 0, 2, 3] {
                let p = [la, lb, mb, ma][i];
                s.corner(p, if f.made { out } else { [out[0], -0.35, out[2]] }, [(p[0] + p[2]) / size, p[1] / size], run);
            }
            if f.made {
                buttress(s, [fx + 0.5 + out[0] * 0.5, ha.min(hb) - 0.16, fz + 0.5 + out[2] * 0.5], out, (x + y) % 3 == 0, la[1].max(lb[1]));
            }
        }
        if f.ground == Ground::Rock && f.building == 0 && f.top == Top::Free && f.above == 0 && !world.overbuilt(x, y) {
            let h = hash2(x, y, world.seed);
            let lie = world.lie(x, y);
            if lie == Lie::Cliff {
                // Only stones hold there.
                if h % 5 == 0 {
                    let p = [fx + 0.5, world.height_at(fx + 0.5, fz + 0.5) - 0.02, fz + 0.5];
                    s.paint([0.38, 0.35, 0.32, 0.0]).of(ROCK).ball(p, [0.16, 0.13, 0.15], 6);
                }
                continue;
            }
            let m = lean(world, x, y);
            s.within(m, |s| grown(s, world, [x, y], h, soil(x, y), how, lie));
        }
    }
    shape
}

/// The ledge of a wall at the rim, and now and then a pillar below it.
fn buttress(s: &mut Shape, [x, y, z]: V3, out: V3, pillar: bool, foot: f32) {
    let (w, d) = (0.08 + out[2].abs() * 0.92, 0.08 + out[0].abs() * 0.92);
    s.paint([0.56, 0.54, 0.50, 0.0]).of(ASHLAR).block([x, y - 0.02, z], [w, 0.08, d]);
    if pillar {
        s.taper([x, foot, z], [0.20 + out[0].abs() * 0.10, (y - foot).max(0.1), 0.20 + out[2].abs() * 0.10], 0.72);
        s.paint(BRASS).block([x, y - 0.14, z], [0.24, 0.05, 0.24]);
    }
}

/// What grows and lies on a free field.
fn grown(s: &mut Shape, world: &World, [x, y]: [i32; 2], h: u32, soil: Paint, how: Detail, lie: Lie) {
    let (fx, fz) = (x as f32, y as f32);
    let at = [fx + 0.2 + unit(h) * 0.6, 0.0, fz + 0.2 + unit(hash(h)) * 0.6];
    if how.fine && !s.far() {
        tufts(s, [fx, 0.0, fz], h, soil);
    }
    if remains(s, world.site, at, h) {
        return;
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
        // Slopes nobody builds on are wooded.
        8..=11 if lie != Lie::Flat && !matches!(world.site, Site::Glass | Site::Storm | Site::Launch) => tree(s, at, h),
        7 => {
            // A forgotten gear.
            s.within(mul(&moved([at[0], 0.03, at[2]]), &turned(0, PI / 2.0 - 0.25)), |s| { s.paint([0.45, 0.27, 0.17, 0.3]).gear(0.16, 0.05, 8); });
        }
        _ => {}
    }
}

/// Colours of the ground, for every isle its own.
fn turf(site: Site) -> [V3; 2] {
    match site {
        Site::Home => [[0.24, 0.27, 0.17], [0.36, 0.33, 0.26]],
        Site::Spring => [[0.17, 0.27, 0.14], [0.27, 0.34, 0.18]],
        Site::Glass => [[0.50, 0.46, 0.38], [0.62, 0.58, 0.49]],
        Site::Storm => [[0.20, 0.21, 0.22], [0.31, 0.29, 0.27]],
        Site::Growth => [[0.13, 0.26, 0.16], [0.24, 0.30, 0.14]],
        Site::Archive => [[0.21, 0.25, 0.23], [0.29, 0.30, 0.28]],
        Site::Launch => [[0.36, 0.31, 0.24], [0.44, 0.38, 0.29]],
        Site::Orbit => [[0.3; 3]; 2],
        Site::Wreck => [[0.25, 0.20, 0.16], [0.37, 0.27, 0.20]],
    }
}

/// What grows or lies about only on this isle.
fn remains(s: &mut Shape, site: Site, at: V3, h: u32) -> bool {
    let pick = h % 23;
    match site {
        Site::Glass if pick < 5 => {
            // Quartz grows out of the sand.
            for k in 0..3 {
                let (a, r) = (k as f32 * 2.1 + unit(h), 0.07 + unit(hash(h ^ k)) * 0.09);
                s.paint([0.78, 0.84, 0.86, 0.45]).of(PLAIN).tube(at, [at[0] + cos(a) * r, 0.14 + r * 1.6, at[2] + sin(a) * r], 0.045, 0.0, 5);
            }
        }
        Site::Wreck if pick < 4 => {
            // Plates and beams that broke off.
            let a = unit(h) * TAU;
            s.within(mul(&moved([at[0], at[1] - 0.02, at[2]]), &mul(&turned(1, a), &turned(2, 0.25 + 0.5 * unit(hash(h))))), |s| {
                s.paint([0.42, 0.24, 0.16, 0.35]).of(HULL).block([0.0; 3], [0.34, 0.025, 0.22]).paint(IRON).block([0.0, 0.02, 0.06], [0.42, 0.03, 0.03]);
            });
        }
        Site::Storm if (4..7).contains(&pick) => {
            // Needles of dark stone.
            let tall = 0.25 + unit(hash(h)) * 0.6;
            s.paint([0.17, 0.17, 0.19, 0.0]).of(ROCK).tube(at, [at[0] + 0.12, tall, at[2] + 0.05], 0.14, 0.03, 5);
        }
        Site::Growth if (8..13).contains(&pick) => {
            // Large leaves around a stalk that glows at night.
            s.paint([0.16, 0.34, 0.20, 0.0]).of(PLAIN);
            for k in 0..5 {
                let a = k as f32 * TAU / 5.0 + unit(h);
                let tip = [at[0] + cos(a) * 0.24, 0.12, at[2] + sin(a) * 0.24];
                s.tube(at, [mix(at[0], tip[0], 0.6), 0.20, mix(at[2], tip[2], 0.6)], 0.02, 0.045, 4).tube([mix(at[0], tip[0], 0.6), 0.20, mix(at[2], tip[2], 0.6)], tip, 0.045, 0.0, 4);
            }
            if pick == 8 {
                s.paint([0.45, 0.95, 0.75, 2.5]).ball([at[0], 0.32, at[2]], [0.05, 0.07, 0.05], 6).paint([0.2, 0.36, 0.2, 0.0]).post(at, 0.28, 0.014, 4);
            }
        }
        Site::Archive if pick < 3 => {
            // Cabinets of the old computer, overgrown.
            s.within(mul(&moved(at), &mul(&turned(1, unit(h) * TAU), &turned(2, (unit(hash(h)) - 0.5) * 0.4))), |s| {
                s.paint([0.17, 0.20, 0.20, 0.4]).of(PLAIN).block([0.0, -0.05, 0.0], [0.26, 0.30 + unit(hash(h ^ 9)) * 0.35, 0.2]);
                s.paint([0.10, 0.35, 0.20, 1.2]).block([0.0, 0.1, 0.10], [0.16, 0.03, 0.02]);
            });
        }
        Site::Launch if pick < 2 => {
            s.paint([0.40, 0.39, 0.37, 0.0]).of(ASHLAR).block([at[0], 0.0, at[2]], [0.5, 0.035, 0.4]);
        }
        // No trees in the dust and none in the storm.
        Site::Glass | Site::Storm | Site::Launch if pick == 6 => {}
        _ => return false,
    }
    true
}

/// How deep the stream lies below the grass.
pub const STREAM: f32 = -0.13;

/// Water between its banks, and where it falls over the edge.
fn stream(s: &mut Shape, world: &World, x: i32, y: i32) {
    let (fx, fz) = (x as f32, y as f32);
    let dry = world.runs_dry(index(x, y));
    if dry {
        super::springs::bed(s, x, y, STREAM);
    } else {
        s.paint([0.035, 0.150, 0.165, 0.52]).of(PLAIN).quad([[fx, STREAM, fz + 1.0], [fx + 1.0, STREAM, fz + 1.0], [fx + 1.0, STREAM, fz], [fx, STREAM, fz]]);
    }
    for side in 0..4u8 {
        let [nx, ny] = World::neighbour(x, y, side);
        let ground = world.field(nx, ny).ground;
        let drop = high(world.field(x, y).level) - high(world.field(nx, ny).level);
        if ground == Ground::Water && drop <= 0.0 {
            continue;
        }
        let [a, b] = [(nx - x) as f32, (ny - y) as f32];
        if ground == Ground::Water {
            // Down to the next stretch, white where it lands.
            let at = |out: f32, h: f32, along: f32| [fx + 0.5 + a * out + b.abs() * along, h, fz + 0.5 + b * out + a.abs() * along];
            let turn = if a - b > 0.0 { 1.0 } else { -1.0 };
            let foot = STREAM - drop;
            if !dry {
                for (o, h, c) in [((0.46, 0.58), (STREAM + 0.004, STREAM - drop * 0.25), 0.42), ((0.58, 0.64), (STREAM - drop * 0.25, foot), 0.58), ((0.64, 0.92), (foot + 0.010, foot + 0.004), 0.70)] {
                    s.paint([c * 0.86, c, c, 0.25]).of(PLAIN).quad([at(o.1, h.1, 0.5 * turn), at(o.1, h.1, -0.5 * turn), at(o.0, h.0, -0.5 * turn), at(o.0, h.0, 0.5 * turn)]);
                }
            }
            // The rock behind it.
            s.paint([0.26, 0.25, 0.23, 0.0]).of(ROCK).quad([at(0.5, foot, 0.5 * turn), at(0.5, foot, -0.5 * turn), at(0.5, STREAM, -0.5 * turn), at(0.5, STREAM, 0.5 * turn)]);
            for k in 0..3 {
                let h = hash2(x * 3 + k, y * 7 + i32::from(side), 22);
                let r = 0.07 + unit(h) * 0.06;
                let p = at(0.60, foot - 0.02, k as f32 / 3.0 - 0.33);
                s.paint([0.30, 0.29, 0.27, 0.0]).of(ROUGH).ball(p, [r; 3], 6);
            }
            continue;
        }
        if ground == Ground::Sky {
            if dry {
                continue;
            }
            // It bends over the edge and gets thin.
            let at = |out: f32, h: f32, along: f32| [fx + 0.5 + a * out + b.abs() * along, h, fz + 0.5 + b * out + a.abs() * along];
            let turn = if a - b > 0.0 { 1.0 } else { -1.0 };
            for (k, (o, h, c)) in [((0.5, 0.62), (STREAM, -0.35), 0.40), ((0.62, 0.70), (-0.35, -2.2), 0.55), ((0.70, 0.76), (-2.2, -5.5), 0.62)].into_iter().enumerate() {
                let w = 0.5 - k as f32 * 0.05;
                s.paint([c * 0.86, c, c, 0.25]).of(PLAIN);
                let q = [at(o.1, h.1, w * 0.92 * turn), at(o.1, h.1, -w * 0.92 * turn), at(o.0, h.0, -w * turn), at(o.0, h.0, w * turn)];
                s.quad(q).quad([q[3], q[2], q[1], q[0]]);
            }
            continue;
        }
        // Stones along the bank, no two alike.
        for k in 0..3 {
            let h = hash2(x * 3 + k, y * 7 + i32::from(side), 21);
            let (along, r) = (k as f32 / 3.0 - 0.33, 0.10 + unit(h) * 0.08);
            let c = 0.30 + unit(hash(h)) * 0.14;
            s.paint([c, c * 0.97, c * 0.90, 0.0]).of(ROUGH).ball([fx + 0.5 + a * 0.47 + b.abs() * along, STREAM + 0.05, fz + 0.5 + b * 0.47 + a.abs() * along], [r + 0.06 * b.abs(), r, r + 0.06 * a.abs()], 6);
        }
        let earth = |along: f32, h: f32| [fx + 0.5 + a * 0.5 + b.abs() * along, h, fz + 0.5 + b * 0.5 + a.abs() * along];
        let turn = if a - b > 0.0 { 1.0 } else { -1.0 };
        s.paint([0.20, 0.16, 0.11, 0.0]).of(ROUGH).quad([earth(-0.5 * turn, STREAM), earth(0.5 * turn, STREAM), earth(0.5 * turn, 0.0), earth(-0.5 * turn, 0.0)]);
    }
}

/// Grass rounds off the corners, so that no shore runs in steps.
fn banks(s: &mut Shape, world: &World, [x, y]: [i32; 2], soil: impl Fn(i32, i32) -> Paint) {
    let dry = |a: i32, b: i32| !matches!(world.field(a, b).ground, Ground::Water | Ground::Sky);
    let ground = world.soil(x, y).map(high);
    let water = high(world.field(x, y).level) + STREAM;
    for (k, [a, b]) in [[0, 0], [1, 0], [1, 1], [0, 1]].into_iter().enumerate() {
        let [ox, oy] = [a * 2 - 1, b * 2 - 1];
        if !(dry(x + ox, y) && dry(x, y + oy) && dry(x + ox, y + oy)) {
            continue;
        }
        let far = 0.50 + unit(hash2(x + a, y + b, 27)) * 0.22;
        let (px, pz) = ((x + a) as f32, (y + b) as f32);
        let before = ground[[1, 0, 3, 2][k]];
        let beside = ground[[3, 2, 1, 0][k]];
        let p = [px, ground[k], pz];
        let along = [px - ox as f32 * far, mix(ground[k], before, far), pz];
        let across = [px, mix(ground[k], beside, far), pz - oy as f32 * far];
        // Bulges out a little, a straight line would show.
        let bulge = [px - ox as f32 * far * 0.62, water.max(ground[k].min(before).min(beside)), pz - oy as f32 * far * 0.62];
        let mut line = [along, bulge, across];
        if (ox > 0) == (oy > 0) {
            line.reverse();
        }
        s.paint(soil(x + a, y + b)).of(GRASS);
        for i in 0..2 {
            for q in [p, line[i], line[i + 1]] {
                s.corner(q, [0.0, 1.0, 0.0], [q[0] / SIZES[11], -q[2] / SIZES[11]], [1.0, 0.0, 0.0]);
            }
            let low = |q: V3| [q[0], water - 0.02, q[2]];
            s.paint([0.20, 0.16, 0.11, 0.0]).of(ROUGH).quad([low(line[i]), low(line[i + 1]), line[i + 1], line[i]]).paint(soil(x + a, y + b)).of(GRASS);
        }
    }
}

/// The machine that carries it all looks out below.
pub fn keel(site: Site, how: Detail) -> Shape {
    let mut s = Shape::new(how);
    let mid = SIDE as f32 / 2.0 + 0.5;
    if site == Site::Orbit {
        station(&mut s, mid - 0.5);
        return s;
    }
    s.within(moved([mid, 0.0, mid]), |s| {
        s.paint(IRON).tube([0.0, -7.0, 0.0], [0.0, -13.5, 0.0], 2.6, 1.5, 14);
        s.paint(BRASS).ring([0.0, -9.5, 0.0], 2.4, 0.22, 20).ring([0.0, -11.8, 0.0], 2.0, 0.18, 20).ring([0.0, -13.5, 0.0], 1.6, 0.2, 20);
        s.paint([0.35, 0.92, 0.85, 1.75]).cap([0.0, -13.6, 0.0], [1.2, 1.9, 1.2], 10, 3, -1.0, 0.0);
    });
    s
}

/// Below the plates of the station: its hub, tanks and wings of glass.
fn station(s: &mut Shape, mid: f32) {
    s.within(moved([mid, 0.0, mid]), |s| {
        s.paint([0.66, 0.65, 0.60, 0.45]).tube([0.0, -0.3, 0.0], [0.0, -5.0, 0.0], 2.2, 2.2, 18).tube([0.0, -5.0, 0.0], [0.0, -6.4, 0.0], 2.2, 1.0, 18);
        s.paint(BRASS).ring([0.0, -1.2, 0.0], 2.25, 0.14, 24).ring([0.0, -4.6, 0.0], 2.25, 0.14, 24);
        s.paint([0.35, 0.92, 0.85, 1.75]).ball([0.0, -6.6, 0.0], [0.9, 1.1, 0.9], 12);
        for k in 0..4 {
            s.within(turned(1, k as f32 * PI / 2.0 + 0.4), |s| {
                s.paint(COPPER).ball([3.1, -2.8, 0.0], [0.9, 1.3, 0.9], 12);
                s.paint(IRON).tube([2.0, -3.6, 0.0], [15.0, -3.6, 0.0], 0.12, 0.09, 6);
                for n in 0..5 {
                    let x = 5.6 + n as f32 * 1.9;
                    for z in [-1.35, 1.35] {
                        s.paint([0.06, 0.12, 0.26, 0.8]).block([x, -3.64, z], [1.7, 0.05, 2.2]);
                        s.paint(BRASS).block([x, -3.66, z], [1.78, 0.03, 0.07]);
                    }
                }
            });
        }
    });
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
            b.kind.joins(line == CABLE)
        })
}

/// A flush brass inspection cover and copper strips trace the buried pipe.
/// A break exposes the pipe between two striped trestles and red lamps.
fn steam_road(s: &mut Shape, world: &World, x: i32, y: i32) {
    let closed = world.road_closed(x, y);
    let crossing = world.field(x, y).top.rail();
    let c = [x as f32 + 0.5, 0.0, y as f32 + 0.5];
    s.within(moved(c), |s| {
        for side in 0..4 {
            let [a, b] = World::neighbour(x, y, side);
            if !joins(world, a, b, PIPE) { continue; }
            let [dx, dz] = World::neighbour(0, 0, side).map(|d| d as f32);
            s.paint(COPPER).block([0.25 * dx, 0.034, 0.25 * dz],
                [0.055 + dx.abs() * 0.45, 0.006, 0.055 + dz.abs() * 0.45]);
        }
        if !closed {
            s.paint(BRASS).post([0.0, 0.035, 0.0], 0.012, 0.14, 8);
            s.paint(IRON).post([0.0, 0.047, 0.0], 0.006, 0.10, 8);
            for z in [-0.05, 0.0, 0.05] {
                s.paint(BRASS).block([0.0, 0.053, z], [0.12, 0.006, 0.015]);
            }
            return;
        }
        if !crossing {
            s.paint(COAL).block([0.0, 0.04, 0.0], [0.56, 0.02, 0.56]);
            for d in [-1.0, 1.0] {
                s.paint(COPPER).tube([0.26 * d, 0.11, 0.0], [0.08 * d, 0.11, 0.0], 0.08, 0.08, 8);
                s.paint(BRASS).tube([0.12 * d, 0.11, 0.0], [0.08 * d, 0.11, 0.0], 0.10, 0.10, 8);
            }
        }
        for z in [-0.40, 0.40] {
            for x in [-0.36, 0.36] {
                s.paint(DARK_WOOD).block([x, 0.03, z], [0.075, 0.42, 0.075]);
                s.paint(BRASS).post([x, 0.45, z], 0.05, 0.065, 6);
                s.paint([1.0, 0.08, 0.02, 1.9]).ball([x, 0.52, z], [0.065; 3], 6);
            }
            if crossing { continue; }
            s.paint([0.97, 0.61, 0.04, 0.25]).block([0.0, 0.23, z], [0.90, 0.16, 0.06]);
            for k in -2..=2 {
                let x = k as f32 * 0.18;
                s.paint(COAL).block([x, 0.23, z], [0.08, 0.165, 0.065]);
            }
        }
    });
}

/// Roads, belts, pipes and cables of one tile.
pub fn lines(world: &World, tile: [i32; 2], how: Detail) -> Shape {
    let mut shape = Shape::new(how);
    let s = &mut shape;
    for at in fields(tile) {
        let f = world.field(at[0], at[1]);
        if f.top != Top::Free || f.above != 0 {
            s.within(lean(world, at[0], at[1]), |s| lines_at(s, world, at, how));
        }
        if f.above & PYLON != 0 {
            pylons::spans(s, world, at[0], at[1]);
        }
    }
    super::links::draw(s, world, tile);
    shape
}

/// All that runs across one field, as if it lay at height 0.
fn lines_at(s: &mut Shape, world: &World, [x, y]: [i32; 2], how: Detail) {
    let f = world.field(x, y);
    let (cx, cz) = (x as f32 + 0.5, y as f32 + 0.5);
    let [_, gx, gz] = world.plane(x, y);
    if f.ground == Ground::Water && f.top != Top::Free {
        // A bridge of beams.
        s.paint(DARK_WOOD).block([cx, -0.07, cz], [1.02, 0.07, 1.02]).block([cx - 0.47, 0.0, cz], [0.06, 0.07, 1.0]).block([cx + 0.47, 0.0, cz], [0.06, 0.07, 1.0]);
    }
    match f.top {
        Top::Free | Top::Rail => {}
        Top::Road | Top::Crossing => {
            let (fx, fz) = (x as f32, y as f32);
            if f.paved {
                // Rolled flat and dark, with bits of metal in it.
                let c = 0.21 + unit(hash2(x, y, 31)) * 0.02;
                s.paint([c, c * 0.97, c * 0.93, 0.25]).of(ROUGH);
            } else {
                s.paint(if how.fine { [0.42, 0.42, 0.42, 0.0] } else { [0.17, 0.155, 0.145, 0.0] }).of(COBBLE);
            }
            for (px, pz) in [(fx, fz + 1.0), (fx + 1.0, fz + 1.0), (fx + 1.0, fz), (fx, fz + 1.0), (fx + 1.0, fz), (fx, fz)] {
                s.corner([px, 0.02, pz], [-gx, 1.0, -gz], [px / SIZES[13], -pz / SIZES[13]], [1.0, 0.0, 0.0]);
            }
            if !how.fine && !f.paved {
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
                if (g.top.road() && world.joins(x, y, side)) || g.building != 0 || world.departs(x, y, side) {
                    continue;
                }
                let [a, b] = World::neighbour(0, 0, side).map(|v| v as f32);
                for k in 0..3 {
                    let (along, tone) = (k as f32 / 3.0 - 0.333, unit(hash2(x * 3 + k, y * 5 + i32::from(side), 12)) * 0.08);
                    s.paint([0.46 + tone, 0.45 + tone, 0.43 + tone, 0.0]).of(ASHLAR);
                    s.block([cx + a * 0.47 + b.abs() * along, 0.0, cz + b * 0.47 + a.abs() * along], [0.055 + b.abs() * 0.27, 0.045, 0.055 + a.abs() * 0.27]);
                }
            }
            if f.above & BURIED != 0 {
                steam_road(s, world, x, y);
            }
            if hash2(x, y, 77) % 9 == 0 && f.above == 0 {
                let open = (0..4).find(|&n| { let [a, b] = World::neighbour(x, y, n); let g = world.field(a, b); g.top == Top::Free && g.building == 0 && g.ground != Ground::Sky && !world.departs(x, y, n) });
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
    if f.above & (PYLON | STATION) != 0 {
        pylons::field(s, world, x, y);
    }
    for (line, h) in [(PIPE, PIPE_HEIGHT), (CABLE, CABLE_HEIGHT)] {
        if f.above & line == 0 || (line == PIPE && f.above & BURIED != 0) {
            continue;
        }
        let pipe = line == PIPE;
        let c = if pipe { [cx, h, cz] } else { [cx + 0.3, h, cz + 0.3] };
        let links = [0u8, 1, 2, 3].map(|side| {
            let [a, b] = World::neighbour(x, y, side);
            if pipe { return joins(world, a, b, PIPE); }
            let other = world.field(a, b);
            if other.above & CABLE != 0 {
                crate::rules::energy::connected(f.above, other.above)
            } else {
                f.above & (VOLTAGE | STATION) == 0 && joins(world, a, b, CABLE)
            }
        });
        let straight = links == [true, false, true, false] || links == [false, true, false, true];
        for (side, linked) in links.into_iter().enumerate() {
            if !linked {
                continue;
            }
            let [a, b] = World::neighbour(0, 0, side as u8);
            let to = [c[0] + a as f32 * 0.5, h - if pipe { 0.0 } else { 0.06 }, c[2] + b as f32 * 0.5];
            if pipe {
                if world.field(x + a, y + b).above & BURIED != 0 {
                    s.paint(COPPER).post([to[0], 0.0, to[2]], h, 0.075, 8);
                    s.paint(BRASS).post([to[0], 0.06, to[2]], 0.08, 0.105, 8);
                }
                s.paint(COPPER).tube(c, to, 0.075, 0.075, 8);
                s.paint(BRASS).tube([to[0] - a as f32 * 0.05, h, to[2] - b as f32 * 0.05], to, 0.1, 0.1, 8);
            } else {
                s.paint(COAL).tube(c, to, 0.018, 0.018, 4);
            }
            // Up a wall to where the neighbour begins.
            let edge = |x: i32, y: i32, a: f32, b: f32| { let [m, gx, gz] = world.plane(x, y); m + gx * a + gz * b };
            let [nx, ny] = World::neighbour(x, y, side as u8);
            let (a, b) = (a as f32 * 0.5, b as f32 * 0.5);
            let up = edge(nx, ny, -a, -b) - edge(x, y, a, b);
            if up > 0.02 {
                let r = if pipe { 0.075 } else { 0.018 };
                s.paint(if pipe { COPPER } else { COAL }).tube(to, [to[0], to[1] + up, to[2]], r, r, if pipe { 8 } else { 4 });
                if pipe {
                    s.paint(BRASS).ball(to, [0.1; 3], 8).ball([to[0], to[1] + up, to[2]], [0.1; 3], 8);
                }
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
        } else if f.above & (PYLON | STATION) != 0 {
            s.paint(COPPER).tube(c, [cx, h, cz], 0.03, 0.03, 5);
        } else if !straight || (x + y) % 3 == 0 {
            s.paint(DARK_WOOD).post([c[0], 0.0, c[2]], h - 0.05, 0.03, 5);
            s.paint(PLASTER).ball([c[0], h, c[2]], [0.045, 0.06, 0.045], 6);
        }
    }
}
