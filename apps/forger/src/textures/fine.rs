//! Materials painted in any size. Everything here is given in parts of a
//! tile, so a graphics card gets four times the detail of the small atlas
//! from the same description, and all patterns go on without a seam.

use alloc::vec::Vec;

use super::{caverns, material, Color, BENCH_TOP, CANOPY, CUT_LOG, DARK, FUR, GRASS_BANK, HAIR, HAND, HUSK, METAL, NEEDLE_TOP, PINE_BARK, RED, SHIRT, SHIRT_END, SKIN, STRAW, TEX_SIZE, TROUSERS, WOOL};
use crate::block;
use crate::math::{sin_cos, sqrt};

const PAINTINGS: block::Id = block::PAINTING + block::MOTIFS - 1;

/// Colour from 0 to 255, height in parts of a tile times 256.
pub type Point = ([f32; 3], f32);

fn floor(x: f32) -> i32 {
    let whole = x as i32;
    whole - (whole as f32 > x) as i32
}

fn hash(x: i32, y: i32, seed: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263) ^ seed.wrapping_mul(2_654_435_761);
    h = (h ^ h >> 15).wrapping_mul(0x85EB_CA6B);
    h = (h ^ h >> 13).wrapping_mul(0xC2B2_AE35);
    h ^ h >> 16
}

/// From zero to one.
fn chance(x: i32, y: i32, seed: u32) -> f32 {
    (hash(x, y, seed) >> 8) as f32 / 16_777_216.0
}

pub fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The place on the tile, wherever it goes on beside it.
fn turn(x: f32) -> f32 {
    x - floor(x) as f32
}

/// Soft noise from -1 to 1 with `fx` by `fy` waves on the tile.
pub fn noise(u: f32, v: f32, fx: i32, fy: i32, seed: u32) -> f32 {
    let (x, y) = (u * fx as f32, v * fy as f32);
    let (ix, iy) = (floor(x), floor(y));
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (dx, dy) = (ease(x - ix as f32), ease(y - iy as f32));
    let at = |a: i32, b: i32| chance((ix + a).rem_euclid(fx), (iy + b).rem_euclid(fy), seed);
    let row = |b| at(0, b) + (at(1, b) - at(0, b)) * dx;
    (row(0) + (row(1) - row(0)) * dy) * 2.0 - 1.0
}

/// Four octaves of it.
pub fn cloud(u: f32, v: f32, fx: i32, fy: i32, seed: u32) -> f32 {
    noise(u, v, fx, fy, seed) * 0.5
        + noise(u, v, fx * 2, fy * 2, seed + 1) * 0.26
        + noise(u, v, fx * 4, fy * 4, seed + 2) * 0.15
        + noise(u, v, fx * 8, fy * 8, seed + 3) * 0.09
}

/// Thin lines where noise changes its sign, one on the line.
pub fn crack(u: f32, v: f32, f: i32, seed: u32, width: f32) -> f32 {
    let n = noise(u, v, f, f, seed) + 0.45 * noise(u, v, f * 3, f * 3, seed + 1) + 0.2 * noise(u, v, f * 8, f * 8, seed + 2);
    1.0 - smooth(0.0, width, n.abs())
}

/// Stones side by side: way to the gap in parts of a stone, and its number.
pub fn stones(u: f32, v: f32, fx: i32, fy: i32, seed: u32) -> (f32, u32) {
    let (gap, number, _) = shards(u, v, fx, fy, seed);
    (gap, number)
}

/// The same, and the way from the middle of the stone.
fn shards(u: f32, v: f32, fx: i32, fy: i32, seed: u32) -> (f32, u32, [f32; 2]) {
    let (x, y) = (u * fx as f32, v * fy as f32);
    let (ix, iy) = (floor(x), floor(y));
    let (mut first, mut second, mut number, mut off) = (9.0f32, 9.0f32, 0, [0.0; 2]);
    for (a, b) in (0..9).map(|i| (ix + i % 3 - 1, iy + i / 3 - 1)) {
        let (wx, wy) = (a.rem_euclid(fx), b.rem_euclid(fy));
        let (dx, dy) = (a as f32 + 0.5 + (chance(wx, wy, seed) - 0.5) * 0.8 - x, b as f32 + 0.5 + (chance(wx, wy, seed + 1) - 0.5) * 0.8 - y);
        let far = sqrt(dx * dx + dy * dy);
        if far < first {
            (second, first, number, off) = (first, far, hash(wx, wy, seed + 2), [-dx, -dy]);
        } else if far < second {
            second = far;
        }
    }
    (second - first, number, off)
}

pub fn tint(base: [f32; 3], light: f32) -> [f32; 3] {
    base.map(|c| c + light)
}

