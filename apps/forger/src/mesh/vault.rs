//! Walls of cut stone, arches, beams, slabs and cloth in the hall.

use super::castle::{cube, quad};
use super::masonry::sheet;
use super::study::bar;
use super::vegetation::{hash, unit};
use super::{push_vertex, textures, Vec};
use crate::block::{self, *};
use crate::land::castle::{CROSS, GATE, HALF, WINDOWS};
use crate::math::*;

const TAU: f32 = core::f32::consts::TAU;
const UP: [V3; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
const GOLD: block::Id = textures::STRAW;
const BLUE_CLOTH: block::Id = WOOLS + BLUE;
const RED_CLOTH: block::Id = textures::RED;
/// Heights of the courses, a border at every whole metre for the windows.
const COURSES: [f32; 25] = [0.0, 0.46, 1.0, 1.38, 1.7, 2.0, 2.44, 3.0, 3.31, 3.64, 4.0, 4.52, 5.0, 5.36, 5.69, 6.0, 6.45, 7.0, 7.33, 7.66, 8.0, 8.5, 9.0, 9.45, 10.0];
/// Where the arches stand, and what bears them.
const ARCHES: [f32; 4] = [-6.0, -2.0, 2.0, 6.0];
const SPRING: f32 = 4.35;
/// Dull old cloth, see FS_TERRAIN.
pub(super) const FADED: f32 = -0.03;

pub(super) fn build(out: &mut Vec<f32>, foot: V3) {
    walls(out, foot);
    slabs(out, foot);
    for (n, x) in ARCHES.into_iter().enumerate() {
        arch(out, foot, x, n as i32);
    }
    roof(out, foot);
    // Long cloths with a sunflower on the short walls and beside the way in.
    for (at, right, look, cloth) in [
        ([-7.4f32, 6.2f32, -3.6f32], [0.0f32, 0.0, -1.0], [1.0f32, 0.0, 0.0], BLUE_CLOTH),
        ([7.4, 6.2, -5.1], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], BLUE_CLOTH),
        ([0.0, 6.2, 0.4], [-1.0, 0.0, 0.0], [0.0, 0.0, -1.0], RED_CLOTH),
        ([-4.0, 6.2, 0.4], [-1.0, 0.0, 0.0], [0.0, 0.0, -1.0], RED_CLOTH),
    ] {
        banner(out, add(foot, at), right, look, cloth);
    }
    carpet(out, add(foot, [0.0, 0.032, -2.75]));
}

/// Light gets less in corners and near the floor.
fn shade(u: f32, long: f32, up: f32) -> f32 {
    let soft = |x: f32| { let x = x.clamp(0.0, 1.0); x * (2.0 - x) };
    (0.55 + 0.45 * soft(u.min(long - u) / 1.5)) * (0.72 + 0.28 * soft(up / 1.1))
}

/// A wall of cut stones: corner, direction, where it looks, length, borders of
/// the courses, and openings as left, right, low and high.
#[allow(clippy::too_many_arguments)]
pub(super) fn ashlar(out: &mut Vec<f32>, corner: V3, right: V3, look: V3, long: f32, courses: &[f32], seed: i32, holes: &[[f32; 4]]) {
    for (row, pair) in courses.windows(2).enumerate() {
        let (low, high) = (pair[0], pair[1]);
        let mut from = -0.7 * unit(hash(row as i32, seed, 90), 0);
        let mut n = 0;
        while from < long {
            let own = hash(n, row as i32 * 31 + seed, 91);
            let to = from + 0.42 + 0.58 * unit(own, 0);
            // Nobody sets a stone that is too narrow at the end.
            let to = if long - to < 0.2 { long } else { to };
            let mut parts = alloc::vec![[from.max(0.0), to.min(long)]];
            for hole in holes.iter().filter(|h| h[2] < high - 0.01 && h[3] > low + 0.01) {
                parts = parts.into_iter().flat_map(|[a, b]| [[a, b.min(hole[0])], [a.max(hole[1]), b]]).filter(|p| p[1] - p[0] > 0.02).collect();
            }
            for [a, b] in parts {
                stone(out, corner, right, look, [a, b, low, high], long, own);
            }
            from = to;
            n += 1;
        }
    }
}

