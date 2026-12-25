//! The surface of high water on land. It lies just below the ground until the
//! level rises, the shader lifts it. So no chunk has to be built again.

use alloc::vec::Vec;

use super::ground::Ground;
use super::{push_vertex, FLOATS_PER_VERTEX, CHUNK_X, CHUNK_Z};
use crate::noise::noise2d;
use crate::world::flood::{Sheet, REACH};
use crate::world::{World, SEA_LEVEL};

/// How deep it hides, and how little water is on it.
const HIDDEN: f32 = 0.05;
const THIN: f32 = 0.06;

pub fn build(world: &World, cx: i32, cz: i32, ground: &Ground, out: &mut Vec<f32>) {
    let from = [cx * CHUNK_X as i32, cz * CHUNK_Z as i32];
    // Height of the ground above the usual level at a corner of the chunk.
    let above = |x: usize, z: usize| ground.point(x, z).map_or(0.0, |c| (c.height - (SEA_LEVEL + 1) as f32).clamp(0.0, 3.0));
    // The river itself gets it too, so that foam runs on across its edge.
    for v in out.chunks_exact_mut(FLOATS_PER_VERTEX) {
        if v[3] == 1.0 && v[4] == 0.0 {
            v[3] += above((v[0] as i32 - from[0]) as usize, (v[2] as i32 - from[1]) as usize);
        }
    }
    let sheet = Sheet::new(world, from.map(|v| v - REACH), [CHUNK_X as i32 + REACH * 2, CHUNK_Z as i32 + REACH * 2]);
    for (x, z) in (0..CHUNK_Z as i32).flat_map(|z| (0..CHUNK_X as i32).map(move |x| (from[0] + x, from[1] + z))) {
        let Some(dry) = sheet.corners(x, z).filter(|c| !sheet.river(x, z) && c.iter().any(|v| *v < 1.0)) else { continue };
        // No water stops along a straight line.
        let dry: [f32; 4] = core::array::from_fn(|i| {
            let (x, z) = ((x + i as i32 % 2) as f32, (z + i as i32 / 2) as f32);
            dry[i] * (1.0 + noise2d(x * 0.31 + 7.3, z * 0.31 + 2.9) * 0.5)
        });
        // How far the ground rises above the usual bank at each corner.
        let bank: [f32; 4] = core::array::from_fn(|i| above((x - from[0]) as usize + i % 2, (z - from[1]) as usize + i / 2));
        for i in [0, 3, 1, 0, 2, 3] {
            let y = (SEA_LEVEL + 1) as f32 - HIDDEN * (dry[i] * 4.0).min(1.0);
            push_vertex(out, [(x + i as i32 % 2) as f32, y, (z + i as i32 / 2) as f32], (-1.0 - bank[i], dry[i].min(1.0)), THIN, [0.0, 1.0, 0.0], 1.0);
        }
    }
}

