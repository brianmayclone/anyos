//! What things are made of: sixteen surfaces, computed when the game starts.
//! Red and green hold the slope of the surface, blue how light it is, alpha
//! how far it has aged: verdigris on copper, rust on iron, dirt elsewhere.
//!
//! All lie in one picture, so a whole building is one draw. Smaller copies
//! for the distance stand beside it, and the shader chooses among them,
//! because the ones of OpenGL would mix neighbours.

use alloc::vec;
use alloc::vec::Vec;

use crate::math::*;

pub const PLAIN: f32 = 0.0;
pub const PLATE: f32 = 1.0;
pub const BRUSHED: f32 = 2.0;
pub const PATINA: f32 = 3.0;
pub const SEAM: f32 = 4.0;
pub const BRICKS: f32 = 5.0;
pub const PLANKS: f32 = 6.0;
pub const LIME: f32 = 7.0;
pub const SHINGLE: f32 = 8.0;
pub const ASHLAR: f32 = 9.0;
pub const CLOTH: f32 = 10.0;
pub const GRASS: f32 = 11.0;
pub const ROCK: f32 = 12.0;
pub const COBBLE: f32 = 13.0;
pub const HULL: f32 = 14.0;
pub const ROUGH: f32 = 15.0;

/// How many fields one repeat covers.
pub const SIZES: [f32; 16] = [0.7, 1.0, 0.6, 0.9, 0.9, 0.8, 0.8, 1.2, 0.8, 1.0, 0.8, 2.0, 2.4, 1.0, 1.6, 0.5];

pub const WIDE: usize = 2048;
pub const HIGH: usize = 1024;
const CELL: usize = 256;
/// Wraps around at every side, so that soft reading finds no neighbour.
const EDGE: usize = 8;
const IN: usize = CELL - 2 * EDGE;

/// Soft noise that repeats after `cx` and `cy` cells.
fn grain(u: f32, v: f32, cx: i32, cy: i32, seed: u32) -> f32 {
    let (x, y) = (u * cx as f32, v * cy as f32);
    let (ix, iy) = (floor(x), floor(y));
    let (tx, ty) = (smooth(0.0, 1.0, x - ix), smooth(0.0, 1.0, y - iy));
    let at = |a: i32, b: i32| unit(hash2((ix as i32 + a).rem_euclid(cx), (iy as i32 + b).rem_euclid(cy), seed));
    mix(mix(at(0, 0), at(1, 0), tx), mix(at(0, 1), at(1, 1), tx), ty)
}
/// Several of them, each finer and weaker.
pub fn layers(u: f32, v: f32, cx: i32, cy: i32, count: u32, seed: u32) -> f32 {
    let (mut sum, mut part, mut all) = (0.0, 1.0, 0.0);
    for k in 0..count {
        sum += part * grain(u, v, cx << k, cy << k, seed + k);
        all += part;
        part *= 0.55;
    }
    sum / all
}
/// Position and identity of a scattered point in the repeating grid.
fn cell_point(ix: i32, iy: i32, n: i32, wild: f32, seed: u32) -> ([f32; 2], u32) {
    let h = hash2(ix.rem_euclid(n), iy.rem_euclid(n), seed);
    let (px, py) = (0.5 + (unit(h) - 0.5) * wild, 0.5 + (unit(hash(h)) - 0.5) * wild);
    ([ix as f32 + px, iy as f32 + py], h)
}
/// Distance to the nearest and second nearest of scattered points, and which.
pub fn cells(u: f32, v: f32, n: i32, wild: f32, seed: u32) -> (f32, f32, u32) {
    let (x, y) = (u * n as f32, v * n as f32);
    let (ix, iy) = (floor(x) as i32, floor(y) as i32);
    let (mut one, mut two, mut who) = (9.0f32, 9.0f32, 0);
    for a in -1..=1 {
        for b in -1..=1 {
            let ([px, py], h) = cell_point(ix + a, iy + b, n, wild, seed);
            let (dx, dy) = (px - x, py - y);
            let d = dx * dx + dy * dy;
            if d < one {
                (two, one, who) = (one, d, h);
            } else if d < two {
                two = d;
            }
        }
    }
    (sqrt(one), sqrt(two), who)
}
/// Bricks in rows, every other one moved by half: distance to the joint in
/// texels, place inside and which.
fn laid(u: f32, v: f32, cols: i32, rows: i32, shift: f32) -> (f32, f32, f32, u32) {
    let row = floor(v * rows as f32);
    let x = u * cols as f32 + if row as i32 % 2 == 1 { shift } else { 0.0 };
    let (a, b) = (fract(x), fract(v * rows as f32));
    let near = (a.min(1.0 - a) * IN as f32 / cols as f32).min(b.min(1.0 - b) * IN as f32 / rows as f32);
    (near, a, b, hash2((floor(x) as i32).rem_euclid(cols), row as i32, 41))
}
/// Round heads along the edges of a plate.
fn heads(a: f32, b: f32, side: f32, count: f32) -> f32 {
    let one = |along: f32, across: f32| {
        let x = (fract(along * count) - 0.5) * side / count;
        let y = (across.min(1.0 - across)) * side - 7.0;
        1.0 - smooth(1.6, 3.4, sqrt(x * x + y * y))
    };
    one(a, b).max(one(b, a))
}

