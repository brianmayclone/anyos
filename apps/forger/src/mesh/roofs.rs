//! Snow lying on roofs, thick in the middle and round at the edges.

use alloc::vec::Vec;

use super::{push_vertex, CHUNK_X, CHUNK_Z, FACE_LIGHT};
use crate::block;
use crate::textures;
use crate::world::World;

/// Height at a corner with this many of its four columns under snow.
const ROUND: [f32; 5] = [0.0, 0.42, 0.72, 0.9, 1.0];

pub fn build(world: &World, cx: i32, cz: i32, layers: &mut [Vec<f32>]) {
    if world.cover.level == 0 {
        return;
    }
    let (u0, v0, u1, v1) = textures::block_uv(block::SNOW);
    let uv = ((u0 + u1) * 0.5, (v0 + v1) * 0.5);
    let from = [cx * CHUNK_X as i32, cz * CHUNK_Z as i32];
    for (x, z) in (0..CHUNK_Z as i32).flat_map(|z| (0..CHUNK_X as i32).map(move |x| (from[0] + x, from[1] + z))) {
        let Some(y) = world.roof(x, z) else { continue };
        let high = world.cap(x, y, z);
        if high <= 0.0 {
            continue;
        }
        // Against a wall it lies as high as in the middle.
        let full = |dx: i32, dz: i32| world.is_solid(x + dx, y + 1, z + dz) || world.roof(x + dx, z + dz) == Some(y) && world.cap(x + dx, y, z + dz) > 0.0;
        let around: [bool; 9] = core::array::from_fn(|i| i == 4 || full(i as i32 % 3 - 1, i as i32 / 3 - 1));
        let corner: [f32; 4] = core::array::from_fn(|i| {
            let first = i % 2 + i / 2 * 3;
            let n = [0, 1, 3, 4].iter().filter(|k| around[first + **k]).count();
            (y + 1) as f32 + high * ROUND[n]
        });
        let at = |i: usize, top: bool| [(x + i as i32 % 2) as f32, if top { corner[i] } else { (y + 1) as f32 }, (z + i as i32 / 2) as f32];
        let out = &mut layers[y as usize / 16];
        let slope = [corner[0] + corner[2] - corner[1] - corner[3], 2.0, corner[0] + corner[1] - corner[2] - corner[3]];
        let normal = crate::math::normalize(slope);
        for i in [0, 3, 1, 0, 2, 3] {
            push_vertex(out, at(i, true), uv, 1.0, normal, 0.0);
        }
        // Neighbour in the ring, its two corners seen from outside, and the way.
        for (beside, [a, b], n) in [(5, [3, 1], [1.0, 0.0, 0.0]), (3, [0, 2], [-1.0, 0.0, 0.0]), (7, [2, 3], [0.0, 0.0, 1.0]), (1, [1, 0], [0.0, 0.0, -1.0])] {
            if around[beside] {
                continue;
            }
            for (i, top) in [(a, false), (b, true), (a, true), (a, false), (b, false), (b, true)] {
                push_vertex(out, at(i, top), uv, FACE_LIGHT[2], n, 0.0);
            }
        }
    }
}
