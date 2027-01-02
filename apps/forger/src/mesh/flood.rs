//! The surface of high water on land. It lies just below the ground until the
//! level rises, the shader lifts it. So no chunk has to be built again.

use alloc::vec::Vec;

use super::ground::Ground;
use super::{push_vertex, FLOATS_PER_VERTEX, CHUNK_X, CHUNK_Z};
use crate::noise::noise2d;
use crate::world::flood::{Sheet, REACH};
use crate::world::{World, SEA_LEVEL};

/// How deep it hides.
const HIDDEN: f32 = 0.05;
/// Depth over which the edge of the water fades, in blocks.
const EDGE: f32 = 0.3;

/// Depth for the shader where the ground is so close: below 0 the water gets
/// clear, -0.8 is the line where it ends. `VS_WATER` and `VS_SHORE` know this.
fn thin(deep: f32) -> f32 {
    (deep / EDGE).clamp(-1.0, 1.0) * 0.8 - 0.8
}

/// How far the level sinks in a dry summer, see `Weather::rise`.
const DROUGHT: f32 = 0.35;

/// Parts along each side of a cell that the edge of the water runs through.
const PARTS: usize = 4;

/// What a corner tells about water of this depth: see `thin`. Ground that
/// reaches the level lies beyond the line, by so much that `FS_SHORE` shows no
/// foam any more. Or all of it would be white where land is flat there.
fn fading(deep: f32) -> f32 {
    thin(deep) - if deep < 0.02 { 0.25 } else { 0.0 }
}

/// Water above the ground at the corner of a column of the chunk, without the
/// waves.
fn corner_depth(ground: &Ground, x: i32, z: i32) -> Option<f32> {
    let [x, z] = [x - ground.from[0], z - ground.from[1]].map(|v| v as usize);
    ground.point(x, z).map(|c| (SEA_LEVEL + 1) as f32 - c.height)
}

/// Tell the shaders how deep the water is at a corner. Returns how far the
/// ground rises above it.
fn mark(v: &mut [f32], deep: f32) -> f32 {
    let above = (-deep).clamp(0.0, 3.0);
    if deep < EDGE {
        v[5] = fading(deep);
        v[3] = 1.0 + above;
    } else if deep < 1.0 {
        // The land already lies well below, foam comes further out.
        v[3] = 0.0;
        v[5] = deep * 0.125;
    }
    above
}

/// Water above the ground within a cell. Only where it ends there:
/// everywhere else the corners tell enough.
fn shallow(ground: &Ground, x: i32, z: i32) -> Option<[[f32; PARTS + 1]; PARTS + 1]> {
    let top = (SEA_LEVEL + 1) as f32;
    // Beside a step there is no slope, but the corners may still have a height.
    let [cx, cz] = [x.rem_euclid(CHUNK_X as i32) as usize, z.rem_euclid(CHUNK_Z as i32) as usize];
    let corner = |a: usize, b: usize| ground.point(cx + a, cz + b).map(|c| c.height);
    let plain = |u: f32, v: f32| Some((corner(0, 0)? * (1.0 - u) + corner(1, 0)? * u) * (1.0 - v) + (corner(0, 1)? * (1.0 - u) + corner(1, 1)? * u) * v);
    let deep = |a: usize, b: usize| {
        let [u, v] = [a, b].map(|k| k as f32 / PARTS as f32);
        ground.sloping(x, z, [u, v]).or_else(|| plain(u, v)).map(|h| top - h)
    };
    let ends = [deep(0, 0)?, deep(PARTS, 0)?, deep(0, PARTS)?, deep(PARTS, PARTS)?];
    if ends.iter().all(|d| *d >= EDGE + DROUGHT) || ends.iter().all(|d| *d < 0.02) {
        return None;
    }
    Some(core::array::from_fn(|b| core::array::from_fn(|a| deep(a, b).unwrap_or(0.0))))
}