/// Blades of grass that lie over each other: height of the uppermost one and
/// a tone of its own.
fn blades(u: f32, v: f32, n: i32, seed: u32) -> (f32, f32) {
    let (x, y) = (u * n as f32, v * n as f32);
    let (ix, iy) = (floor(x) as i32, floor(y) as i32);
    let mut best = (0.0f32, 0.0);
    for i in 0..50 {
        let (a, b) = (ix + i % 5 - 2, iy + i / 5 % 5 - 2);
        let h = hash2(a.rem_euclid(n), b.rem_euclid(n), seed + i as u32 / 25);
        let (p, q, r) = (unit(h), unit(hash(h)), unit(hash(h ^ 7)));
        // They lean to all sides, more of them one way.
        let turn = (r * 1.5 - 0.4) * PI;
        let (dx, dy) = (x - a as f32 - p, y - b as f32 - q);
        let (c, s) = (cos(turn), sin(turn));
        let along = (dx * c + dy * s) / (1.1 + p * 0.8);
        if !(0.0..1.0).contains(&along) {
            continue;
        }
        let across = (dy * c - dx * s - along * along * 0.4 * (q - 0.5)).abs() / (0.13 * (1.05 - along));
        let high = (1.0 - across) * (0.35 + along * 0.65) * (0.6 + 0.4 * unit(hash(h ^ 3)));
        if across < 1.0 && high > best.0 {
            best = (high, unit(hash(h ^ 11)));
        }
    }
    best
}

