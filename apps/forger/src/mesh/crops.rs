//! Fields, wheat in all its stages, and small trees.

use super::vegetation::{hash, limb, unit, RING};
use super::{block, push_vertex, textures, Vec};
use crate::math::*;
use crate::world::World;

/// How much something moves in the wind, see `VS_TERRAIN`.
const SWAYS: f32 = 0.35;

/// A flat piece seen from both sides: a corner, its texture and its light.
fn leaf(out: &mut Vec<f32>, points: &[(V3, [f32; 2], f32)], normal: V3) {
    for i in 1..points.len() - 1 {
        for k in [0, i, i + 1, 0, i + 1, i] {
            let (p, uv, light) = points[k];
            push_vertex(out, p, (-uv[0], uv[1]), light, normal, SWAYS);
        }
    }
}

/// A strip that gets narrower from `a` to `b`.
pub(super) fn blade(out: &mut Vec<f32>, a: V3, b: V3, side: V3, wide: [f32; 2], light: [f32; 2], tile: block::Id) {
    let (u0, v0, u1, v1) = textures::block_uv(tile);
    let normal = normalize(add([0.0, 1.0, 0.0], scale(sub(b, a), 0.4)));
    let at = |p: V3, k: f32| add(p, scale(side, k));
    leaf(out, &[
        (at(a, -wide[0]), [u0, v1], light[0]),
        (at(a, wide[0]), [u1, v1], light[0]),
        (at(b, wide[1]), [u1, v0], light[1]),
        (at(b, -wide[1]), [u0, v0], light[1]),
    ], normal);
}

pub fn plant(out: &mut Vec<f32>, cell: [i32; 3], id: block::Id) {
    if let Some(stage) = block::wheat(id) {
        return wheat(out, cell, stage);
    }
    match id {
        block::SUNFLOWER | block::SPROUT => super::sunflower::one(out, cell, if id == block::SPROUT { 0.3 } else { 1.0 }),
        block::SEEDS => super::sunflower::seeds(out),
        id if block::is_flower(id) => super::flowers::flower(out, cell, id, &|_, _| cell[1] as f32),
        block::FIELD | block::WET_FIELD => field(out, cell, id == block::WET_FIELD),
        block::SAPLING | block::YOUNG_OAK => oak(out, cell, id == block::YOUNG_OAK),
        _ => pine(out, cell, id == block::YOUNG_PINE),
    }
}

/// Four furrows. Wet soil is darker.
fn field(out: &mut Vec<f32>, [x, y, z]: [i32; 3], wet: bool) {
    let (u0, v0, u1, v1) = textures::block_uv(block::DIRT);
    let light = if wet { 0.5 } else { 0.92 };
    let at = |a: f32, h: f32, b: f32| [x as f32 + a, y as f32 + h, z as f32 + b];
    let uv = |a: f32, b: f32| (-(u0 + (u1 - u0) * a), v0 + (v1 - v0) * b);
    let mut quad = |p: [(f32, f32, f32); 4], t: [(f32, f32); 4], n: V3, light: [f32; 4]| {
        for i in [0, 1, 2, 0, 2, 3] {
            push_vertex(out, at(p[i].0, p[i].1, p[i].2), uv(t[i].0, t[i].1), light[i], n, 0.0);
        }
    };
    // Along x: down into a furrow and up again.
    const HEIGHTS: [f32; 9] = [0.9, 1.0, 0.9, 1.0, 0.9, 1.0, 0.9, 1.0, 0.9];
    for i in 0..8 {
        let (a, b) = (i as f32 / 8.0, (i + 1) as f32 / 8.0);
        let (ha, hb) = (HEIGHTS[i], HEIGHTS[i + 1]);
        let n = normalize([0.0, 0.125, ha - hb]);
        let shade = |h: f32| light * (0.45 + (h - 0.9) * 6.0);
        quad([(0.0, hb, b), (1.0, hb, b), (1.0, ha, a), (0.0, ha, a)], [(0.0, b), (1.0, b), (1.0, a), (0.0, a)], n, [shade(hb), shade(hb), shade(ha), shade(ha)]);
        // The ends, seen from beside the field.
        quad([(1.0, 0.0, b), (1.0, 0.0, a), (1.0, ha, a), (1.0, hb, b)], [(b, 1.0), (a, 1.0), (a, 0.0), (b, 0.0)], [1.0, 0.0, 0.0], [light; 4]);
        quad([(0.0, 0.0, a), (0.0, 0.0, b), (0.0, hb, b), (0.0, ha, a)], [(a, 1.0), (b, 1.0), (b, 0.0), (a, 0.0)], [-1.0, 0.0, 0.0], [light; 4]);
    }
    quad([(0.0, 0.0, 1.0), (1.0, 0.0, 1.0), (1.0, 0.9, 1.0), (0.0, 0.9, 1.0)], [(0.0, 1.0), (1.0, 1.0), (1.0, 0.0), (0.0, 0.0)], [0.0, 0.0, 1.0], [light; 4]);
    quad([(1.0, 0.0, 0.0), (0.0, 0.0, 0.0), (0.0, 0.9, 0.0), (1.0, 0.9, 0.0)], [(0.0, 1.0), (1.0, 1.0), (1.0, 0.0), (0.0, 0.0)], [0.0, 0.0, -1.0], [light; 4]);
}

