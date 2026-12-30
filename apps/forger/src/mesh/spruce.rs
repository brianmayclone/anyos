//! Spruces. Each layer of needles around a trunk becomes a ring of boughs that
//! reach as far as the needles do, hang at their ends and have twigs on both
//! sides. What is cut off is gone here too. Needles without a trunk, as in a
//! hedge, are a crown, see `vegetation`.

use super::vegetation::{hash, unit};
use super::{block, push_vertex, textures, Vec, World};
use crate::math::*;
use core::f32::consts::PI;

/// Farthest layer of needles from its trunk.
pub const REACH: i32 = 3;
/// Pairs of twigs along a bough.
const TWIGS: usize = 4;

/// Whether the needles or the wood of a cell belong to the middle of a spruce.
fn stem(world: &World, x: i32, y: i32, z: i32) -> bool {
    match world.get_block(x, y, z) {
        // A trunk in needles, and no wall beside them.
        block::WOOD_LOG => (-2..=3).any(|up| world.get_block(x, y + up, z) == block::NEEDLES) || (1..8).find(|up| world.get_block(x, y + up, z) != block::WOOD_LOG).is_some_and(|up| world.get_block(x, y + up, z) == block::NEEDLES),
        block::NEEDLES => (1..=2).any(|down| world.get_block(x, y - down, z) == block::WOOD_LOG),
        _ => false,
    }
}

/// Whether these needles belong to a spruce with a trunk.
pub fn grown(world: &World, [x, y, z]: [i32; 3]) -> bool {
    if stem(world, x, y, z) {
        return true;
    }
    (1..=REACH).any(|r| {
        (-r..r).any(|k| [(r, k), (-k, r), (-r, -k), (k, -r)].iter().any(|(dx, dz)| dx.abs() + dz.abs() <= REACH + 1 && stem(world, x + dx, y, z + dz)))
    })
}

/// How far the needles of a layer go from the stem, along a direction.
fn extent(world: &World, [x, y, z]: [i32; 3], [dx, dz]: [f32; 2]) -> f32 {
    let mut far = 0.0;
    for i in 1..=2 * REACH + 1 {
        let r = i as f32 * 0.5;
        let cell = |v: i32, d: f32| floor(v as f32 + 0.5 + d * r);
        let (cx, cz) = (cell(x, dx), cell(z, dz));
        if (cx, cz) != (x, z) {
            if world.get_block(cx, y, cz) != block::NEEDLES {
                break;
            }
            far = r;
        }
    }
    far
}

/// All spruces whose trunk is in this chunk.
pub fn build(out: &mut Vec<f32>, world: &World, cx: i32, cz: i32, far: bool) {
    let Some(chunk) = world.chunks.get(&(cx, cz)) else { return };
    for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (x, z))) {
        for y in 1..=chunk.max_y {
            if !matches!(chunk.get(x, y, z), block::WOOD_LOG | block::NEEDLES) {
                continue;
            }
            let at = [cx * 16 + x as i32, y as i32, cz * 16 + z as i32];
            if stem(world, at[0], at[1], at[2]) {
                let from = out.len();
                layer(out, world, at, far);
                if far {
                    super::distant::root(&mut out[from..], at[0], at[2]);
                }
            }
        }
    }
}

fn ahead(angle: f32) -> [f32; 2] {
    let (s, c) = sin_cos(angle);
    [c, s]
}