/// Height in texels, lightness around one half, age.
fn surface(kind: usize, u: f32, v: f32) -> V3 {
    let n = |c: i32, k: u32, s: u32| layers(u, v, c, c, k, s);
    let fine = grain(u, v, 120, 120, 3) - 0.5;
    match kind {
        1 => {
            let (near, a, b, id) = laid(u, v, 2, 2, 0.5);
            let rivet = heads(a, b, 120.0, 6.0);
            let rust = smooth(0.52, 0.74, n(5, 5, 20) + (1.0 - smooth(0.0, 14.0, near)) * 0.14);
            [smooth(0.0, 2.5, near) * 2.2 + rivet * 2.4 + n(24, 2, 7) * 1.1, 0.40 + unit(id) * 0.12 + n(7, 3, 9) * 0.14 + rivet * 0.05 - (1.0 - smooth(0.0, 2.5, near)) * 0.25, rust]
        }
        2 => {
            let line = grain(u, v, 5, 110, 31) * 0.6 + grain(u, v, 9, 60, 32) * 0.4;
            let stain = smooth(0.50, 0.80, n(6, 5, 33));
            [line * 0.35 + n(9, 3, 34) * 1.4, 0.44 + line * 0.08 + n(5, 3, 35) * 0.10 - stain * 0.12, stain * 0.75]
        }
        3 => {
            let old = smooth(0.48, 0.70, n(6, 5, 50) * 0.7 + n(17, 3, 55) * 0.3);
            [n(8, 3, 56) * 1.6 + old * 0.8, 0.44 + n(9, 4, 57) * 0.10 + fine * 0.03, old]
        }
        4 => {
            let a = fract(u * 4.0);
            let rib = 1.0 - smooth(1.5, 4.0, (a.min(1.0 - a)) * IN as f32 / 4.0);
            let sheet = floor(u * 4.0);
            let b = fract(v * 1.0 + unit(hash(sheet as u32 + 5)));
            let joint = 1.0 - smooth(0.6, 2.0, b.min(1.0 - b) * IN as f32);
            let run = layers(u, v, 20, 3, 4, 60);
            [rib * 4.5 + joint * 1.2 + n(7, 3, 61) * 2.2, 0.36 + run * 0.24 + unit(hash(sheet as u32)) * 0.05 - joint * 0.12, smooth(0.42, 0.72, run)]
        }
        5 => {
            let (near, _, _, id) = laid(u, v, 7, 18, 0.5);
            let body = smooth(0.4, 2.0, near + n(30, 2, 70) * 1.2 - 0.6);
            [body * 2.2 + n(40, 2, 71) * 1.4, mix(0.42, 0.30 + unit(id) * 0.28 + fine * 0.14, body) + n(4, 3, 72) * 0.10 - 0.04, smooth(0.45, 0.8, n(4, 4, 73)) * 0.8]
        }
        6 => {
            let row = v * 6.0;
            let board = floor(row) as i32;
            let b = fract(row);
            let near = b.min(1.0 - b) * IN as f32 / 6.0;
            let end = fract(u + unit(hash(board as u32 + 80)));
            let near = near.min(end.min(1.0 - end) * IN as f32);
            let vein = layers(u, v, 3, 66, 3, 81);
            let gap = smooth(0.4, 2.2, near);
            [gap * 2.4 + vein * 1.5, (0.28 + unit(hash(board as u32 + 90)) * 0.16 + vein * 0.24) * (0.25 + 0.75 * gap), smooth(0.5, 0.8, n(4, 4, 84))]
        }
        7 => {
            let (one, two, _) = cells(u + n(8, 2, 100) * 0.06, v + n(8, 2, 101) * 0.06, 4, 0.9, 99);
            let crack = (1.0 - smooth(0.0, 0.028, two - one)) * smooth(0.45, 0.62, n(3, 2, 103));
            let stain = smooth(0.45, 0.75, layers(u, v, 9, 3, 4, 104));
            [n(20, 4, 102) * 2.0 - crack * 1.4, 0.46 + n(6, 4, 105) * 0.12 - crack * 0.16 - stain * 0.08, stain]
        }
        8 => {
            let (near, a, b, id) = laid(u, v, 8, 9, 0.5);
            // Each lies on the one below, its lower edge is round.
            let round = 1.0 - smooth(0.02, 0.10, (a - 0.5) * (a - 0.5) * 0.9 - b + 0.06);
            let body = round * smooth(0.0, 1.6, near.max(b * 8.0 - 1.0));
            [body * (4.0 - 3.0 * b) + n(28, 2, 110) * 1.0, (0.28 + unit(id) * 0.26 + fine * 0.08) * (0.35 + 0.65 * body), smooth(0.48, 0.75, n(5, 4, 111))]
        }
        9 => {
            let (near, _, _, id) = laid(u, v, 3, 5, 0.5);
            let body = smooth(0.3, 2.6, near + n(24, 2, 120) * 1.6 - 0.8);
            [body * 2.4 + n(18, 4, 121) * 3.2, 0.34 * body + 0.12 + unit(id) * 0.10 * body + n(12, 4, 122) * 0.12, smooth(0.45, 0.72, n(5, 4, 123))]
        }
        10 => {
            let a = fract(u * 2.0);
            let near = a.min(1.0 - a) * IN as f32 / 2.0;
            let weave = (sin(u * TAU * 60.0) * sin(v * TAU * 60.0)) * 0.10;
            [smooth(0.0, 5.0, near) * 1.6 + weave + n(5, 3, 130) * 3.0, 0.44 + n(6, 4, 131) * 0.14 - (1.0 - smooth(0.6, 2.0, near)) * 0.14, smooth(0.5, 0.8, n(5, 4, 132))]
        }
        11 => {
            let tuft = n(14, 3, 141);
            let (high, tone) = blades(u, v, 34, 140);
            let bare = smooth(0.62, 0.74, n(9, 3, 142));
            let blade = high * (1.0 - 0.75 * bare);
            [blade * 5.0 + tuft * 3.0 + n(50, 2, 145) * 1.2, 0.13 + blade * (0.26 + tone * 0.22) + tuft * 0.20 + fine * 0.05 + bare * 0.10 + 0.07, smooth(0.52, 0.68, n(6, 4, 143))]
        }
        12 => {
            let fold = 1.0 - (n(4, 5, 150) * 2.0 - 1.0).abs();
            let (one, two, id) = cells(u + n(6, 3, 151) * 0.12, v * 1.0 + n(6, 3, 152) * 0.12, 5, 1.0, 153);
            let split = smooth(0.0, 0.10, two - one);
            [fold * 9.0 + split * 3.0 + n(30, 3, 154) * 2.6, 0.16 + fold * 0.20 + unit(id) * 0.08 + split * 0.10, smooth(0.5, 0.75, n(5, 4, 155))]
        }
        13 => {
            let (one, two, id) = cells(u, v, 9, 0.62, 160);
            let stone = smooth(0.05, 0.26, two - one);
            [stone * 4.6 + n(40, 2, 161) * 1.3 - one, 0.14 + stone * (0.20 + unit(id) * 0.20) + fine * 0.06, 1.0 - stone]
        }
        14 => {
            let (near, a, b, id) = laid(u, v, 3, 3, 0.0);
            let bulge = 1.0 - (a * 2.0 - 1.0) * (a * 2.0 - 1.0) * (b * 2.0 - 1.0) * (b * 2.0 - 1.0);
            let run = layers(u, v, 12, 4, 5, 170);
            let old = smooth(0.42, 0.64, run * 0.55 + n(4, 5, 171) * 0.45 + (unit(id) - 0.5) * 0.10);
            [smooth(0.0, 2.0, near) * 1.8 + bulge * 1.6 + n(9, 3, 172) * 3.0 + heads(a, b, 80.0, 6.0) * 1.0, 0.34 + unit(id) * 0.14 + n(8, 4, 173) * 0.20 - (1.0 - smooth(0.0, 1.8, near)) * 0.22, old]
        }
        15 => {
            let (one, two, id) = cells(u, v, 11, 1.0, 180);
            let leaf = smooth(0.0, 0.3, two - one);
            [leaf * 4.0 - one * 5.0 + unit(id) * 2.0, 0.18 + leaf * 0.20 + unit(id) * 0.24, 0.0]
        }
        _ => [n(24, 3, 1) * 1.2, 0.45 + n(8, 3, 2) * 0.10 + fine * 0.03, 0.0],
    }
}