/// A field or its wheat as seen from some distance. Fields go on for whole
/// chunks, single stalks with all of their leaves are for those beside them.
/// Returns whether it was one.
pub fn apart(out: &mut Vec<f32>, world: &World, [x, y, z]: [i32; 3], id: block::Id, far: bool) -> bool {
    // How high it stands on each side, as far as a side is hidden by it.
    let beside = |high: fn(block::Id) -> f32| {
        [(0, 1), (0, -1), (1, 0), (-1, 0)].map(|(dx, dz)| {
            let id = world.get_block(x + dx, y, z + dz);
            if block::is_transparent(id) { high(id) } else { 1.0 }
        })
    };
    if block::is_field(id) {
        let light = if id == block::WET_FIELD { 0.34 } else { 0.64 };
        bed(out, [x, y, z], BED, block::DIRT, light, beside(|id| if block::is_field(id) { BED } else { 0.0 }));
        return true;
    }
    let Some(stage) = block::wheat(id) else { return false };
    let part = (stage as f32 + 1.0) / (block::RIPE as f32 + 1.0);
    if far {
        if stage >= SEEN {
            let tile = if stage + 1 >= block::RIPE { textures::STRAW } else { block::GRASS };
            bed(out, [x, y, z], stand(id), tile, 0.9, beside(stand));
        }
        return true;
    }
    let seed = hash(x, y, z);
    for i in 0..8u32 {
        let own = hash(x * 5 + i as i32, y, z * 7 - i as i32) ^ seed;
        let (row, place) = (i / 2, i % 2);
        let root = [x as f32 + (place as f32 + 0.1 + unit(own, 0) * 0.8) / 2.0, y as f32 - 0.05, z as f32 + (row as f32 * 2.0 + 1.0) / 8.0 + (unit(own, 8) - 0.5) * 0.12];
        let tall = (0.1 + 0.88 * part) * (0.84 + unit(own, 16) * 0.3);
        let [dx, dz] = RING[(own >> 5) as usize % 8];
        let lean = 0.05 + 0.13 * part * unit(own, 3);
        let top = add(root, [dx * lean, tall, dz * lean]);
        let gold = stage == block::RIPE || stage + 1 == block::RIPE && own % 3 != 0 || stage + 2 == block::RIPE && own % 5 == 0;
        let tile = if gold { textures::STRAW } else { block::GRASS };
        let light = |k: f32| 0.46 + 0.62 * k * part.max(0.35);
        let side = [dz, 0.0, -dx];
        blade(out, root, top, side, [0.03, 0.022], [light(0.0), light(1.0)], tile);
        if stage + 3 >= block::RIPE {
            blade(out, top, add(top, [dx * 0.05, 0.13, dz * 0.05]), side, [0.034, 0.02], [light(1.0) * 1.08, light(1.0) * 1.15], tile);
        }
    }
    true
}

/// The top of a field.
const BED: f32 = 0.95;
/// Wheat below this stage does not show from afar.
const SEEN: u8 = 2;

/// How high wheat stands as seen from afar.
fn stand(id: block::Id) -> f32 {
    let part = |stage: u8| (stage as f32 + 1.0) / (block::RIPE as f32 + 1.0);
    block::wheat(id).filter(|s| *s >= SEEN).map_or(0.0, |s| (0.1 + 0.88 * part(s)) * 0.86)
}

