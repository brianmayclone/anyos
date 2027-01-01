//! Snow lying on roofs, thick in the middle and round at the edges.

use alloc::vec::Vec;

use super::{push_vertex, shingles, CHUNK_X, CHUNK_Z, FACE_LIGHT};
use crate::block;
use crate::textures;
use crate::world::World;

/// Snow on shingles lies above their thick ends.
const OVER: f32 = 0.09;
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
        // On a slope it follows the shingles.
        let slope = shingles::pitch(world, x, z).filter(|p| p.y == y);
        let onto = |s: f32, r: f32| slope.map_or(1.0, |p| p.at(if p.axis == 0 { s } else { r })) + y as f32;
        let goes = |dx: i32, dz: i32| slope.is_some_and(|p| (if p.axis == 0 { dz } else { dx }) == 0 && shingles::pitch(world, x + dx, z + dz).is_some_and(|b| b.axis == p.axis && (b.y - y).abs() == 1) && world.roof(x + dx, z + dz).is_some_and(|t| world.cap(x + dx, t, z + dz) > 0.0));
        // Against a wall it lies as high as in the middle.
        let full = |dx: i32, dz: i32| (slope.is_none() && world.is_solid(x + dx, y + 1, z + dz)) || goes(dx, dz) || world.roof(x + dx, z + dz) == Some(y) && world.cap(x + dx, y, z + dz) > 0.0;
        let around: [bool; 9] = core::array::from_fn(|i| i == 4 || full(i as i32 % 3 - 1, i as i32 / 3 - 1));
        let corner: [f32; 4] = core::array::from_fn(|i| {
            let first = i % 2 + i / 2 * 3;
            let n = [0, 1, 3, 4].iter().filter(|k| around[first + **k]).count();
            // No edge of snow is quite straight. All columns around agree.
            let (a, b) = (x + i as i32 % 2, z + i as i32 / 2);
            let n2 = (a.wrapping_mul(0x2F0B_4C47) ^ b.wrapping_mul(0x5D58_8B65)) as u32;
            let heaped = 0.84 + 0.30 * (n2.wrapping_mul(0x9E37_79B9) >> 24) as f32 / 255.0;
            high * ROUND[n] * if n < 4 { heaped } else { 1.0 }
        });
        let thick = |s: f32, r: f32| {
            let along = |i: usize| corner[i] + (corner[i + 1] - corner[i]) * s;
            along(0) + (along(2) - along(0)) * r
        };
        let out = &mut layers[y as usize / 16];
        // A ridge is a bend in the middle, so there it takes two pieces.
        let bend = slope.filter(|p| p.high[2] != (p.high[0] + p.high[1]) * 0.5).map(|p| p.axis);
        let halves = |axis| if bend == Some(axis) { &[[0.0, 0.5], [0.5, 1.0]][..] } else { &[[0.0, 1.0]][..] };
        for (&[x0, x1], &[z0, z1]) in halves(0).iter().flat_map(|a| halves(2).iter().map(move |b| (a, b))) {
            let at = |i: usize, top: bool| {
                let (s, r) = ([x0, x1][i % 2], [z0, z1][i / 2]);
                [x as f32 + s, onto(s, r) + if top { slope.map_or(0.0, |_| OVER) + thick(s, r) } else { 0.0 }, z as f32 + r]
            };
            let tall: [f32; 4] = core::array::from_fn(|i| at(i, true)[1]);
            let normal = crate::math::normalize([(tall[0] + tall[2] - tall[1] - tall[3]) / (x1 - x0), 2.0, (tall[0] + tall[1] - tall[2] - tall[3]) / (z1 - z0)]);
            // Towards an open side it bends down, so the light finds no sharp edge.
            let round = |i: usize| {
                let (s, r) = ([x0, x1][i % 2], [z0, z1][i / 2]);
                let side = |at: f32, low: usize, high: usize| if at == 0.0 && !around[low] { -0.75 } else if at == 1.0 && !around[high] { 0.75 } else { 0.0 };
                crate::math::normalize([normal[0] + side(s, 3, 5), normal[1], normal[2] + side(r, 1, 7)])
            };
            for i in [0, 3, 1, 0, 2, 3] {
                push_vertex(out, at(i, true), uv, 1.0, round(i), 0.0);
            }
            // Neighbour in the ring, its two corners seen from outside, the way,
            // and whether this piece reaches there.
            for (beside, [a, b], n, rim) in [(5, [3, 1], [1.0, 0.0, 0.0], x1 == 1.0), (3, [0, 2], [-1.0, 0.0, 0.0], x0 == 0.0), (7, [2, 3], [0.0, 0.0, 1.0], z1 == 1.0), (1, [1, 0], [0.0, 0.0, -1.0], z0 == 0.0)] {
                if around[beside] || !rim {
                    continue;
                }
                for (i, top) in [(a, false), (b, true), (a, true), (a, false), (b, false), (b, true)] {
                    push_vertex(out, at(i, top), uv, if top { 1.0 } else { FACE_LIGHT[2] }, if top { round(i) } else { n }, 0.0);
                }
            }
        }
    }
}