/// All surfaces with their smaller copies: 1024 wide, beside it 512, below
/// that 256 and so on.
pub fn page() -> Vec<u8> {
    let mut out = vec![0u8; WIDE * HIGH * 4];
    let mut raw = vec![[0f32; 3]; IN * IN];
    for kind in 0..16 {
        for (i, r) in raw.iter_mut().enumerate() {
            *r = surface(kind, (i % IN) as f32 / IN as f32, (i / IN) as f32 / IN as f32);
        }
        let at = |x: usize, y: usize| raw[y % IN * IN + x % IN];
        let (ox, oy) = (kind % 4 * CELL, kind / 4 * CELL);
        for y in 0..CELL {
            for x in 0..CELL {
                let (a, b) = (x + IN - EDGE, y + IN - EDGE);
                let slope = [at(a + IN - 1, b)[0] - at(a + 1, b)[0], at(a, b + IN - 1)[0] - at(a, b + 1)[0]].map(|d| d * 0.25 + 0.5);
                let c = at(a, b);
                let pixel = [slope[0], slope[1], c[1], c[2]].map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
                out[((oy + y) * WIDE + ox + x) * 4..][..4].copy_from_slice(&pixel);
            }
        }
    }
    let place = |level: usize| if level == 0 { [0, 0] } else { [HIGH, HIGH - (2 * HIGH >> level)] };
    for level in 1..5 {
        let (from, to, side) = (place(level - 1), place(level), HIGH >> level);
        for y in 0..side {
            for x in 0..side {
                for c in 0..4 {
                    let sum: u32 = [[0, 0], [1, 0], [0, 1], [1, 1]].iter().map(|[a, b]| u32::from(out[((from[1] + y * 2 + b) * WIDE + from[0] + x * 2 + a) * 4 + c])).sum();
                    out[((to[1] + y) * WIDE + to[0] + x) * 4 + c] = ((sum + 2) / 4) as u8;
                }
            }
        }
    }
    out
}