/// A level top and its sides, as far as they look over what is beside them:
/// towards +z, -z, +x and -x.
fn bed(out: &mut Vec<f32>, [x, y, z]: [i32; 3], high: f32, tile: block::Id, light: f32, beside: [f32; 4]) {
    let (u0, v0, u1, v1) = textures::block_uv(tile);
    let mut quad = |p: [[f32; 3]; 4], n: V3, light: f32| {
        let uv = [(-u0, v1), (-u1, v1), (-u1, v0), (-u0, v0)];
        for i in [0, 1, 2, 0, 2, 3] {
            push_vertex(out, add(p[i], [x as f32, y as f32, z as f32]), uv[i], light, n, 0.0);
        }
    };
    quad([[0.0, high, 1.0], [1.0, high, 1.0], [1.0, high, 0.0], [0.0, high, 0.0]], [0.0, 1.0, 0.0], light);
    let sides = [([0.0, 1.0], [1.0, 1.0]), ([1.0, 0.0], [0.0, 0.0]), ([1.0, 1.0], [1.0, 0.0]), ([0.0, 0.0], [0.0, 1.0])];
    let normals = [[0.0, 0.0, 1.0], [0.0, 0.0, -1.0], [1.0, 0.0, 0.0], [-1.0, 0.0, 0.0]];
    for (((a, b), n), low) in sides.into_iter().zip(normals).zip(beside).filter(|s| s.1 < high) {
        quad([[a[0], low, a[1]], [b[0], low, b[1]], [b[0], high, b[1]], [a[0], high, a[1]]], n, light * 0.85);
    }
}

fn wheat(out: &mut Vec<f32>, [x, y, z]: [i32; 3], stage: u8) {
    let seed = hash(x, y, z);
    let part = (stage as f32 + 1.0) / (block::RIPE as f32 + 1.0);
    for i in 0..16u32 {
        let own = hash(x * 5 + i as i32, y, z * 7 - i as i32) ^ seed;
        // Rows on top of the ridges.
        let (row, place) = (i / 4, i % 4);
        let root = [x as f32 + (place as f32 + 0.2 + unit(own, 0) * 0.6) / 4.0, y as f32 - 0.02, z as f32 + (row as f32 * 2.0 + 1.0) / 8.0 + (unit(own, 8) - 0.5) * 0.09];
        stalk(out, root, own, part, stage);
    }
}

fn stalk(out: &mut Vec<f32>, root: V3, own: u32, part: f32, stage: u8) {
    let tall = (0.1 + 0.88 * part) * (0.84 + unit(own, 16) * 0.3);
    let [dx, dz] = RING[(own >> 5) as usize % 8];
    let side = [dz, 0.0, -dx];
    let lean = 0.05 + 0.13 * part * unit(own, 3);
    let point = |k: f32| add(root, [dx * lean * k * k, tall * k, dz * lean * k * k]);
    // It turns golden from single stalks to the whole field.
    let gold = stage == block::RIPE || stage + 1 == block::RIPE && own % 3 != 0 || stage + 2 == block::RIPE && own % 5 == 0;
    let tile = if gold { textures::STRAW } else { block::GRASS };
    let light = |k: f32| 0.46 + 0.62 * k * part.max(0.35);
    let thin = if stage < 2 { 0.013 } else { 0.009 };
    for side in [side, [dx, 0.0, dz]] {
        blade(out, point(0.0), point(0.55), side, [thin, thin], [light(0.0), light(0.55)], tile);
        blade(out, point(0.55), point(1.0), side, [thin, thin * 0.7], [light(0.55), light(1.0)], tile);
    }
    // Long leaves that hang over.
    for i in 0..if stage < 2 { 2 } else { 3 } {
        let k = 0.12 + i as f32 * 0.24;
        let [lx, lz] = RING[((own >> 9) as usize + i * 3) % 8];
        let long = (0.1 + 0.14 * part) * (0.8 + unit(own, 6 + i as u32 * 4) * 0.5);
        let (a, across) = (point(k), [lz, 0.0, -lx]);
        let b = add(a, [lx * long * 0.6, long * 0.75, lz * long * 0.6]);
        let c = add(a, [lx * long * 1.35, long * 0.45, lz * long * 1.35]);
        let l = light(k + 0.2);
        blade(out, a, b, across, [0.011, 0.013], [l * 0.9, l], tile);
        blade(out, b, c, across, [0.013, 0.001], [l, l * 1.05], tile);
    }
    if stage + 3 >= block::RIPE {
        ear(out, point(1.0), [dx, dz], if gold { 0.85 } else { 0.65 }, tile, light(1.0));
    }
}