/// One stone with worn edges. No two show the same piece of their tile.
fn stone(out: &mut Vec<f32>, corner: V3, right: V3, look: V3, [a, b, low, high]: [f32; 4], long: f32, own: u32) {
    // Up a wall, or on the floor from one row to the next.
    let over = if look[1] > 0.5 { [0.0, 0.0, 1.0] } else { [0.0, 1.0, 0.0] };
    let at = |u: f32, v: f32, w: f32| add(corner, add(add(scale(right, u), scale(over, v)), scale(look, w)));
    let tile = match own >> 5 & 15 { 0..=8 => STONE, _ => LIMESTONE };
    let (u0, v0, u1, v1) = textures::block_uv(tile);
    let (wide, tall) = ((b - a).min(0.9), (high - low).min(0.9));
    let (left, top) = ((0.96 - wide) * unit(own, 9) + 0.02, (0.96 - tall) * unit(own, 14) + 0.02);
    let mirrored = own & 1 == 0;
    let uv = |u: f32, v: f32| {
        let k = ((u - a) / (b - a)).clamp(0.0, 1.0);
        let k = if mirrored { 1.0 - k } else { k };
        let l = ((v - low) / (high - low)).clamp(0.0, 1.0);
        (-(u0 + (u1 - u0) * (left + wide * k)), v0 + (v1 - v0) * (top + tall * (1.0 - l)))
    };
    let tone = 1.0 + 0.36 * unit(own, 19);
    let wall = over[1] > 0.5;
    let light = |u: f32, v: f32| tone * if wall { shade(u, long, v) } else { 1.0 };
    let joint = 0.007;
    let edge = 0.014 + 0.012 * unit(own, 24);
    let out_of = 0.035 + 0.022 * unit(own, 4);
    let (c, d, e, f) = (a + joint, b - joint, low + joint, high - joint);
    let worn = |k: u32| edge * (0.6 + 0.9 * unit(own.rotate_left(k * 7), 3));
    let outer = [[c, e], [d, e], [d, f], [c, f]];
    let inner = [[c + worn(1), e + worn(2)], [d - worn(3), e + worn(4)], [d - worn(5), f - worn(6)], [c + worn(7), f - worn(8)]];
    let mut face = |p: [([f32; 2], f32); 4], n: V3, dim: f32| {
        let at = p.map(|([u, v], w)| (at(u, v, w), uv(u, v), light(u, v) * dim));
        let faces = dot(cross(sub(at[1].0, at[0].0), sub(at[2].0, at[0].0)), n) > 0.0;
        for i in if faces { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] } {
            push_vertex(out, at[i].0, at[i].1, at[i].2, n, 0.0);
        }
    };
    face(inner.map(|p| (p, out_of)), look, 1.0);
    for i in 0..4 {
        let j = (i + 1) % 4;
        let away = [scale(over, -1.0), right, over, scale(right, -1.0)][i];
        face([(outer[i], 0.004), (outer[j], 0.004), (inner[j], out_of), (inner[i], out_of)], normalize(add(look, scale(away, 0.8))), 0.8);
    }
}