pub const PUFFS: usize = 256;
/// Four ragged puffs of smoke: red covers, green is the light from above.
pub fn puffs() -> Vec<u8> {
    let half = PUFFS / 2;
    let mut out = Vec::with_capacity(PUFFS * PUFFS * 4);
    for y in 0..PUFFS {
        for x in 0..PUFFS {
            let seed = 200 + (x / half + y / half * 2) as u32 * 20;
            let (u, v) = ((x % half) as f32 / half as f32, (y % half) as f32 / half as f32);
            let thick = |u: f32, v: f32| {
                let (a, b) = (u * 2.0 - 1.0, v * 2.0 - 1.0);
                let heap = 1.0 - cells(u, v, 4, 1.0, seed).0 * 0.6 - cells(u, v, 9, 1.0, seed + 1).0 * 0.3;
                let r = sqrt(a * a + b * b);
                ((1.0 - r) * 1.5 + (heap - 0.55) * 1.3 + (layers(u, v, 5, 5, 4, seed + 2) - 0.5) * 0.9).clamp(0.0, 1.4) * (1.0 - smooth(0.72, 0.98, r))
            };
            let d = thick(u, v);
            let light = 0.55 + (d - thick(u - 0.03, (v - 0.07).max(0.0))) * 1.1 + (0.5 - v) * 0.5;
            let (a, b) = ((smooth(0.05, 1.0, d) * 255.0) as u8, (light.clamp(0.0, 1.0) * 255.0) as u8);
            out.extend_from_slice(&[a, b, 0, 255]);
        }
    }
    out
}

/// How bright `swift_clouds` is where there is neither cloud nor gap.
pub const CALM: f32 = 1.0 / 1.55;
pub const SWIFT_CLOUDS: usize = 2048;
/// The heaps of `clouds` larger, for a renderer that reads single pixels.
/// Its first pixel is calm.
pub fn swift_clouds(from: &[u8]) -> Vec<u8> {
    const K: usize = SWIFT_CLOUDS / CLOUDS;
    let at = |x: usize, y: usize| u32::from(from[(y % CLOUDS * CLOUDS + x % CLOUDS) * 4]);
    let mut out = Vec::with_capacity(SWIFT_CLOUDS * SWIFT_CLOUDS * 4);
    for y in 0..SWIFT_CLOUDS {
        let (iy, fy) = (y / K, (y % K) as u32);
        for x in 0..SWIFT_CLOUDS {
            let (ix, fx) = (x / K, (x % K) as u32);
            let k = K as u32;
            let sum = (at(ix, iy) * (k - fx) + at(ix + 1, iy) * fx) * (k - fy) + (at(ix, iy + 1) * (k - fx) + at(ix + 1, iy + 1) * fx) * fy;
            // As dark or light as `HAZE_FS` makes them.
            let v = ((13 + sum * 3 / (k * k * 2)) * 100 / 155) as u8;
            out.extend_from_slice(&[v, v, v, 255]);
        }
    }
    let calm = (CALM * 255.0 + 0.5) as u8;
    out[..3].copy_from_slice(&[calm; 3]);
    out
}

/// Adjacent cloud texels usually sample the same nine scattered points.
fn cloud_distance(n: i32, seed: u32) -> impl FnMut(f32, f32) -> f32 {
    let mut cell = None;
    let mut points = [[0.0; 2]; 9];
    move |u, v| {
        let (x, y) = (u * n as f32, v * n as f32);
        let here = [floor(x) as i32, floor(y) as i32];
        if cell != Some(here) {
            cell = Some(here);
            points = core::array::from_fn(|i| {
                cell_point(here[0] + i as i32 / 3 - 1, here[1] + i as i32 % 3 - 1, n, 1.0, seed).0
            });
        }
        let best = points.iter().fold(9.0f32, |best, &[px, py]| {
            let (dx, dy) = (px - x, py - y);
            best.min(dx * dx + dy * dy)
        });
        sqrt(best)
    }
}

pub const CLOUDS: usize = 512;
/// Red: heaps like cauliflower, green: soft veils. Both repeat.
pub fn clouds() -> Vec<u8> {
    let [mut large, mut medium, mut small, mut fine] = [(5, 330), (11, 331), (24, 332), (50, 333)]
        .map(|(n, seed)| cloud_distance(n, seed));
    let mut out = Vec::with_capacity(CLOUDS * CLOUDS * 4);
    for y in 0..CLOUDS {
        for x in 0..CLOUDS {
            let (u, v) = (x as f32 / CLOUDS as f32, y as f32 / CLOUDS as f32);
            let veil = layers(u, v, 5, 5, 6, 300);
            let (a, b) = (u + (layers(u, v, 6, 6, 3, 310) - 0.5) * 0.10, v + (layers(u, v, 6, 6, 3, 320) - 0.5) * 0.10);
            let heap = 1.0 - (large(a, b) * 0.52 + medium(a, b) * 0.27 + small(a, b) * 0.14 + fine(a, b) * 0.07);
            let heap = heap * 0.62 + veil * 0.38;
            out.extend_from_slice(&[(smooth(0.25, 0.85, heap) * 255.0) as u8, (smooth(0.2, 0.8, veil) * 255.0) as u8, 0, 255]);
        }
    }
    out
}
