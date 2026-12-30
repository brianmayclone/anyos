//! Broad-leaved trees from afar: one lumpy ball of leaves for each trunk
//! instead of the faces of all its blocks.

use super::vegetation::{hash, tree_column, unit, RING};
use super::{block, push_vertex, textures, Vec, World};
use crate::math::*;

/// Farthest leaves from their trunk.
const REACH: i32 = 2;
/// The highest wood of the tree in this column, if its leaves are around `y`.
fn crown(world: &World, x: i32, y: i32, z: i32) -> Option<i32> {
    let wood = (-3..=2).find(|up| world.get_block(x, y + up, z) == block::WOOD_LOG)?;
    let (_, top) = tree_column(world, x, y + wood, z)?;
    (world.get_block(x, top, z) == block::LEAVES && (-3..=2).contains(&(y - top))).then_some(top)
}

/// Whether these leaves are part of a tree with a trunk.
pub fn grown(world: &World, [x, y, z]: [i32; 3]) -> bool {
    (0..25).any(|i| crown(world, x + i % 5 - REACH, y, z + i / 5 - REACH).is_some())
}

/// All trees whose trunk is in this chunk.
pub fn build(out: &mut Vec<f32>, world: &World, cx: i32, cz: i32) {
    let Some(chunk) = world.chunks.get(&(cx, cz)) else { return };
    for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (x, z))) {
        for y in 2..=chunk.max_y {
            if chunk.get(x, y, z) != block::LEAVES || chunk.get(x, y - 1, z) != block::WOOD_LOG {
                continue;
            }
            let at = [cx * 16 + x as i32, y as i32, cz * 16 + z as i32];
            if crown(world, at[0], at[1], at[2]).is_some() {
                let from = out.len();
                ball(out, world, at);
                super::distant::root(&mut out[from..], at[0], at[2]);
            }
        }
    }
}

/// How far the leaves go from the middle in one direction.
fn extent(world: &World, [x, y, z]: [i32; 3], [dx, dy, dz]: V3) -> f32 {
    let mut far = 0.6;
    for i in 1..=6 {
        let r = i as f32 * 0.5;
        let cell = |v: i32, d: f32| floor(v as f32 + 0.5 + d * r);
        if !matches!(world.get_block(cell(x, dx), cell(y, dy), cell(z, dz)), block::LEAVES | block::WOOD_LOG) {
            break;
        }
        far = r + 0.3;
    }
    far
}

fn ball(out: &mut Vec<f32>, world: &World, at: [i32; 3]) {
    let seed = hash(at[0], at[1], at[2]);
    let (u0, v0, u1, v1) = textures::block_uv(block::LEAVES);
    let middle = [at[0] as f32 + 0.5, at[1] as f32 + 0.5, at[2] as f32 + 0.5];
    // Below, two rings, and above: height and width of each.
    const ROWS: [[f32; 2]; 4] = [[-0.86, 0.5], [-0.25, 0.97], [0.45, 0.89], [0.9, 0.44]];
    let point = |row: usize, i: usize| {
        let ([up, wide], [a, b]) = (ROWS[row], RING[i % 8]);
        let d = [a * wide, up, b * wide];
        let own = hash(seed as i32, row as i32, (i % 8) as i32);
        let r = extent(world, at, d) * (0.84 + unit(own, 0) * 0.32);
        let light = 0.84 + up * 0.24 + unit(own, 8) * 0.14;
        (add(middle, scale(d, r)), d, light, (-(u0 + (u1 - u0) * (0.1 + 0.8 * unit(own, 16))), v0 + (v1 - v0) * (0.1 + 0.8 * unit(own, 4))))
    };
    let end = |up: f32| {
        let d = [0.0, up, 0.0];
        (add(middle, scale(d, extent(world, at, d))), d, 0.84 + up * 0.24, (-(u0 + u1) * 0.5, (v0 + v1) * 0.5))
    };
    let mut face = |a, b, c| {
        for (p, normal, light, uv) in [a, b, c] {
            push_vertex(out, p, uv, light, normal, block::translucency(block::LEAVES));
        }
    };
    for i in 0..8 {
        for row in 0..3 {
            let [a, b, c, d] = [point(row, i), point(row + 1, i), point(row + 1, i + 1), point(row, i + 1)];
            face(a, b, c);
            face(a, c, d);
        }
        face(end(1.0), point(3, i + 1), point(3, i));
        face(end(-1.0), point(0, i), point(0, i + 1));
    }
}