fn walls(out: &mut Vec<f32>, foot: V3) {
    let half = HALF as f32 - 0.5;
    let south = -CROSS as f32 - 0.5;
    let deep = half + south;
    // Mortar behind the stones.
    let mortar = |out: &mut Vec<f32>, corner: V3, right: V3, look: V3, long: f32, tall: f32, holes: &[[f32; 4]]| {
        let mut cuts: Vec<f32> = holes.iter().flat_map(|h| [h[0], h[1]]).chain([0.0, long]).collect();
        cuts.sort_by(f32::total_cmp);
        for pair in cuts.windows(2).filter(|p| p[1] - p[0] > 0.01) {
            let middle = (pair[0] + pair[1]) * 0.5;
            let hole = holes.iter().find(|h| h[0] < middle && middle < h[1]);
            for [low, high] in hole.map_or([[0.0, tall], [0.0, 0.0]], |h| [[0.0, h[2]], [h[3], tall]]).into_iter().filter(|p| p[1] > p[0]) {
                let at = |u: f32, v: f32| add(corner, add(add(scale(right, u), [0.0, v, 0.0]), scale(look, 0.006)));
                let (u0, v0, u1, v1) = textures::block_uv(CONCRETE);
                let uv = (-(u0 + (u1 - u0) * 0.3), v0 + (v1 - v0) * 0.6);
                quad(out, [at(pair[0], low), at(pair[1], low), at(pair[1], high), at(pair[0], high)], [uv; 4], 0.3, look);
            }
        }
    };
    let opening = |along_a: bool, at: i32, turn: &dyn Fn(f32, f32) -> [f32; 2]| -> Vec<[f32; 4]> {
        WINDOWS.iter().filter(|w| w.along_a == along_a && w.at == at && (along_a || w.from > CROSS)).map(|w| {
            let [a, b] = turn(w.from as f32 - 0.5, (w.from + w.wide) as f32 - 0.5);
            [a, b, w.sill as f32 - 1.0, (w.sill + w.tall) as f32 - 1.0]
        }).collect()
    };
    let low = &COURSES[..21];
    let sides: [(V3, V3, V3, f32, &[f32], Vec<[f32; 4]>); 4] = [
        ([-half, 0.0, -half], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], half * 2.0, low, opening(true, HALF, &|a, b| [a + half, b + half])),
        ([half, 0.0, south], [-1.0, 0.0, 0.0], [0.0, 0.0, -1.0], half * 2.0, low, alloc::vec![[half - GATE[1] as f32 - 0.5 - 0.46, half - GATE[0] as f32 + 0.5 + 0.46, 0.0, 5.0]]),
        ([-half, 0.0, south], [0.0, 0.0, -1.0], [1.0, 0.0, 0.0], deep, &COURSES, opening(false, -HALF, &|a, b| [a + south, b + south])),
        ([half, 0.0, -half], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], deep, &COURSES, opening(false, HALF, &|a, b| [half - b, half - a])),
    ];
    for (n, (corner, right, look, long, courses, holes)) in sides.into_iter().enumerate() {
        let corner = add(foot, corner);
        mortar(out, corner, right, look, long, courses[courses.len() - 1], &holes);
        ashlar(out, corner, right, look, long, courses, n as i32 * 7 + 3, &holes);
        for h in holes.iter().filter(|h| h[2] > 0.5) {
            lining(out, corner, right, look, *h, n as i32);
            reveal(out, corner, right, look, *h, n as i32);
        }
    }
}

/// Dressed stones around a window, a sill that slopes, and a flat arch.
fn reveal(out: &mut Vec<f32>, corner: V3, right: V3, look: V3, [a, b, low, high]: [f32; 4], n: i32) {
    let axes = [right, [0.0, 1.0, 0.0], look];
    let at = |u: f32, v: f32, w: f32| add(corner, add(add(scale(right, u), [0.0, v, 0.0]), scale(look, w)));
    let rows = ((high - low) / 0.375) as i32;
    let tall = (high - low) / rows as f32;
    for (side, edge) in [(-1.0f32, a), (1.0, b)] {
        for i in 0..rows {
            let wide = if (i + n) % 2 == 0 { 0.15 } else { 0.105 };
            let up = low + (i as f32 + 0.5) * tall;
            cube(out, at(edge + side * (wide - 0.02), up, 0.045), axes, [wide, tall * 0.5 - 0.006, 0.05], LIMESTONE, 0.95 - 0.12 * unit(hash(i, n, 95), 0));
        }
    }
    cube(out, at((a + b) * 0.5, low - 0.06, 0.09), axes, [(b - a) * 0.5 + 0.3, 0.06, 0.1], LIMESTONE, 1.0);
    // Wedges that lean to the middle.
    let many = ((b - a) / 0.24) as i32 | 1;
    for i in 0..many {
        let k = (i as f32 + 0.5) / many as f32 * 2.0 - 1.0;
        let (s, c) = sin_cos(k * 0.32);
        let own = [add(scale(right, c), [0.0, -s, 0.0]), add(scale(right, s), [0.0, c, 0.0]), look];
        let key = (i == many / 2) as u32 as f32;
        cube(out, at((a + b) * 0.5 + k * (b - a + 0.2) * 0.5, high + 0.17, 0.05 + 0.02 * key), own, [(b - a + 0.2) * 0.5 / many as f32 - 0.006, 0.19 + 0.04 * key, 0.055], LIMESTONE, 0.92 - 0.1 * unit(hash(i, n, 96), 0));
    }
}

