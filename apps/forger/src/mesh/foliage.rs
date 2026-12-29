//! Single leaves and twigs of spruce that stand out of the crowns. There are
//! far too many of them for the whole land, see `render/foliage.rs`.

use super::vegetation::{crown_corners, Corners, hash, unit};
use super::{block, push_vertex, textures, Vec, World, FACE_DIRS};
use crate::math::*;

/// Leaves at each face of a crown, and the corners of one.
pub const EACH: usize = 16;
pub const CORNERS: usize = 6;

/// All leaves in a chunk. They are mixed, so that any first part of them is
/// spread evenly over all crowns. `rounds` is how many each face gets.
pub fn leaves(world: &World, cx: i32, cz: i32, rounds: usize) -> Vec<f32> {
    let Some(chunk) = world.chunks.get(&(cx, cz)) else { return Vec::new() };
    let mut faces = Vec::new();
    for y in 1..=chunk.max_y {
        for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (x, z))) {
            let id = chunk.get(x, y, z);
            if !block::is_leaves(id) || id == block::NEEDLES && super::spruce::grown(world, [cx * 16 + x as i32, y as i32, cz * 16 + z as i32]) {
                continue;
            }
            let at = [cx * 16 + x as i32, y as i32, cz * 16 + z as i32];
            for (face, (dx, dy, dz)) in FACE_DIRS.into_iter().enumerate() {
                if world.get_block(at[0] + dx, at[1] + dy, at[2] + dz) == block::AIR {
                    faces.push((hash(at[0] * 6 + face as i32, at[1], at[2]), at, face, id));
                }
            }
        }
    }
    let mut known = Corners::new();
    faces.sort_unstable_by_key(|f| f.0);
    let faces: Vec<_> = faces.into_iter().map(|(seed, at, face, id)| (seed, crown_corners(world, &mut known, at, face), id)).collect();
    let mut out = Vec::with_capacity(faces.len() * rounds * CORNERS * super::FLOATS_PER_VERTEX);
    for round in 0..rounds as i32 {
        for (seed, corners, id) in &faces {
            // The first ones are also seen from afar, where few have to do.
            let large = (1.75 - round as f32 * 0.14).max(0.9);
            leaf(&mut out, hash(*seed as i32, round, 11), corners, *id, large);
        }
    }
    out
}

fn leaf(out: &mut Vec<f32>, seed: u32, corners: &[(V3, V3, f32); 4], id: block::Id, large: f32) {
    let (a, b) = (unit(seed, 0), unit(seed, 8));
    let more = hash(seed as i32, 5, 7);
    let between = |of: fn(&(V3, V3, f32)) -> V3| {
        let [p, q, r, s] = [0, 1, 2, 3].map(|i| of(&corners[i]));
        add(add(scale(p, (1.0 - a) * (1.0 - b)), scale(q, a * (1.0 - b))), add(scale(r, a * b), scale(s, (1.0 - a) * b)))
    };
    let normal = normalize(between(|c| c.1));
    let any = [0, 8, 16].map(|shift| unit(more, shift) - 0.5);
    let needles = id == block::NEEDLES;
    // Leaves hang a bit, twigs of spruce point outwards.
    let (sinks, long, wide) = if needles { (0.1, 0.38, 0.022) } else { (0.35, 0.34, 0.12) };
    let ahead = normalize(add(scale(normal, 0.42), add(scale(any, 1.7), [0.0, -sinks, 0.0])));
    let size = (0.75 + unit(seed, 16) * 0.6) * large;
    let root = sub(between(|c| c.0), scale(normal, 0.03));
    let side = scale(normalize(cross(ahead, normal)), wide * size);
    let tip = add(root, scale(ahead, long * size));
    let middle = add(add(root, scale(ahead, long * size * 0.45)), scale(normal, 0.02));
    // A leaf shows where it looks, or all would have the light of the crown.
    let mut looks = cross(side, ahead);
    if dot(looks, normal) < 0.0 {
        looks = scale(looks, -1.0);
    }
    let shown = normalize(add(normal, scale(normalize(looks), 0.7)));
    let (u0, v0, u1, v1) = textures::block_uv(id);
    let (u, v) = (u0 + (u1 - u0) * (0.1 + 0.7 * unit(more, 4)), v0 + (v1 - v0) * (0.1 + 0.7 * unit(more, 12)));
    let (du, dv) = ((u1 - u0) * 0.06, (v1 - v0) * 0.1);
    let light = corners[0].2 + 0.1 + unit(more, 20) * 0.22;
    let points = [(root, [0.5, 1.0], light - 0.2), (sub(middle, side), [0.0, 0.5], light), (tip, [0.5, 0.0], light), (add(middle, side), [1.0, 0.5], light)];
    let turned = dot(cross(sub(points[1].0, root), sub(tip, root)), normal) < 0.0;
    for i in if turned { [0, 2, 1, 0, 3, 2] } else { [0, 1, 2, 0, 2, 3] } {
        let (p, [s, t], light) = points[i];
        push_vertex(out, p, (-(u + du * s), v + dv * t), light, shown, block::translucency(id));
    }
}