/// Grains in two rows with fine hairs. Ripe ones bow their heads.
fn ear(out: &mut Vec<f32>, foot: V3, [dx, dz]: [f32; 2], size: f32, tile: block::Id, light: f32) {
    let bow = 0.075 * size * size;
    let at = |k: f32| add(foot, [dx * bow * k * k, 0.15 * size * k - bow * 0.5 * k * k, dz * bow * k * k]);
    for side in [[dz, 0.0, -dx], [dx, 0.0, dz]] {
        blade(out, at(0.0), at(0.3), side, [0.008, 0.022 * size], [light, light * 1.08], tile);
        blade(out, at(0.3), at(0.75), side, [0.022 * size, 0.018 * size], [light * 1.08, light * 1.14], tile);
        blade(out, at(0.75), at(1.0), side, [0.018 * size, 0.004], [light * 1.14, light * 1.16], tile);
        for s in [-1.0, 1.0] {
            let root = add(at(0.5), scale(side, 0.014 * s));
            blade(out, root, add(at(1.75), scale(side, 0.045 * s)), side, [0.0035, 0.0008], [light * 1.1, light * 1.2], tile);
        }
    }
}

fn oak(out: &mut Vec<f32>, [x, y, z]: [i32; 3], older: bool) {
    let seed = hash(x, y, z);
    let tall = if older { 0.92 } else { 0.46 };
    let foot = [x as f32 + 0.5, y as f32, z as f32 + 0.5];
    let bend = [(unit(seed, 0) - 0.5) * 0.12, (unit(seed, 8) - 0.5) * 0.12];
    let point = |k: f32| add(foot, [bend[0] * k * k, tall * k, bend[1] * k * k]);
    let thick = if older { 0.024 } else { 0.012 };
    limb(out, foot, point(0.5), thick, thick * 0.75);
    limb(out, point(0.5), point(1.0), thick * 0.75, thick * 0.3);
    let count = if older { 44 } else { 14 };
    for i in 0..count {
        let own = hash(x + i * 31, y, z - i * 17);
        let k = 0.38 + 0.62 * (i as f32 + 0.5) / count as f32;
        let (s, c) = sin_cos(i as f32 * 2.4 + unit(seed, 16) * 6.0);
        // Leaves sit at the ends of short twigs.
        let twig = if older { 0.05 + 0.24 * unit(own, 0) * (1.15 - (k - 0.62).abs() * 1.8) } else { 0.03 };
        let a = add(point(k), [c * twig, twig * 0.45, s * twig]);
        if older && i % 3 == 0 {
            blade(out, point(k), a, [s, 0.0, -c], [0.006, 0.004], [0.6, 0.7], block::WOOD_LOG);
        }
        let long = (if older { 0.2 } else { 0.17 }) * (0.8 + unit(own, 8) * 0.45);
        let rise = 0.25 + unit(own, 16) * 0.5;
        leaf_of_oak(out, a, [c, rise, s], [s, 0.0, -c], long, 0.72 + 0.4 * k);
    }
}

/// Narrow at the stem, widest behind the middle, folded along its rib.
fn leaf_of_oak(out: &mut Vec<f32>, a: V3, along: V3, side: V3, long: f32, light: f32) {
    let (u0, v0, u1, v1) = textures::block_uv(block::LEAVES);
    let uv = |a: f32, b: f32| [u0 + (u1 - u0) * a, v0 + (v1 - v0) * b];
    let along = scale(normalize(along), long);
    let up = [0.0, long * 0.1, 0.0];
    let mid = |k: f32, droop: f32| add(add(a, scale(along, k)), [0.0, -long * droop, 0.0]);
    let out_to = |k: f32, w: f32, droop: f32| add(add(mid(k, droop), scale(side, long * w)), up);
    for w in [-1.0f32, 1.0] {
        let normal = normalize(add([0.0, 1.0, 0.0], scale(side, -0.45 * w)));
        leaf(out, &[
            (a, uv(0.5, 1.0), light * 0.8),
            (out_to(0.35, 0.16 * w, 0.02), uv(0.5 + 0.3 * w, 0.7), light),
            (out_to(0.7, 0.24 * w, 0.08), uv(0.5 + 0.45 * w, 0.35), light * 1.05),
            (mid(1.0, 0.18), uv(0.5, 0.0), light * 1.1),
            (mid(0.5, 0.05), uv(0.5, 0.5), light * 0.92),
        ], normal);
    }
}