/// The walls are a metre thick, and dressed inside of a window too.
fn lining(out: &mut Vec<f32>, corner: V3, right: V3, look: V3, [a, b, low, high]: [f32; 4], n: i32) {
    let into = scale(look, -1.0);
    let courses: Vec<f32> = COURSES.iter().filter(|y| (low - 0.01..high + 0.01).contains(*y)).map(|y| y - low).collect();
    for (u, face) in [(a, right), (b, scale(right, -1.0))] {
        ashlar(out, add(corner, add(scale(right, u), [0.0, low, 0.0])), into, face, 0.9, &courses, 40 + n, &[]);
    }
    let axes = [right, [0.0, 1.0, 0.0], look];
    let many = ((b - a) * 1.6) as i32 + 1;
    let half = (b - a) * 0.5 / many as f32;
    for i in 0..many {
        let u = a + (i * 2 + 1) as f32 * half;
        for (y, light) in [(low + 0.02, 1.0f32), (high - 0.02, 0.6)] {
            cube(out, add(corner, add(scale(right, u), add([0.0, y, 0.0], scale(into, 0.46)))), axes, [half - 0.004, 0.03, 0.45], LIMESTONE, light - 0.1 * unit(hash(i, n, 89), 3));
        }
    }
}

/// Large slabs, worn by many feet.
fn slabs(out: &mut Vec<f32>, foot: V3) {
    let borders = [0.0f32, 0.86, 1.94, 2.78, 3.86, 4.7, 5.74, 6.62, 7.45, 8.0];
    let (wide, corner) = (15.0f32, add(foot, [-7.5, -0.012, -7.5]));
    let (u0, v0, u1, v1) = textures::block_uv(CONCRETE);
    let uv = (-(u0 + (u1 - u0) * 0.3), v0 + (v1 - v0) * 0.6);
    let at = |x: f32, z: f32| add(corner, [x, 0.016, z]);
    quad(out, [at(0.0, 0.0), at(wide, 0.0), at(wide, 8.0), at(0.0, 8.0)], [uv; 4], 0.3, [0.0, 1.0, 0.0]);
    for (row, pair) in borders.windows(2).enumerate() {
        let mut from = 0.0f32;
        let mut n = 0;
        while from < wide - 0.01 {
            let own = hash(n, row as i32, 92);
            let mut to = from + 0.72 + 0.7 * unit(own, 0);
            if wide - to < 0.5 {
                to = wide;
            }
            stone(out, corner, [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [from, to, pair[0], pair[1]], wide, own);
            from = to;
            n += 1;
        }
    }
}

/// Two half pillars and the arch between them, across the hall.
fn arch(out: &mut Vec<f32>, foot: V3, x: f32, n: i32) {
    let (back, front) = (-7.5f32, 0.5f32);
    for (z, look) in [(back, 1.0f32), (front, -1.0)] {
        let at = |y: f32, out_of: f32| add(foot, [x, y, z + look * out_of]);
        for (y, high, half, deep) in [(0.11f32, 0.11f32, 0.4f32, 0.4f32), (0.27, 0.05, 0.36, 0.36), (SPRING - 0.3, 0.04, 0.33, 0.33), (SPRING - 0.17, 0.1, 0.37, 0.38), (SPRING - 0.04, 0.035, 0.41, 0.42)] {
            cube(out, at(y, deep * 0.5), UP, [half, high, deep * 0.5 + 0.02], LIMESTONE, 0.9);
        }
        let (from, to, many) = (0.32f32, SPRING - 0.34, 9);
        let tall = (to - from) / many as f32;
        for i in 0..many {
            let own = hash(i, n * 2 + (look > 0.0) as i32, 93);
            let (s, c) = sin_cos((unit(own, 0) - 0.5) * 0.02);
            let tile = if own >> 9 & 7 == 0 { STONE } else { LIMESTONE };
            cube(out, at(from + (i as f32 + 0.5) * tall, 0.15), [[c, 0.0, s], UP[1], [-s, 0.0, c]], [0.28, tall * 0.5 - 0.005, 0.165], tile, 0.72 + 0.24 * unit(own, 9));
        }
    }
    const STONES: i32 = 23;
    let (middle, reach, rise) = ((back + front) * 0.5, (front - back) * 0.5 - 0.17, 2.68f32);
    let on = |k: f32| { let (s, c) = sin_cos(k / STONES as f32 * TAU * 0.5); add(foot, [x, SPRING + s * rise, middle + c * reach]) };
    for i in 0..STONES {
        let (a, b) = (on(i as f32), on(i as f32 + 1.0));
        let along = normalize(sub(b, a));
        let over = cross(UP[0], along);
        let own = hash(i, n, 94);
        let key = i == STONES / 2;
        let tile = if own >> 9 & 7 == 0 { STONE } else { LIMESTONE };
        cube(out, scale(add(a, b), 0.5), [UP[0], along, over], [if key { 0.31 } else { 0.265 + 0.012 * unit(own, 4) }, length(sub(b, a)) * 0.5 - 0.004, if key { 0.24 } else { 0.18 }], tile, 0.7 + 0.24 * unit(own, 12));
    }
}

/// Boards from the walls up to the ridge, beams, and chains for the lanterns.
fn roof(out: &mut Vec<f32>, foot: V3) {
    for (side, from) in [(-1.0f32, 0.5f32), (1.0, -7.5)] {
        let up = normalize([0.0, 1.0, side]);
        let n = normalize([0.0, -1.0, side]);
        let long = 4.0 * sqrt(2.0);
        sheet(out, &[[0.0, 0.0], [15.0, 0.0], [15.0, long], [0.0, long]], WOOD_PLANKS, |[u, v]| (add(add(foot, [-7.5 + u, 8.0, from]), scale(up, v)), n), |_| true);
        // Rafters below the boards, and a beam on the wall.
        for i in 0..16 {
            let x = -7.3 + i as f32 * 0.973;
            bar(out, add(foot, [x, 7.93, from + side * 0.05]), add(foot, [x, 11.8, -3.5 - side * 0.12]), 0.06, WOOD_LOG);
        }
        cube(out, add(foot, [0.0, 7.95, from + side * 0.14]), UP, [7.5, 0.13, 0.13], WOOD_LOG, 0.85);
    }
    for x in ARCHES {
        cube(out, add(foot, [x, 7.4, -3.5]), UP, [0.15, 0.17, 4.0], WOOD_LOG, 0.9);
        // Posts and struts up to the ridge.
        cube(out, add(foot, [x, 8.9, -3.5]), UP, [0.1, 1.4, 0.1], WOOD_LOG, 0.9);
        for side in [-1.0f32, 1.0] {
            bar(out, add(foot, [x, 7.5, -3.5 + side * 1.6]), add(foot, [x, 9.3, -3.5 + side * 0.1]), 0.07, WOOD_LOG);
        }
        for i in 0..if x.abs() > 4.0 { 26 } else { 0 } {
            let y = 4.58 + i as f32 * 0.09;
            let half = if i % 2 == 0 { [0.018, 0.052, 0.006] } else { [0.006, 0.052, 0.018] };
            cube(out, add(foot, [x, y, -3.0]), UP, half, textures::DARK, 0.9);
        }
    }
    cube(out, add(foot, [0.0, 7.68, -3.5]), UP, [7.5, 0.1, 0.1], WOOD_LOG, 0.9);
}

/// Woven cloth that nobody has pulled flat, with fringes at its ends.
fn carpet(out: &mut Vec<f32>, middle: V3) {
    const LONG: usize = 60;
    const WIDE: usize = 26;
    let (half, deep) = (3.7f32, 1.55f32);
    // A few low folds, most of them near one end.
    let lift = |x: f32, z: f32| {
        let wave = |at: f32, turn: f32, wide: f32| { let d = (x + z * turn - at) / wide; (1.0 - d * d).max(0.0) };
        let (a, b, c) = (wave(-2.7, 0.25, 0.16), wave(-2.1, 0.4, 0.13), wave(2.9, -0.3, 0.14));
        0.03 + a * a * 0.04 + b * b * 0.028 * (z + 1.0).clamp(0.0, 1.0) + c * c * 0.03 * (1.0 - z).clamp(0.0, 1.0)
    };
    let at = |x: f32, z: f32| add(middle, [x, lift(x, z), z]);
    let normal = |x: f32, z: f32| normalize([lift(x - 0.03, z) - lift(x + 0.03, z), 0.06, lift(x, z - 0.03) - lift(x, z + 0.03)]);
    for i in 0..LONG {
        for j in 0..WIDE {
            let (x0, x1) = ((i as f32 / LONG as f32 * 2.0 - 1.0) * half, ((i + 1) as f32 / LONG as f32 * 2.0 - 1.0) * half);
            let (z0, z1) = ((j as f32 / WIDE as f32 * 2.0 - 1.0) * deep, ((j + 1) as f32 / WIDE as f32 * 2.0 - 1.0) * deep);
            // Borders, and diamonds in the field.
            let edge = (i.min(LONG - 1 - i)).min(j.min(WIDE - 1 - j));
            let diamond = ((i % 12) as i32 - 6).abs() + ((j as i32 - WIDE as i32 / 2) % 12).abs();
            let tile = match edge { 1 | 4 => GOLD, 2..=3 => BLUE_CLOTH, _ if diamond == 5 => GOLD, _ if diamond < 2 => BLUE_CLOTH, _ => RED_CLOTH };
            let (u0, v0, u1, v1) = textures::block_uv(tile);
            let own = hash(i as i32, j as i32, 97);
            // Many have walked along the middle.
            let light = 0.6 + 0.08 * unit(own, 0) + 0.1 * (1.0 - (j as f32 / WIDE as f32 * 2.0 - 1.0).abs());
            for (x, z) in [(x0, z0), (x0, z1), (x1, z1), (x0, z0), (x1, z1), (x1, z0)] {
                let uv = (-(u0 + (u1 - u0) * (0.1 + 0.6 * unit(own, 5) + (x - x0))), v0 + (v1 - v0) * (0.1 + 0.6 * unit(own, 12) + (z - z0)));
                push_vertex(out, at(x, z), uv, light, normal(x, z), FADED);
            }
        }
    }
    let (u0, v0, u1, v1) = textures::block_uv(GOLD);
    let uv = (-(u0 + (u1 - u0) * 0.4), v0 + (v1 - v0) * 0.4);
    for side in [-1.0f32, 1.0] {
        for i in 0..130 {
            let own = hash(i, side as i32, 98);
            let z = ((i as f32 + 0.5) / 130.0 * 2.0 - 1.0) * deep;
            let long = 0.1 + 0.05 * unit(own, 0);
            let bend = (unit(own, 8) - 0.5) * 0.05;
            let p = [at(side * half, z - 0.008), at(side * half, z + 0.008), add(middle, [side * (half + long), 0.026, z + bend + 0.006]), add(middle, [side * (half + long), 0.026, z + bend - 0.006])];
            quad(out, p, [uv; 4], 0.7 + 0.2 * unit(own, 16), [0.0, 1.0, 0.0]);
        }
    }
}

fn banner(out: &mut Vec<f32>, top: V3, right: V3, look: V3, cloth: block::Id) {
    let at = |x: f32, y: f32, z: f32| add(top, add(add(scale(right, x), [0.0, y, 0.0]), scale(look, z)));
    bar(out, at(-0.72, 0.03, 0.05), at(0.72, 0.03, 0.05), 0.022, WOOD_LOG);
    // Deep folds that get softer towards the rod.
    let fold = |x: f32, y: f32| { let k = (0.35 - y * 0.35).min(1.0); 0.075 + (sin_cos(x * 11.0 + y * 0.25).0 * 0.034 + sin_cos(x * 23.0 - y * 0.4).0 * 0.01) * k };
    let tile = |id| { let (u0, v0, u1, v1) = textures::block_uv(id); move |u: f32, v: f32| (-(u0 + (u1 - u0) * (0.05 + 0.9 * (u - floor(u) as f32))), v0 + (v1 - v0) * (0.05 + 0.9 * (v - floor(v) as f32))) };
    const PARTS: usize = 40;
    for (id, half, more, shift) in [(GOLD, 0.62f32, 0.0f32, 0.0f32), (cloth, 0.56, 0.06, 0.022)] {
        let uv = tile(id);
        for i in 0..PARTS {
            let [a, b] = [i, i + 1].map(|i| (i as f32 / PARTS as f32 * 2.0 - 1.0) * half);
            // It ends in a point.
            let low = |x: f32| -3.0 + more + x.abs() * 0.75;
            let mut y = 0.0f32;
            while y > low(0.0) {
                let next = |x: f32| (y - 0.45).max(low(x));
                let here = |x: f32| y.max(low(x));
                let p = [(a, next(a)), (b, next(b)), (b, here(b)), (a, here(a))];
                for i in [0, 1, 2, 0, 2, 3] {
                    let (x, h) = p[i];
                    let slope = (fold(x + 0.01, h) - fold(x - 0.01, h)) * 50.0;
                    push_vertex(out, at(x, h, fold(x, h) + shift), uv((x + 0.62) * 0.8, (h + 3.0) / 0.9 * 0.999), 0.62 + 0.3 * (fold(x, h) - 0.03) / 0.09, normalize(sub(look, scale(right, slope))), FADED);
                }
                y -= 0.45;
            }
        }
    }
    // Threads hang from the lower edge.
    let thread = tile(GOLD)(0.4, 0.4);
    for i in 0..70 {
        let own = hash(i, 5, 99);
        let x = ((i as f32 + 0.5) / 70.0 * 2.0 - 1.0) * 0.615;
        let y = -3.0 + x.abs() * 0.75;
        let long = 0.12 + 0.03 * unit(own, 0);
        let z = fold(x, y);
        quad(out, [at(x - 0.007, y + 0.01, z + 0.004), at(x + 0.007, y + 0.01, z + 0.004), at(x + 0.006, y - long, z), at(x - 0.006, y - long, z)], [thread; 4], 0.7 + 0.25 * unit(own, 8), look);
    }
    // The flower: petals around a dark middle.
    let middle = at(0.0, -1.15, 0.0);
    let on = |turn: f32, r: f32, z: f32| { let (s, c) = sin_cos(turn); add(middle, add(add(scale(right, s * r), [0.0, c * r, 0.0]), scale(look, z + fold(s * r, c * r - 1.15) + 0.032))) };
    let petal = tile(textures::PETAL)(0.4, 0.4);
    let mut flower = Vec::new();
    for i in 0..16 {
        let turn = i as f32 / 16.0 * TAU;
        for p in [on(turn - 0.2, 0.17, 0.0), on(turn, 0.36, 0.0), on(turn + 0.2, 0.17, 0.0), on(turn - 0.2, 0.17, 0.0), on(turn + 0.2, 0.17, 0.0), on(turn, 0.1, 0.0)] {
            flower.push((p, petal));
        }
    }
    for i in 0..20 {
        let turn = |k: usize| k as f32 / 20.0 * TAU;
        let dark = tile(textures::DARK)(0.4, 0.4);
        for p in [on(0.0, 0.0, 0.004), on(turn(i + 1), 0.15, 0.004), on(turn(i), 0.15, 0.004)] {
            flower.push((p, dark));
        }
    }
    for t in flower.chunks_exact(3) {
        let faces = dot(cross(sub(t[1].0, t[0].0), sub(t[2].0, t[0].0)), look) > 0.0;
        for i in if faces { [0, 1, 2] } else { [0, 2, 1] } {
            push_vertex(out, t[i].0, t[i].1, 0.95, look, 0.0);
        }
    }
}