pub fn blend(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

fn rock(u: f32, v: f32) -> Point {
    let broad = cloud(u, v, 4, 6, 100);
    let layers = noise(u, v + broad * 0.06, 3, 14, 104);
    let grain = noise(u, v, 90, 90, 105);
    let fleck = smooth(0.72, 0.95, noise(u, v, 60, 60, 106));
    let line = crack(u, v, 3, 107, 0.035) * smooth(0.0, 0.5, noise(u, v, 5, 5, 111));
    // A vein follows the bedding and stands proud of the softer rock.
    let seam = noise(u, v + broad * 0.045, 3, 8, 113);
    let quartz = (1.0 - smooth(0.01, 0.10, seam.abs())) * smooth(-0.2, 0.5, layers);
    let light = broad * 34.0 + layers * 11.0 + grain * 7.0 + fleck * 20.0 - line * 42.0 + quartz * 44.0;
    (tint([143.0, 142.0, 145.0], light), broad * 5.0 + layers * 1.6 + grain * 0.42 - line * 2.8 + quartz * 1.4)
}

fn soil(u: f32, v: f32) -> Point {
    let broad = cloud(u, v, 5, 5, 120);
    let crumbs = noise(u, v, 38, 38, 124) * 0.6 + noise(u, v, 80, 80, 125) * 0.4;
    let (gap, number) = stones(u, v, 9, 9, 126);
    // Only a few of the places have a pebble.
    let pebble = if number % 7 == 0 { smooth(0.35, 0.6, gap) } else { 0.0 };
    // Irregular clods break up the surface. The cracks stop at pebbles.
    let clod = noise(u, v, 17, 15, 127);
    let split = (1.0 - smooth(0.01, 0.19, clod.abs())) * smooth(-0.5, 0.35, broad) * (1.0 - pebble);
    let ground = tint([136.0, 97.0, 65.0], broad * 34.0 + crumbs * 20.0 - split * 32.0);
    (blend(ground, tint([158.0, 136.0, 114.0], crumbs * 9.0), pebble), broad * 2.5 + crumbs * 1.7 + pebble * 4.0 - split * 1.8)
}

/// Fibres of wood along `u`, with a knot here and there.
fn fibres(u: f32, v: f32, seed: u32) -> f32 {
    let bend = v + noise(u, v, 2, 4, seed) * 0.02;
    noise(u, bend, 3, 48, seed + 1) * 0.5 + noise(u, bend, 5, 110, seed + 2) * 0.35 + noise(u, bend, 2, 16, seed + 3) * 0.35
}

fn planks(u: f32, v: f32) -> Point {
    let v = turn(v);
    let board = floor(v * 4.0).clamp(0, 3);
    let across = v * 4.0 - board as f32;
    let seam = [0.0, 0.4375, 0.1875, 0.6875][board as usize];
    let along = turn(u - seam);
    let edge = across.min(1.0 - across) * 0.25;
    let end = along.min(1.0 - along);
    let gap = 1.0 - smooth(0.004, 0.013, edge.min(end));
    let grain = fibres(u, v, 140 + board as u32 * 9);
    let (kx, ky) = (along - 0.2 - chance(board, 1, 141) * 0.6, (across - 0.35 - chance(board, 2, 141) * 0.3) * 0.25);
    let ring = sqrt(kx * kx * 0.4 + ky * ky) * 60.0;
    let knot = 1.0 - smooth(0.6, 1.7, ring);
    let halo = (1.0 - smooth(1.0, 5.0, ring)) * 0.5;
    let nail = if (end - 0.045).abs() < 0.008 && ((across - 0.22).abs() < 0.035 || (across - 0.78).abs() < 0.035) { 1.0 } else { 0.0 };
    let own = (chance(board, 3, 141) - 0.5) * 26.0;
    // A rounded shoulder either side of the joint, and growth rings
    // around the knot. Fade the fibres into the bottom of the joint.
    let bevel = 1.0 - smooth(0.003, 0.024, edge.min(end));
    let rings = sin_cos(ring * 9.0 + grain * 1.3).0 * halo;
    let light = own + grain * 24.0 - gap * 92.0 - knot * 52.0 - halo * 20.0 - nail * 70.0 + rings * 29.0;
    (tint([194.0, 139.0, 76.0], light), (grain * 1.15 + rings) * (1.0 - gap) - gap * 3.2 - bevel * 3.0 - knot * 0.8 - nail)
}

fn bricks(u: f32, v: f32) -> Point {
    // A hand-laid course meanders a little. Offset each vertical joint
    // separately, keeping both sides of that joint on the same curve.
    let v = turn(v + noise(u, v, 3, 5, 171) * 0.008);
    let row = floor(v * 8.0);
    let along = u + noise(u, v, 4, 8, 172) * 0.028;
    let x = along * 4.0 + (row % 2) as f32 * 0.5;
    let column = floor(x).rem_euclid(4);
    // Edges are chipped a little.
    let rough = noise(u, v, 40, 40, 160) * 0.006 + noise(u, v, 90, 90, 161) * 0.003;
    let (dx, dy) = (x - floor(x) as f32, v * 8.0 - row as f32);
    let edge = (dx.min(1.0 - dx) * 0.25).min(dy.min(1.0 - dy) * 0.125) + rough;
    let body = smooth(0.006, 0.013, edge);
    let own = chance(column, row, 162);
    let grain = cloud(u, v, 12, 12, 163) * 26.0 + noise(u, v, 100, 100, 167) * 9.0;
    let burnt = if chance(column, row, 168) > 0.86 { 34.0 } else { 0.0 };
    let clay = tint(blend([168.0, 72.0, 50.0], [190.0, 96.0, 68.0], own), grain - burnt);
    let mortar = tint([186.0, 172.0, 152.0], noise(u, v, 70, 70, 169) * 14.0);
    let shoulder = smooth(0.004, 0.024, edge);
    let pits = smooth(0.45, 0.87, noise(u, v, 56, 64, 170)) * body;
    let face = blend(mortar, tint(clay, -pits * 38.0), body);
    (face, shoulder * 4.8 + body * (grain * 0.045 + own * 0.7) - pits * 1.5)
}

fn cobbles(u: f32, v: f32) -> Point {
    let (du, dv) = (noise(u, v, 9, 9, 180) * 0.012, noise(u, v, 9, 9, 181) * 0.012);
    let (gap, number) = stones(turn(u + du), turn(v + dv), 4, 5, 182);
    let body = smooth(0.05, 0.16, gap);
    let dome = smooth(0.05, 0.7, gap);
    let own = (number % 64) as f32 / 64.0;
    let grain = cloud(u, v, 8, 8, 185) * 30.0 + noise(u, v, 95, 95, 189) * 8.0;
    let stone = tint(blend([118.0, 119.0, 126.0], [156.0, 150.0, 143.0], own), grain + dome * 16.0 - 8.0);
    (blend(tint([72.0, 70.0, 70.0], grain * 0.4), stone, body), dome * 11.0 + grain * 0.05)
}

/// Broken stones of three sizes, heaped upon each other. Each has a few flat
/// sides that lean its own way, and it is dark where they meet.
fn gravel(u: f32, v: f32) -> Point {
    let grain = noise(u, v, 90, 90, 203) * 0.6 + noise(u, v, 40, 40, 204) * 0.4;
    let mut color = tint([92.0, 85.0, 78.0], grain * 26.0);
    let mut height = grain * 0.8;
    for (many, seed, of) in [(38, 219, 1), (25, 200, 2), (17, 207, 2), (11, 211, 3)] {
        let (du, dv) = (noise(u, v, 26, 26, seed + 1) * 0.005, noise(u, v, 26, 26, seed + 2) * 0.005);
        let (gap, number, off) = shards(turn(u + du), turn(v + dv), many, many, seed);
        if number / 64 % of != 0 {
            continue;
        }
        let rim = 0.05 + (number >> 12 & 7) as f32 * 0.02;
        let body = smooth(rim, rim + 0.05, gap);
        // Three sides that rise from the rim, the lowest one counts, and a top.
        let turned = (number >> 15 & 255) as f32 * 0.02454;
        let sides = (0..3).map(|k| {
            let (sin, cos) = sin_cos((turned + k as f32 * 2.0944) % 6.2832);
            0.44 + (number >> (3 * k) & 7) as f32 * 0.02 - (off[0] * cos + off[1] * sin) * 0.85
        });
        let lean = off[0] * ((number >> 20 & 15) as f32 / 15.0 - 0.5) * 0.7 + off[1] * ((number >> 24 & 15) as f32 / 15.0 - 0.5) * 0.7;
        let top = sides.fold(0.40 + lean, f32::min).min((gap - rim) * 1.5).max(0.0);
        let own = (number % 64) as f32 / 64.0;
        let warm = blend([126.0, 119.0, 112.0], [186.0, 177.0, 164.0], own);
        let stone = match number >> 9 & 7 {
            0 | 1 => blend(warm, [134.0, 138.0, 143.0], 0.6),
            2 => blend(warm, [158.0, 138.0, 118.0], 0.5),
            _ => warm,
        };
        // No light gets down between them.
        // A sliver along a split face has a small raised lip.
        let lip = smooth(0.04, 0.13, top) * (1.0 - smooth(0.13, 0.22, top));
        let deep = 0.55 + 0.45 * smooth(0.0, 0.26, top) + lip * 0.11;
        let shade = 1.0 - 0.45 * smooth(rim - 0.12, rim, gap) * (1.0 - body);
        color = blend(color.map(|c| c * shade), tint(stone, grain * 16.0).map(|c| c * deep), body);
        height = height * (1.0 - body * 0.85) + (top * 0.83 + lip * 0.037 + 0.16) * 256.0 / many as f32 * body;
    }
    (color, height)
}

fn ore(id: block::Id, u: f32, v: f32) -> Point {
    let (ground, height) = rock(u, v);
    let base = match id {
        block::COAL_ORE => [36.0, 40.0, 50.0],
        block::IRON_ORE => [206.0, 134.0, 98.0],
        block::GOLD_ORE => [246.0, 184.0, 62.0],
        _ => [60.0, 208.0, 214.0],
    };
    // Lumps with facets, together in a few places. Every ore has others.
    let moved = (id - block::IRON_ORE) as f32;
    let (u, v) = (turn(u + moved * 0.31), turn(v + moved * 0.57));
    let (gap, number) = stones(u, v, 9, 9, 234);
    let place = noise(u, v, 3, 3, 238) + 0.12;
    let here = if number % 5 < 3 { smooth(0.02, 0.3, place) } else { 0.0 };
    let body = smooth(0.12, 0.2, gap) * here;
    let facet = (number >> 8) % 3;
    let light = [26.0, -4.0, -26.0][facet as usize] + smooth(0.2, 0.7, gap) * 26.0 + noise(u, v, 60, 60, 226) * 7.0;
    let rim = smooth(0.02, 0.12, gap) * here * (1.0 - body);
    (blend(tint(ground, -rim * 40.0), tint(base, light), body), height + body * 7.0)
}

/// Long ridges that part and meet again, with deep furrows between them. They
/// are torn across, and crumble at their edges.
fn bark(u: f32, v: f32) -> Point {
    let rough = noise(u, v, 26, 20, 240) * 0.5 + noise(u, v, 60, 44, 241) * 0.5;
    let bend = turn(u + noise(u, v, 5, 3, 242) * 0.045 + noise(u, v, 13, 9, 243) * 0.016 + rough * 0.008);
    let up = turn(v + noise(u, v, 9, 4, 244) * 0.05 + rough * 0.012);
    let (gap, number, off) = shards(bend, up, 11, 3, 245);
    let (split, piece) = stones(bend, up, 17, 11, 248);
    // How wide a furrow is changes on its way.
    // The ends of a ridge stand close to the next one.
    let end = smooth(0.25, 0.9, off[1].abs() / (off[0].abs() + off[1].abs() + 0.01));
    let wide = (0.21 + 0.13 * noise(u, v, 7, 5, 251)) * (1.0 - 0.72 * end);
    let ridge = smooth(0.01, wide, gap + rough * 0.05);
    let tear = (1.0 - smooth(0.0, 0.16, split + rough * 0.09)) * ridge * smooth(-0.35, 0.6, noise(u, v, 8, 10, 254));
    let fibre = noise(bend, v, 70, 9, 252) * 0.9 + noise(bend, v, 150, 26, 253) * 0.4;
    let own = (number >> 6 & 31) as f32 / 31.0 - 0.5 + ((piece >> 5 & 15) as f32 / 15.0 - 0.5) * 0.7;
    let crest = smooth(0.25, 0.75, gap);
    let light = own * 17.0 + fibre * 20.0 + rough * 22.0 + crest * 15.0 - tear * 30.0;
    let color = blend([50.0, 37.0, 28.0], [126.0, 108.0, 90.0], ridge * 0.92);
    (tint(color, light * (0.35 + 0.65 * ridge)), ridge * 8.5 + crest * 2.2 + own * 1.6 * ridge + fibre * 0.8 + rough * 1.1 - tear * 3.2 - 3.0)
}

/// Thin flakes that lie over each other in three layers. Where one has come off
/// the bark is redder for a while.
fn scales(u: f32, v: f32) -> Point {
    let rough = noise(u, v, 30, 30, 270) * 0.55 + noise(u, v, 70, 70, 271) * 0.45;
    let fine = noise(u, v, 60, 90, 272) * 0.5 + noise(u, v, 130, 130, 273) * 0.5;
    let broad = cloud(u, v, 4, 3, 274);
    let (mut color, mut height) = (tint([88.0, 66.0, 54.0], rough * 14.0 + fine * 8.0), rough * 0.8);
    for (layer, (fx, fy)) in [(9, 9), (14, 12), (19, 17)].into_iter().enumerate() {
        let seed = 280 + layer as u32 * 9;
        let (a, b) = (turn(u + noise(u, v, 11, 11, seed) * 0.024 + rough * 0.012), turn(v + noise(u, v, 12, 12, seed + 1) * 0.022 + rough * 0.010));
        let (gap, number, off) = shards(a, b, fx, fy, seed + 2);
        // Not every place has a flake, and their outlines fray.
        let here = if number % 5 < 3 { 1.0 } else { 0.0 };
        let body = smooth(0.08, 0.17, gap + rough * 0.10) * here;
        let rim = smooth(0.0, 0.10, gap + rough * 0.10) * here * (1.0 - body);
        let own = (number >> 7 & 63) as f32 / 63.0 - 0.5;
        let lift = (off[1] * 1.2 + 0.3).clamp(0.0, 1.0);
        let fresh = if number % 11 == 0 { 0.22 } else { 0.0 };
        let stuff = blend([119.0, 104.0, 91.0], [128.0, 88.0, 67.0], fresh + 0.25 + 0.3 * own);
        color = color.map(|c| c * (1.0 - 0.34 * rim));
        color = blend(color, tint(stuff, own * 20.0 + fine * 11.0 + rough * 12.0 + lift * 12.0 + broad * 12.0), body);
        height += body * (2.1 + lift * 1.5 + own) + fine * 0.3;
    }
    (color, height)
}

fn end_grain(u: f32, v: f32) -> Point {
    let (dx, dy) = (u - 0.48, v - 0.5);
    let far = sqrt(dx * dx + dy * dy);
    let uneven = noise(u, v, 3, 3, 260) * 0.018 + noise(u, v, 9, 9, 261) * 0.004;
    let r = far + uneven;
    let edge = u.min(v).min(1.0 - u).min(1.0 - v) + noise(u, v, 14, 14, 262) * 0.01;
    if edge < 0.045 {
        let fine = noise(u, v, 60, 60, 263);
        return (tint([112.0, 76.0, 50.0], fine * 22.0), 5.0 + fine);
    }
    let (wave, _) = sin_cos(r * 105.0);
    let ring = smooth(0.35, 0.95, wave);
    // Dry wood tears from the middle outwards.
    let split = if dx > 0.0 { (1.0 - smooth(0.0, 0.012, (dy - dx * 0.35 + uneven * 0.6).abs())) * smooth(0.02, 0.1, dx) * (1.0 - smooth(0.25, 0.4, dx)) } else { 0.0 };
    let grain = noise(u, v, 90, 90, 264) * 7.0;
    let heart = (1.0 - smooth(0.0, 0.25, r)) * 16.0;
    (tint([203.0, 153.0, 95.0], grain - ring * 32.0 - heart - split * 80.0), 2.0 - ring * 1.2 - split * 5.0)
}

/// Materials with a painting of their own, `None` for all others.
fn painted(id: block::Id, u: f32, v: f32) -> Option<Point> {
    Some(match id {
        block::STONE => rock(u, v),
        block::LIMESTONE => caverns::limestone(u, v),
        block::FLOWSTONE => caverns::sinter(u, v),
        block::MOSS => caverns::moss(u, v),
        block::GUANO => caverns::guano(u, v),
        block::CAVE_ICE => caverns::ice(u, v),
        block::CRYSTAL => caverns::crystal(u, v),
        block::PAINTING..=PAINTINGS => caverns::painting(id, u, v),
        block::DIRT => soil(u, v),
        METAL => {
            // Rolled sheets. The mill marks follow the long scratches,
            // while the seams and the seats of the rivets are recessed.
            let (x, y) = (turn(u * 2.0), turn(v * 2.0));
            let (x, y) = (x.min(1.0 - x), y.min(1.0 - y));
            let seam = 1.0 - smooth(0.005, 0.033, x.min(y));
            let (dx, dy) = (x - 0.083, y - 0.083);
            let d = sqrt(dx * dx + dy * dy);
            let rivet = 1.0 - smooth(0.009, 0.035, d);
            let seat = 1.0 - smooth(0.033, 0.05, d);
            let brush = noise(u, v, 5, 109, 462);
            let scratch = smooth(0.65, 0.88, noise(u, v, 9, 87, 463));
            let light = cloud(u, v, 3, 3, 465) * 14.0 + brush * 8.0 - seam * 48.0 + rivet * 46.0 - seat * 41.0 - scratch * 38.0;
            (tint([178.0, 188.0, 196.0], light), brush * 0.16 - seam * 2.2 + rivet * 2.9 - seat - scratch * 0.7)
        }
        block::SAND => {
            let broad = cloud(u, v, 3, 3, 280);
            let (wave, _) = sin_cos((v * 7.0 + noise(u, v, 3, 3, 284) * 0.5) * 6.283_185);
            let grain = noise(u, v, 110, 110, 285) * 0.6 + noise(u, v, 60, 60, 286) * 0.4;
            let dark = smooth(0.75, 0.95, noise(u, v, 100, 100, 287));
            (tint([188.0, 153.0, 98.0], broad * 14.0 + wave * 4.0 + grain * 11.0 - dark * 26.0), broad * 2.0 + wave * 1.5 + wave * wave * 0.65 + grain * 0.62 - dark * 0.6)
        }
        block::CONCRETE_WET => {
            // Dark, with the traces of the shovel and water on top.
            let broad = cloud(u, v, 4, 4, 370);
            let grain = noise(u, v, 80, 80, 374);
            let pool = smooth(0.1, 0.5, noise(u, v, 11, 7, 375) * 0.5 + broad * 0.6);
            (tint([104.0, 103.0, 99.0], broad * 14.0 + grain * 8.0 * (1.0 - pool) - pool * 6.0), (broad * 3.0 + grain * 0.7) * (1.0 - pool * 0.8))
        }
        block::CEMENT => {
            let soft = cloud(u, v, 5, 5, 380);
            (tint([150.0, 149.0, 144.0], soft * 16.0 + noise(u, v, 100, 100, 384) * 5.0), soft * 3.0)
        }
        block::SLAG => {
            // Black crust that has burst while it cooled, embers below it.
            let broad = cloud(u, v, 4, 4, 390);
            let wide = crack(u, v, 4, 394, 0.16);
            let line = crack(u, v, 4, 394, 0.05);
            let hot = smooth(-0.35, 0.3, noise(u, v, 3, 3, 398));
            let crust = tint([40.0, 36.0, 38.0], broad * 20.0 + noise(u, v, 80, 80, 399) * 6.0);
            let ember = blend(crust, [214.0, 62.0, 14.0], wide * (0.25 + 0.75 * hot));
            (blend(ember, [255.0, 190.0, 74.0], line * hot), broad * 4.0 - wide * 3.0)
        }
        block::LAVA => {
            // Bright melt under plates of thin dark skin.
            let broad = cloud(u, v, 3, 3, 700);
            let seam = crack(u, v, 3, 704, 0.34);
            let core = crack(u, v, 3, 704, 0.12);
            let skin = blend([92.0, 18.0, 6.0], [190.0, 46.0, 8.0], smooth(-0.4, 0.5, broad));
            let melt = blend(skin, [246.0, 108.0, 16.0], seam);
            (tint(blend(melt, [255.0, 186.0, 62.0], core * 0.85), noise(u, v, 48, 48, 708) * 7.0), broad * 3.0 - seam * 2.0)
        }
        block::BASALT => {
            // Dark and dense, with the small holes that gas has left.
            let broad = cloud(u, v, 4, 4, 710);
            let holes = smooth(0.45, 0.75, noise(u, v, 30, 30, 714)) + smooth(0.55, 0.8, noise(u, v, 54, 54, 715)) * 0.6;
            let line = crack(u, v, 3, 716, 0.03);
            (tint([62.0, 60.0, 65.0], broad * 20.0 + noise(u, v, 90, 90, 719) * 6.0 - holes * 20.0 - line * 16.0), broad * 4.0 - holes * 2.6 - line * 2.0)
        }
        block::OBSIDIAN => {
            // Black glass, broken in shells whose edges catch the light.
            let shell = noise(u, v, 5, 5, 720) + 0.5 * noise(u, v, 11, 11, 721);
            let edge = 1.0 - smooth(0.0, 0.09, turn(shell * 2.5).min(1.0 - turn(shell * 2.5)));
            let sheen = smooth(0.1, 0.7, cloud(u, v, 3, 4, 724));
            (blend(blend([22.0, 18.0, 30.0], [58.0, 46.0, 82.0], sheen), [128.0, 116.0, 158.0], edge * 0.55), turn(shell * 2.5) * 3.0)
        }
        block::SANDBAG => {
            // Three rows of full sacks, each row set off by a third,
            // so that it goes on above and below.
            let row = floor(v * 3.0);
            let (up, along) = (v * 3.0 - row as f32, u * 2.0 + row as f32 / 3.0);
            let n = floor(along);
            let across = along - n as f32;
            let own = chance(n.rem_euclid(2), row, 402) - 0.5;
            // A full pillow with round corners, uneven like loose sand.
            let lump = cloud(u, v, 5, 7, 403) * 0.12;
            let (x, y) = ((across * 2.0 - 1.0).abs() * 1.02 + lump, (up * 2.0 - 1.0).abs() * 1.04 + lump * 0.7);
            let full = 1.0 - (x * x * x * x * x * x + y * y * y * y).min(1.0);
            let belly = smooth(0.0, 0.75, full);
            let gap = 1.0 - smooth(0.0, 0.16, full);
            // The end is folded over and sewn up.
            let hem = 1.0 - smooth(0.0, 0.025, (across - 0.13).abs());
            let folds = noise(u, v, 40, 10, 405) * (1.0 - smooth(0.1, 0.34, across.min(1.0 - across)));
            let (warp, weft) = (sin_cos(u * 72.0 * 6.283_185).0, sin_cos(v * 72.0 * 6.283_185).0);
            let light = belly * 30.0 - 22.0 - (up - 0.4) * 26.0 + own * 20.0 + warp * weft * 5.0 - folds * 22.0 - hem * belly * 30.0;
            let cloth = tint([180.0, 153.0, 108.0], light);
            let dark = [44.0, 37.0, 28.0];
            ([0, 1, 2].map(|k| cloth[k] * (1.0 - gap) + dark[k] * gap), belly * 15.0 - folds * 2.5 - hem * 1.5 + warp * weft * 0.3)
        }
        block::CONCRETE => {
            let broad = cloud(u, v, 3, 3, 360);
            let grain = noise(u, v, 90, 90, 364);
            // Bubbles of air, and the edges of the boards of its form.
            let pore = smooth(0.62, 0.85, noise(u, v, 34, 34, 365)) * smooth(0.0, 0.4, noise(u, v, 5, 5, 366));
            let board = v * 4.0;
            let seam = 1.0 - smooth(0.0, 0.035, (board - floor(board + 0.5) as f32).abs());
            let own = chance(floor(board).rem_euclid(4), 3, 367) - 0.5;
            (tint([166.0, 163.0, 156.0], broad * 20.0 + grain * 5.0 + own * 9.0 - pore * 44.0 - seam * 13.0), broad + grain * 0.25 - pore * 3.0 + seam * 0.8)
        }
        block::GRAVEL => gravel(u, v),
        block::BEDROCK => {
            let (gap, number) = stones(u, v, 4, 4, 300);
            let light = cloud(u, v, 6, 6, 303) * 30.0 + (number % 24) as f32 - (1.0 - smooth(0.0, 0.12, gap)) * 26.0;
            (tint([48.0, 52.0, 64.0], light), smooth(0.0, 0.5, gap) * 9.0)
        }
        block::COAL_ORE | block::IRON_ORE | block::GOLD_ORE | block::DIAMOND_ORE => ore(id, u, v),
        block::WOOD_PLANKS => planks(u, v),
        block::BRICK => bricks(u, v),
        block::COBBLESTONE => cobbles(u, v),
        block::SNOW => {
            let soft = cloud(u, v, 3, 3, 320);
            let spark = smooth(0.8, 0.97, noise(u, v, 100, 100, 324));
            let drift = noise(u + soft * 0.05, v, 16, 3, 325);
            let crest = smooth(0.08, 0.76, drift);
            (tint([186.0, 196.0, 210.0], soft * 12.0 + spark * 16.0 + crest * 8.0), soft * 4.0 + spark + crest * 1.8)
        }
        block::CLAY => {
            let soft = cloud(u, v, 3, 9, 340);
            let line = crack(u, v, 2, 344, 0.03) * 0.6;
            (tint([179.0, 132.0, 117.0], soft * 24.0 + noise(u, v, 90, 90, 347) * 4.0 - line * 30.0), soft * 2.5 - line * 3.0)
        }
        block::WOOD_LOG => bark(u, v),
        PINE_BARK => scales(u, v),
        HAND => {
            // Blood shows through in soft patches, over it lies a fine grain.
            // On an arm a tile is three times as long as it is wide.
            let blush = smooth(-0.45, 0.6, cloud(u, v, 12, 2, 740));
            let pores = noise(u, v, 150, 44, 744) * 0.6 + noise(u, v, 90, 26, 745) * 0.4;
            let light = cloud(u, v, 24, 4, 746) * 6.0 + pores * 4.0;
            (tint(blend([210.0, 142.0, 102.0], [205.0, 122.0, 90.0], blush), light), pores * 0.25)
        }
        CUT_LOG => end_grain(u, v),
        _ => return None,
    })
}

/// The small picture in a larger size, with the fine structure of the stuff.
fn enlarged(id: block::Id, size: usize) -> Vec<Point> {
    let small: Vec<Point> = (0..TEX_SIZE * TEX_SIZE)
        .map(|i| {
            let ((r, g, b, _), height) = material(id, i % TEX_SIZE, i / TEX_SIZE);
            ([r as f32, g as f32, b as f32], height as f32 * 0.25)
        })
        .collect();
    let n = TEX_SIZE as i32;
    // Weights of the four points around a place between the two in the middle.
    let weights = |t: f32| [((2.0 - t) * t - 1.0) * t * 0.5, ((3.0 * t - 5.0) * t * t + 2.0) * 0.5, ((4.0 - 3.0 * t) * t + 1.0) * t * 0.5, (t - 1.0) * t * t * 0.5];
    let split = |i: usize| {
        let at = (i as f32 + 0.5) * n as f32 / size as f32 - 0.5;
        (floor(at), weights(at - floor(at) as f32))
    };
    (0..size * size)
        .map(|i| {
            let ((x, wx), (y, wy)) = (split(i % size), split(i / size));
            let mut sum = [0.0f32; 4];
            for (j, i) in (0..16).map(|k| (k / 4, k % 4)) {
                let w = wx[i] * wy[j];
                // Pictures end at their edge, stuffs go on there as well.
                let (px, py) = ((x + i as i32 - 1).clamp(0, n - 1), (y + j as i32 - 1).clamp(0, n - 1));
                let (c, h) = small[(py * n + px) as usize];
                (0..3).for_each(|k| sum[k] += c[k] * w);
                sum[3] += h * w;
            }
            let (u, v) = (((i % size) as f32 + 0.5) / size as f32, ((i / size) as f32 + 0.5) / size as f32);
            let (light, height) = structure(id, u, v);
            (tint([sum[0], sum[1], sum[2]], light), sum[3] + height)
        })
        .collect()
}

fn structure(id: block::Id, u: f32, v: f32) -> (f32, f32) {
    let grain = noise(u, v, 100, 100, 400 + id as u32);
    match id {
        block::HELM | block::WHEEL | BENCH_TOP | block::CHARGE => {
            let f = fibres(u, v, 420);
            (f * 15.0, f * 0.8)
        }
        block::COACH => {
            let f = fibres(v, u, 470);
            (f * 7.0, f * 0.4)
        }
        block::RAIL | block::HOPPER => (grain * 4.0, grain * 0.2),
        block::WORKBENCH => {
            let f = fibres(v, u, 430);
            (f * 15.0, f * 0.8)
        }
        TROUSERS | RED | SHIRT..=SHIRT_END => {
            // Threads over and under each other.
            let ((a, _), (b, _)) = (sin_cos(u * 48.0 * 6.283_185), sin_cos(v * 48.0 * 6.283_185));
            (a * b * 9.0 + grain * 5.0, a * b * 0.9)
        }
        STRAW => {
            let stalk = noise(u, v, 70, 6, 480) + 0.6 * noise(u, v, 9, 60, 481);
            (stalk * 20.0, stalk * 1.6)
        }
        FUR | HAIR => {
            let strand = noise(u, v, 90, 9, 440) + 0.5 * noise(u, v, 50, 5, 441);
            (strand * 17.0, strand * 1.2)
        }
        id if id == WOOL || block::dyed(id).is_some() => (noise(u, v, 40, 40, 450) * 10.0 + grain * 6.0, noise(u, v, 40, 40, 450)),
        SKIN | HUSK | DARK => (grain * 2.5, 0.0),
        block::SANDSTONE | block::CACTUS => (grain * 9.0 + noise(u, v, 50, 50, 460) * 5.0, grain * 0.5),
        _ => (0.0, 0.0),
    }
}

/// A leaf or blade: middle, half its length and width, direction.
struct Leaf {
    at: [f32; 2],
    half: [f32; 2],
    way: (f32, f32),
    color: [f32; 3],
    /// Height at the root and at the tip.
    rise: [f32; 2],
    wraps: bool,
}

fn stamp(tile: &mut [Point], size: usize, leaf: &Leaf, oak: bool) {
    let s = size as f32;
    let reach = (leaf.half[0] + leaf.half[1]) * s;
    let (cx, cy) = (leaf.at[0] * s, leaf.at[1] * s);
    let (sin, cos) = leaf.way;
    for y in floor(cy - reach)..=floor(cy + reach) + 1 {
        for x in floor(cx - reach)..=floor(cx + reach) + 1 {
            if !leaf.wraps && !(0..size as i32).contains(&y) {
                continue;
            }
            let (dx, dy) = ((x as f32 + 0.5 - cx) / s, (y as f32 + 0.5 - cy) / s);
            let (a, b) = ((dx * cos + dy * sin) / leaf.half[0], (dy * cos - dx * sin) / leaf.half[1]);
            if oak {
                let cell = &mut tile[y.rem_euclid(size as i32) as usize * size + x.rem_euclid(size as i32) as usize];
                super::leaves::oak(cell, a, b, leaf.color, leaf.rise[0] + a + 1.0, (0.65 / (leaf.half[1] * s)).min(0.35));
                continue;
            }
            // Broad near the root, pointed at the tip.
            let width = (1.0 - a * a) * (1.0 - a * 0.35);
            if a.abs() >= 1.0 || b.abs() >= width {
                continue;
            }
            let cell = &mut tile[y.rem_euclid(size as i32) as usize * size + x.rem_euclid(size as i32) as usize];
            let edge = b.abs() / width;
            let rib = 1.0 - smooth(0.0, 0.22, b.abs());
            let light = a * 13.0 + b * 8.0 + rib * 12.0 - edge * edge * 20.0;
            let height = leaf.rise[0] + (leaf.rise[1] - leaf.rise[0]) * (a * 0.5 + 0.5);
            *cell = (tint(leaf.color, light), height + (1.0 - edge) * 1.6);
        }
    }
}

/// Leaves, needles and blades of grass, one over the other.
fn plants(id: block::Id, size: usize) -> Vec<Point> {
    let grass = matches!(id, block::GRASS | GRASS_BANK);
    let ground = match id {
        CANOPY => [66.0, 112.0, 44.0],
        block::LEAVES => [30.0, 68.0, 34.0],
        NEEDLE_TOP => [42.0, 80.0, 64.0],
        block::NEEDLES => [25.0, 56.0, 43.0],
        _ => [82.0, 128.0, 50.0],
    };
    let mut tile: Vec<Point> = (0..size * size)
        .map(|i| {
            let (u, v) = (((i % size) as f32 + 0.5) / size as f32, ((i / size) as f32 + 0.5) / size as f32);
            if id == GRASS_BANK && v > 0.1 {
                let (c, h) = soil(u, v);
                // The turf throws a little shadow.
                let dark = (1.0 - smooth(0.16, 0.42, v)) * 34.0;
                return (tint(c, -dark), h);
            }
            (tint(ground, cloud(u, v, 6, 6, 500 + id as u32) * 30.0), 0.0)
        })
        .collect();
    let needles = matches!(id, block::NEEDLES | NEEDLE_TOP);
    let count = if id == GRASS_BANK { 330 } else if grass { 1500 } else if needles { 900 } else { 330 };
    for i in 0..count {
        let r = |k| chance(i, k, 520 + id as u32);
        let own = r(2) * 2.0 - 1.0;
        let green = r(3) * 2.0 - 1.0;
        let color = match id {
            block::GRASS | GRASS_BANK => [108.0 + green * 17.0, 160.0, 58.0],
            CANOPY => [104.0 + green * 15.0, 158.0, 56.0],
            block::LEAVES => [60.0 + green * 13.0, 120.0, 52.0],
            NEEDLE_TOP => [43.0 + green * 10.0, 88.0, 66.0],
            _ => [36.0 + green * 8.0, 76.0, 62.0],
        };
        let layer = i as f32 / count as f32;
        let mut leaf = Leaf {
            at: [r(0), r(1)],
            half: if grass { [0.035 + r(4) * 0.04, 0.0055 + r(5) * 0.004] } else if needles { [0.05 + r(4) * 0.035, 0.006] } else { [0.05 + r(4) * 0.035, 0.022 + r(5) * 0.014] },
            way: sin_cos(r(6) * 6.283_185),
            color: tint(color, own * 15.0 + layer * 22.0 - 16.0),
            rise: [layer * 5.0, layer * 5.0 + 2.5],
            wraps: true,
        };
        if id == block::GRASS {
            // Little tufts lean together. Older blades are paler and lie lower.
            let [u, v] = leaf.at;
            let lean = noise(u, v, 7, 7, 551);
            leaf.way = sin_cos(lean * 3.2 + (r(6) - 0.5) * 2.8);
            let dry = smooth(0.22, 0.74, noise(u, v, 5, 6, 552)) * (1.0 - layer);
            leaf.color = blend(leaf.color, [183.0, 166.0, 82.0], dry);
            leaf.rise[1] += 1.2 * lean - dry;
        }
        if id == GRASS_BANK {
            // Hanging over the edge, longer in some places than in others.
            let u = leaf.at[0];
            let long = 0.07 + r(1) * 0.07 + (noise(u, 0.0, 5, 1, 540) + 1.0) * 0.035;
            leaf.at[1] = long * 0.8;
            leaf.half = [long, 0.009 + r(5) * 0.006];
            leaf.way = sin_cos(1.570_796 + (r(6) - 0.5) * 0.5);
            leaf.color = tint(color, own * 15.0 - r(1) * 16.0);
            leaf.wraps = false;
        }
        stamp(&mut tile, size, &leaf, matches!(id, CANOPY | block::LEAVES));
    }
    if matches!(id, CANOPY | NEEDLE_TOP) {
        super::leaves::foreground(&mut tile, size, needles);
    }
    tile
}

/// A whole tile of any size.
fn tile(id: block::Id, size: usize) -> Vec<Point> {
    if matches!(id, block::GRASS | GRASS_BANK | block::LEAVES | CANOPY | block::NEEDLES | NEEDLE_TOP) {
        return plants(id, size);
    }
    if painted(id, 0.5, 0.5).is_none() {
        return enlarged(id, size);
    }
    let at = |i: usize| (i as f32 + 0.5) / size as f32;
    (0..size * size).filter_map(|i| painted(id, at(i % size), at(i / size))).collect()
}

/// The same picture for the small atlas, `None` if that has its own.
pub fn reduced(id: block::Id) -> Option<Vec<(Color, i16)>> {
    if !matches!(id, block::LEAVES | CANOPY | block::NEEDLES | NEEDLE_TOP) {
        painted(id, 0.5, 0.5)?;
    }
    let large = tile(id, TEX_SIZE * 2);
    let quarter = |x: usize, y: usize| [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(a, b)| large[(y * 2 + b) * TEX_SIZE * 2 + x * 2 + a]);
    Some(
        (0..TEX_SIZE * TEX_SIZE)
            .map(|i| {
                let four = quarter(i % TEX_SIZE, i / TEX_SIZE);
                let c = [0, 1, 2].map(|k| (four.iter().map(|p| p.0[k]).sum::<f32>() * 0.25).clamp(0.0, 255.0) as u8);
                ((c[0], c[1], c[2], 255), (four.iter().map(|p| p.1).sum::<f32>() * 0.9) as i16)
            })
            .collect(),
    )
}

/// Fine grain that only shows at arm's length: strength in light and height.
fn close(id: block::Id) -> [f32; 2] {
    match id {
        block::STONE | block::LIMESTONE | block::PAINTING..=PAINTINGS | block::COBBLESTONE | block::BEDROCK | block::GRAVEL | block::BRICK | block::CONCRETE | block::SLAG | block::BASALT => [13.0, 0.75],
        block::COAL_ORE | block::IRON_ORE | block::GOLD_ORE | block::DIAMOND_ORE => [12.0, 0.6],
        block::DIRT | block::GUANO | block::MOSS | block::SAND | block::CLAY | block::CEMENT | block::CONCRETE_WET | block::SANDBAG | GRASS_BANK => [15.0, 0.8],
        block::WOOD_PLANKS | block::WOOD_LOG | PINE_BARK | CUT_LOG => [9.0, 0.4],
        block::SNOW | block::FLOWSTONE | block::CAVE_ICE => [5.0, 0.35],
        _ => [0.0; 2],
    }
}

/// A tile as the layers have it, with its finest grain.
fn grained(id: block::Id, size: usize) -> Vec<Point> {
    let mut tile = tile(id, size);
    let [light, high] = close(id);
    if light > 0.0 && size > 256 {
        for (i, (color, height)) in tile.iter_mut().enumerate() {
            let (u, v) = (((i % size) as f32 + 0.5) / size as f32, ((i / size) as f32 + 0.5) / size as f32);
            let grain = noise(u, v, 150, 150, 900) * 0.45 + noise(u, v, 230, 230, 901) * 0.55;
            // Some crumbs stand out.
            let crumb = smooth(0.55, 0.9, noise(u, v, 120, 120, 902)) - smooth(0.6, 0.9, noise(u, v, 140, 140, 903));
            *color = tint(*color, (grain * 0.7 + crumb * 0.8) * light);
            *height += (grain * 0.6 + crumb * 0.9) * high;
        }
    }
    tile
}

pub fn heights(id: block::Id, size: usize) -> Vec<f32> {
    grained(id, size).into_iter().map(|p| p.1).collect()
}

/// Colours and slopes of one tile, with the share of its broad patches in the
/// last channel of the colours.
pub fn layer(id: block::Id, size: usize, soft: u8) -> [Vec<u8>; 2] {
    let tile = grained(id, size);
    let mut out = [Vec::with_capacity(size * size * 4), Vec::with_capacity(size * size * 4)];
    let steep = size as f32 / 256.0 * 0.32;
    let height = |x: usize, y: usize| tile[y % size * size + x % size].1;
    for (x, y) in (0..size * size).map(|i| (i % size, i / size)) {
        let [r, g, b] = tile[y * size + x].0.map(|c| c.clamp(0.0, 255.0) as u8);
        out[0].extend([r, g, b, soft]);
        let dx = (height(x + size - 1, y) - height(x + 1, y)) * steep;
        let dy = (height(x, y + size - 1) - height(x, y + 1)) * steep;
        let k = 127.0 / sqrt(dx * dx + dy * dy + 1.0);
        out[1].extend([(128.0 + dx * k) as u8, (128.0 + dy * k) as u8, (128.0 + k) as u8, 255]);
    }
    out
}

/// Colours and slopes of one tile with a border of an eighth around it, in
/// which it goes on from the other side.
pub fn framed(id: block::Id, size: usize, soft: u8) -> [Vec<u8>; 2] {
    let tile = tile(id, size);
    let border = size / 8;
    let wide = size + 2 * border;
    let mut out = [Vec::with_capacity(wide * wide * 4), Vec::with_capacity(wide * wide * 4)];
    let from = |i: usize| (i + size - border) % size;
    let height = |x: usize, y: usize| tile[y % size * size + x % size].1;
    // Heights are for a tile of 256 points.
    let steep = size as f32 / 256.0 * 0.32;
    for (x, y) in (0..wide * wide).map(|i| (from(i % wide), from(i / wide))) {
        let [r, g, b] = tile[y * size + x].0.map(|c| c.clamp(0.0, 255.0) as u8);
        out[0].extend([r, g, b, 255]);
        let dx = (height(x + size - 1, y) - height(x + 1, y)) * steep;
        let dy = (height(x, y + size - 1) - height(x, y + 1)) * steep;
        let k = 127.0 / sqrt(dx * dx + dy * dy + 1.0);
        out[1].extend([(128.0 + dx * k) as u8, (128.0 + dy * k) as u8, (128.0 + k) as u8, soft]);
    }
    out
}

#[test]
fn the_rolled_sheets_have_recessed_seams_and_raised_rivets() {
    // At this distance the fine picture must carry the relief on its own.
    let h = |u,v| painted(METAL, u, v).unwrap().1;
    assert!(h(0.0415, 0.0415) > h(0.058, 0.0415) + 1.0);
    assert!(h(0.25, 0.25) > h(0.25, 0.0) + 1.0);
}

#[test]
fn relief_repeats_across_tiles() {
    for id in [METAL, block::STONE, block::DIRT, block::SAND, block::GRAVEL, block::WOOD_LOG, PINE_BARK,
               block::WOOD_PLANKS, block::BRICK, block::SNOW, block::MOSS, block::LIMESTONE] {
        for i in 0..64 {
            let at = (i as f32 + 0.5) / 64.0;
            let h = |u,v| painted(id, u, v).unwrap().1;
            assert!((h(0.0, at) - h(1.0, at)).abs() < 0.001, "x {id} {at}");
            assert!((h(at, 0.0) - h(at, 1.0)).abs() < 0.001, "y {id} {at}");
        }
    }
}