/// Cut the cells at the shore into parts, so that the water thins out as the
/// ground rises and its edge does not jump from one block to the next.
fn refine(ground: &Ground, out: &mut Vec<f32>) {
    const N: usize = FLOATS_PER_VERTEX;
    type Vertex = [f32; FLOATS_PER_VERTEX];
    let level = (SEA_LEVEL + 1) as f32;
    let mut fine: Vec<f32> = Vec::new();
    let mut kept = 0;
    for first in (0..out.len()).step_by(N * 6) {
        let quad = &out[first..first + N * 6];
        // Only the surface of the river and the flood plain, no falls, no basins.
        if quad.chunks_exact(N).any(|v| v[4] > 1.0 || v[7] < 0.9 || (v[1] - level).abs() > HIDDEN * 1.5) {
            continue;
        }
        let side = |k: usize| quad.chunks_exact(N).fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v[k]), b.max(v[k])));
        let ((x0, x1), (z0, z1)) = (side(0), side(2));
        let corner = |x: f32, z: f32| -> Option<Vertex> { quad.chunks_exact(N).find(|v| v[0] == x && v[2] == z)?.try_into().ok() };
        let (Some(a), Some(b), Some(c), Some(d)) = (corner(x0, z0), corner(x1, z0), corner(x0, z1), corner(x1, z1)) else { continue };
        let cells = || (z0 as i32..z1 as i32).flat_map(move |z| (x0 as i32..x1 as i32).map(move |x| (x, z)));
        if !cells().any(|(x, z)| shallow(ground, x, z).is_some()) {
            continue;
        }
        let at = |x: f32, z: f32| -> Vertex {
            let (u, v) = ((x - x0) / (x1 - x0), (z - z0) / (z1 - z0));
            core::array::from_fn(|i| (a[i] * (1.0 - u) + b[i] * u) * (1.0 - v) + (c[i] * (1.0 - u) + d[i] * u) * v)
        };
        fine.extend_from_slice(&out[kept..first]);
        kept = first + N * 6;
        // The flood plain is marked by its sign, see `VS_SHORE`.
        let land = a[3] < 0.0;
        for (x, z) in cells() {
            let depths = shallow(ground, x, z);
            let parts = if depths.is_some() { PARTS } else { 1 };
            let point = |i: usize, j: usize| {
                let [px, pz] = [(x, i), (z, j)].map(|(from, part)| from as f32 + part as f32 / parts as f32);
                let mut v = at(px, pz);
                (v[0], v[2]) = (px, pz);
                if let Some(deep) = depths.map(|d| d[j][i]).or_else(|| corner_depth(ground, x + i as i32, z + j as i32)) {
                    let above = mark(&mut v, deep);
                    if land {
                        v[3] = -1.0 - above;
                    }
                }
                v
            };
            for (i, j) in (0..parts).flat_map(|j| (0..parts).map(move |i| (i, j))) {
                for (a, b) in [(0, 0), (1, 1), (1, 0), (0, 0), (0, 1), (1, 1)] {
                    fine.extend_from_slice(&point(i + a, j + b));
                }
            }
        }
    }
    if kept > 0 {
        fine.extend_from_slice(&out[kept..]);
        *out = fine;
    }
}

/// The same shallow edge on the near mesh and distant regions. Only the
/// near mesh needs the extra flood plain beyond the normal water level.
pub fn build(world: &World, cx: i32, cz: i32, ground: &Ground, far: bool, out: &mut Vec<f32>) {
    let from = [cx * CHUNK_X as i32, cz * CHUNK_Z as i32];
    // Height of the ground above the usual level at a corner of the chunk.
    let above = |x: usize, z: usize| ground.point(x, z).map_or(0.0, |c| (c.height - (SEA_LEVEL + 1) as f32).clamp(0.0, 3.0));
    // Water above the ground at a corner, without the waves.
    let deep = |x: usize, z: usize| ground.point(x, z).map(|c| (SEA_LEVEL + 1) as f32 - c.height);
    // The river itself gets it too, so that foam runs on across its edge.
    for v in out.chunks_exact_mut(FLOATS_PER_VERTEX) {
        let (x, z) = ((v[0] as i32 - from[0]) as usize, (v[2] as i32 - from[1]) as usize);
        if v[4] != 0.0 {
            continue;
        }
        match deep(x, z) {
            Some(deep) => {
                mark(v, deep);
            }
            // Beside a wall nothing tells how deep it is. It must not count as
            // thin, or it would be gone as soon as the level sinks.
            None => v[5] = v[5].max(0.1),
        }
    }
    if far {
        return;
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
            let (a, b) = ((x - from[0]) as usize + i % 2, (z - from[1]) as usize + i / 2);
            let light = fading(deep(a, b).unwrap_or(0.0));
            push_vertex(out, [(x + i as i32 % 2) as f32, y, (z + i as i32 / 2) as f32], (-1.0 - bank[i], dry[i].min(1.0)), light, [0.0, 1.0, 0.0], 1.0);
        }
    }
    refine(ground, out);
}