/// The boughs around one block of the stem.
fn layer(out: &mut Vec<f32>, world: &World, at: [i32; 3], far: bool) {
    let [x, y, z] = at;
    let seed = hash(x, y, z);
    let turn = unit(seed, 0) * 2.0 * PI;
    let way = |i: f32| ahead(turn + i);
    let low = [x, y - 1, z];
    let below = stem(world, x, y - 1, z);
    // Narrow layers stand between wide ones. Their boughs come close to those
    // below, or the tree would look like a pile of plates.
    let reach = |d: [f32; 2]| {
        let own = extent(world, at, d);
        let next = if below { extent(world, low, d) * 0.74 } else { 0.0 };
        if own > 0.0 || world.get_block(x, y, z) == block::NEEDLES { own.max(next) + 0.35 } else { 0.0 }
    };
    let top = world.get_block(x, y + 1, z) == block::AIR && world.get_block(x, y, z) == block::NEEDLES;
    let middle = [x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5];
    if top {
        leader(out, middle, seed);
    }
    let sides = if far { 7 } else { 6 };
    skirt(out, middle, seed, sides, if far { 1.0 } else { 0.62 }, &|i| {
        let d = way(i as f32 * 2.0 * PI / sides as f32);
        (d, reach(d))
    });
    if far {
        return;
    }
    let widest = (0..4).map(|i| reach(way(i as f32 * PI * 0.5))).fold(0.0, f32::max);
    let count = (4.0 + widest * 2.3) as usize;
    for i in 0..count {
        let own = hash(seed as i32, i as i32, 17);
        let d = way((i as f32 + (unit(own, 0) - 0.5) * 0.55) * 2.0 * PI / count as f32);
        let long = reach(d);
        if long > 0.0 {
            bough(out, [middle[0], middle[1] + 0.2 + unit(own, 8) * 0.4, middle[2]], d, long * (0.86 + unit(own, 16) * 0.24), own);
        }
    }
}

/// Where a corner takes its colour from: single points of the picture, as a
/// bough is no surface.
fn colour(seed: u32) -> (f32, f32) {
    let (u0, v0, u1, v1) = textures::block_uv(block::NEEDLES);
    (-(u0 + (u1 - u0) * (0.1 + 0.75 * unit(seed, 4))), v0 + (v1 - v0) * (0.1 + 0.75 * unit(seed, 12)))
}

/// One triangle, seen from where its normal points to.
fn corners(out: &mut Vec<f32>, [a, b, c]: [(V3, f32); 3], normal: V3, (u, v): (f32, f32)) {
    let turned = dot(cross(sub(b.0, a.0), sub(c.0, a.0)), normal) < 0.0;
    let points = if turned { [a, c, b] } else { [a, b, c] };
    for (i, (p, light)) in points.into_iter().enumerate() {
        push_vertex(out, p, (u - [0.0, 0.004, 0.002][i], v + [0.0, 0.0, 0.012][i]), light, normal, block::translucency(block::NEEDLES));
    }
}

/// How high a bough is at a part of its length: it rises from the stem, sinks
/// and lifts its tip. Short ones at the top of the tree point upwards.
fn hang(part: f32, long: f32) -> f32 {
    let old = ((long - 0.9) * 0.6).clamp(0.0, 1.0);
    let young = part * long * 0.35;
    young * (1.0 - old) + old * long * (0.10 * part - 0.52 * part * part + 0.16 * part * part * part)
}