fn pine(out: &mut Vec<f32>, [x, y, z]: [i32; 3], older: bool) {
    let seed = hash(x, y, z);
    let tall = if older { 0.95 } else { 0.48 };
    let foot = [x as f32 + 0.5, y as f32, z as f32 + 0.5];
    let thick = if older { 0.034 } else { 0.018 };
    limb(out, foot, add(foot, [0.0, tall, 0.0]), thick, thick * 0.25);
    let rings = if older { 9 } else { 5 };
    for ring in 0..rings {
        let k = ring as f32 / rings as f32;
        let high = tall * (0.12 + 0.86 * k);
        let long = (if older { 0.36 } else { 0.21 }) * (1.05 - k);
        for i in 0..7 {
            let own = hash(x + i * 13, y + ring * 5, z);
            let (s, c) = sin_cos((i as f32 + (ring % 2) as f32 * 0.5 + unit(own, 0) * 0.3) * 0.898 + unit(seed, 0));
            let a = add(foot, [0.0, high, 0.0]);
            let long = long * (0.85 + unit(own, 8) * 0.3);
            let b = add(a, [c * long * 0.6, long * 0.05, s * long * 0.6]);
            let e = add(a, [c * long, long * 0.16, s * long]);
            let side = [s, 0.0, -c];
            let light = 0.62 + 0.45 * k;
            blade(out, a, b, side, [long * 0.05, long * 0.21], [light * 0.75, light], block::NEEDLES);
            blade(out, b, e, side, [long * 0.21, 0.004], [light, light * 1.2], block::NEEDLES);
        }
    }
}

/// Some stalks with a band around them, for the supplies.
pub fn sheaf(out: &mut Vec<f32>) {
    for i in 0..26u32 {
        let own = hash(i as i32, 3, 9);
        let (s, c) = sin_cos(i as f32 * 2.4);
        let r = 0.16 * sqrt((i as f32 + 0.5) / 26.0);
        let root = [0.5 + c * r * 1.5, 0.0, 0.5 + s * r * 1.5];
        let neck = [0.5 + c * r * 0.6, 0.42, 0.5 + s * r * 0.6];
        let top = [0.5 + c * r * 1.7, 0.8 + unit(own, 0) * 0.08, 0.5 + s * r * 1.7];
        for side in [[s, 0.0, -c], [c, 0.0, s]] {
            blade(out, root, neck, side, [0.014, 0.012], [0.7, 0.9], textures::STRAW);
            blade(out, neck, top, side, [0.012, 0.01], [0.9, 1.0], textures::STRAW);
        }
        ear(out, top, [c, s], 1.5, textures::STRAW, 1.05);
    }
    super::devices::beam(out, [0.37, 0.38, 0.5], [0.63, 0.38, 0.5], 0.13, 0.07, textures::HAIR);
}

/// A round loaf with cuts.
pub fn loaf(out: &mut Vec<f32>) {
    for (r, low, high) in [(0.34, 0.0, 0.08), (0.42, 0.08, 0.2), (0.38, 0.2, 0.29), (0.28, 0.29, 0.36), (0.14, 0.36, 0.4)] {
        for i in 0..4 {
            let (s, c) = sin_cos(i as f32 * 0.785);
            let end = |k: f32| [0.5 + c * r * k, low, 0.5 + s * r * k];
            super::devices::beam(out, end(-1.0), end(1.0), r * 0.42, high - low, textures::HAIR);
        }
    }
    for x in [0.34, 0.5, 0.66] {
        super::devices::beam(out, [x, 0.375, 0.32], [x + 0.03, 0.375, 0.68], 0.022, 0.035, textures::STRAW);
    }
}
