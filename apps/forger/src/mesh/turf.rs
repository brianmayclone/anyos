//! Blades of grass that cover the meadows around the eye. Like the leaves
//! there are far too many for the whole land, see `render/foliage.rs`.

use super::ground::Ground;
use super::vegetation::{hash, unit};
use super::{block, push_vertex, textures, Vec, World};
use crate::math::*;

/// Blades on each block, and the corners of one.
pub const EACH: usize = 110;
pub const CORNERS: usize = 3;

/// The shader reads out of this value when a blade sinks into the ground, so
/// that none disappears all at once.
const FIRST: f32 = 0.3;
const SPAN: f32 = 0.12;

struct Spot {
    at: [i32; 3],
    seed: u32,
    /// Neighbours without grass: west, east, north, south.
    ends: [bool; 4],
    /// Meadows grow higher in some places than in others.
    tall: f32,
}

/// All blades in a chunk. Any first part of them is spread evenly.
pub fn blades(world: &World, cx: i32, cz: i32, rounds: usize) -> Vec<f32> {
    let ground = Ground::new(world, cx, cz);
    let mut spots = Vec::new();
    for (x, z) in (0..16).flat_map(|x| (0..16).map(move |z| (x, z))) {
        let Some(y) = ground.cell(x, z) else { continue };
        let at = [cx * 16 + x as i32, y, cz * 16 + z as i32];
        let above = world.get_block(at[0], y + 1, at[2]);
        if world.get_block(at[0], y, at[2]) != block::GRASS || above != block::AIR && !block::is_flower(above) {
            continue;
        }
        let grass = |dx: i32, dz: i32| (-2..=2).any(|up| world.get_block(at[0] + dx, y + up, at[2] + dz) == block::GRASS);
        let wide = crate::noise::noise2d(at[0] as f32 * 0.09, at[2] as f32 * 0.09);
        spots.push(Spot { at, seed: hash(at[0], 77, at[2]), ends: [(-1, 0), (1, 0), (0, -1), (0, 1)].map(|(x, z)| !grass(x, z)), tall: 1.0 + wide * 0.45 });
    }
    spots.sort_unstable_by_key(|s| s.seed);
    let mut out = Vec::with_capacity(spots.len() * rounds * CORNERS * super::FLOATS_PER_VERTEX);
    for round in 0..rounds {
        for (i, spot) in spots.iter().enumerate() {
            let order = (round as f32 + i as f32 / spots.len() as f32) / EACH as f32;
            blade(&mut out, &ground, spot, hash(spot.seed as i32, round as i32, 19), order);
        }
    }
    out
}

fn blade(out: &mut Vec<f32>, ground: &Ground, spot: &Spot, seed: u32, order: f32) {
    let more = hash(seed as i32, 3, 5);
    let (a, b) = (unit(seed, 0), unit(seed, 8));
    let [x, y, z] = spot.at;
    let (px, pz) = (x as f32 + a, z as f32 + b);
    let height = |dx: f32, dz: f32| ground.height(x as f32 + (a + dx).clamp(0.0, 0.99), y, z as f32 + (b + dz).clamp(0.0, 0.99));
    let base = height(0.0, 0.0);
    // Where the land is too steep the shader shows rock.
    let lean = [height(-0.1, 0.0) - height(0.1, 0.0), 0.2, height(0.0, -0.1) - height(0.0, 0.1)];
    let up = normalize(lean);
    // It gets thinner towards other ground.
    let rim = [a, 1.0 - a, b, 1.0 - b].into_iter().zip(spot.ends).filter(|(_, end)| *end).map(|(far, _)| far).fold(1.0, f32::min);
    let grows = up[1] > 0.74 && rim > unit(more, 0) * 0.55;
    let tall = if grows { (0.14 + unit(more, 8) * unit(more, 16) * 0.3) * spot.tall } else { 0.0 };
    let (sin, cos) = sin_cos(unit(seed, 16) * core::f32::consts::TAU);
    let bent = tall * (0.2 + unit(more, 4) * 0.55);
    // The first ones are also seen from afar, where few have to do.
    let first = (1.0 - order) * (1.0 - order);
    let wide = if grows { 0.008 + 0.022 * first * first * first } else { 0.0 };
    let (u0, v0, u1, v1) = textures::block_uv(block::GRASS);
    let (u, v) = (u0 + (u1 - u0) * (0.1 + 0.75 * unit(more, 12)), v0 + (v1 - v0) * (0.1 + 0.7 * unit(more, 20)));
    let (du, dv) = ((u1 - u0) * 0.02, (v1 - v0) * 0.08);
    // Lit like the ground below, or a meadow would be full of dark specks.
    let shown = normalize(add(up, [cos * 0.22, 0.0, sin * 0.22]));
    let mark = FIRST + SPAN * order;
    let light = 1.0 + unit(more, 6) * 0.35;
    for (side, high, t, light) in [(wide, 0.0, 1.0, 0.42), (-wide, 0.0, 1.0, 0.42), (0.0, tall, 0.0, light)] {
        let far = if high > 0.0 { bent } else { 0.0 };
        let p = [px + cos * far - sin * side, base + high - 0.01, pz + sin * far + cos * side];
        push_vertex(out, p, (-(u + du * t), v + dv * t), light, shown, mark);
    }
}