fn bough(out: &mut Vec<f32>, from: V3, [dx, dz]: [f32; 2], long: f32, seed: u32) {
    let across = [-dz, 0.0, dx];
    let place = |part: f32, side: f32, down: f32| {
        [from[0] + dx * part * long + across[0] * side, from[1] + hang(part, long) - down, from[2] + dz * part * long + across[2] * side]
    };
    let wide = 0.2 + long * 0.15;
    // Dark at the stem, fresh green at the ends.
    let lit = |part: f32| 0.5 + 0.62 * part + (unit(seed, 20) - 0.5) * 0.18;
    for i in 0..TWIGS {
        let own = hash(seed as i32, i as i32, 29);
        let (a, b) = (0.1 + i as f32 / TWIGS as f32 * 0.74, 0.1 + (i as f32 + 1.35) / TWIGS as f32 * 0.74);
        for side in [-1.0, 1.0] {
            let more = 0.8 + unit(own, if side > 0.0 { 0 } else { 8 }) * 0.45;
            // Widest a third of the way out, twigs lean towards the end.
            let w = wide * more * (1.0 - 0.72 * ((a - 0.3).max(0.0) / 0.7));
            let tip = place(b + 0.1, side * w, 0.07 + w * 0.32);
            let (p, q) = (place(a, 0.0, 0.0), place(b, 0.0, 0.0));
            let normal = normalize([dx * 0.45 + across[0] * side * 0.55, 1.0, dz * 0.45 + across[2] * side * 0.55]);
            let points = [(p, lit(a)), (tip, lit(b) + 0.16), (q, lit(b))];
            corners(out, points, normal, colour(own ^ side.to_bits()));
        }
    }
    // The tip, and the side that is seen from below.
    let end = place(1.0, 0.0, 0.0);
    let (left, right) = (place(0.74, -wide * 0.3, 0.05), place(0.74, wide * 0.3, 0.05));
    corners(out, [(left, lit(0.8)), (right, lit(0.8)), (end, 1.28)], normalize([dx * 0.4, 1.0, dz * 0.4]), colour(seed));
    let (l, r) = (place(0.36, -wide * 0.95, wide * 0.34), place(0.36, wide * 0.95, wide * 0.34));
    let stem = place(0.05, 0.0, 0.04);
    let beneath = [dx * 0.2, -0.9, dz * 0.2];
    corners(out, [(stem, 0.5), (l, 0.62), (r, 0.62)], beneath, colour(seed >> 3));
    corners(out, [(l, 0.62), (end, 0.85), (r, 0.62)], beneath, colour(seed >> 5));
}

/// The dark inside of a layer, a flat cone. From afar it is all there is.
fn skirt(out: &mut Vec<f32>, [x, y, z]: V3, seed: u32, sides: usize, part: f32, rim: &dyn Fn(usize) -> ([f32; 2], f32)) {
    let full = part == 1.0;
    let peak = [x, y + if full { 1.15 } else { 0.8 }, z];
    let at = |i: usize| {
        let ([dx, dz], long) = rim(i % sides);
        let r = long * part * if full { 0.86 + unit(hash(seed as i32, (i % sides) as i32, 41), 0) * 0.26 } else { 1.0 };
        ([x + dx * r, y + hang(part, long) - if full { 0.05 } else { 0.12 }, z + dz * r], [dx, dz], long)
    };
    let (edge, inner) = if full { (0.98, 0.62) } else { (0.62, 0.42) };
    for i in 0..sides {
        let ((p, d, a), (q, e, b)) = (at(i), at(i + 1));
        if a <= 0.0 || b <= 0.0 {
            continue;
        }
        let normal = normalize([d[0] + e[0], 1.5, d[1] + e[1]]);
        let own = colour(hash(seed as i32, i as i32, 43));
        corners(out, [(peak, inner), (q, edge), (p, edge)], normal, own);
        corners(out, [([x, y + 0.1, z], 0.4), (p, 0.55), (q, 0.55)], [normal[0] * 0.3, -0.9, normal[2] * 0.3], own);
    }
}

/// The shoot at the top of the tree.
fn leader(out: &mut Vec<f32>, [x, y, z]: V3, seed: u32) {
    let tip = [x + (unit(seed, 8) - 0.5) * 0.16, y + 1.25, z + (unit(seed, 16) - 0.5) * 0.16];
    for i in 0..5 {
        let around = |k: i32| ahead(k as f32 * 2.0 * PI / 5.0);
        let ([a, b], [c, d]) = (around(i), around(i + 1));
        let normal = normalize([a + c, 0.7, b + d]);
        corners(out, [([x + a * 0.17, y - 0.1, z + b * 0.17], 0.75), (tip, 1.25), ([x + c * 0.17, y - 0.1, z + d * 0.17], 0.75)], normal, colour(seed >> 2));
    }
}
