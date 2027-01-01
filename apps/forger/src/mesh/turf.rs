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

/// Ferns below trees and clumps of high grass on meadows, for strong cards.
/// They are made of the same blades in another order and cost nothing more.
static UNDERGROWTH: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Returns what it was before.
pub fn undergrowth(yes: bool) -> bool {
    UNDERGROWTH.swap(yes, core::sync::atomic::Ordering::Relaxed)
}

#[derive(Clone, Copy, PartialEq)]
enum Growth {
    Meadow,
    /// Below trees only some grass finds light.
    Sparse,
    Fern,
    Clump,
}

/// What grows at a place.
fn growth(world: &World, [x, y, z]: [i32; 3], seed: u32, free: bool, rich: bool) -> Growth {
    // The old shore stays as it is.
    let near = |c: crate::land::cove::Cove| (x - c.pos[0]).abs() < 48 && (z - c.pos[2]).abs() < 48;
    if !rich || world.lines.cove().is_some_and(near) {
        return Growth::Meadow;
    }
    let below = (y + 2..y + 15).any(|up| block::is_leaves(world.get_block(x, up, z)));
    let group = crate::noise::noise2d(x as f32 * 0.17 + 31.0, z as f32 * 0.17);
    let luck = unit(seed, 11);
    match below {
        true if free && luck < 0.16 + 0.5 * group => Growth::Fern,
        true => Growth::Sparse,
        false if free && luck < 0.02 + 0.45 * (group - 0.15).max(0.0) => Growth::Clump,
        false => Growth::Meadow,
    }
}

struct Spot {
    growth: Growth,
    at: [i32; 3],
    seed: u32,
    /// Neighbours without grass: west, east, north, south.
    ends: [bool; 4],
    /// Meadows grow higher in some places than in others.
    tall: f32,
}

/// All blades in a chunk. Any first part of them is spread evenly.
pub fn blades(world: &World, cx: i32, cz: i32, rounds: usize) -> Vec<f32> {
    grow(world, cx, cz, rounds, UNDERGROWTH.load(core::sync::atomic::Ordering::Relaxed))
}

/// `rich` is with undergrowth.
pub fn grow(world: &World, cx: i32, cz: i32, rounds: usize, rich: bool) -> Vec<f32> {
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
        let seed = hash(at[0], 77, at[2]);
        spots.push(Spot { growth: growth(world, at, seed, above == block::AIR, rich), at, seed, ends: [(-1, 0), (1, 0), (0, -1), (0, 1)].map(|(x, z)| !grass(x, z)), tall: 1.0 + wide * 0.45 });
    }
    spots.sort_unstable_by_key(|s| s.seed);
    let mut out = Vec::with_capacity(spots.len() * rounds * CORNERS * super::FLOATS_PER_VERTEX);
    for round in 0..rounds {
        for (i, spot) in spots.iter().enumerate() {
            let order = (round as f32 + i as f32 / spots.len() as f32) / EACH as f32;
            let seed = hash(spot.seed as i32, round as i32, 19);
            match spot.growth {
                Growth::Fern => leaflet(&mut out, &ground, spot, round, order),
                Growth::Clump if round % 5 != 0 => stalk(&mut out, &ground, spot, seed, order),
                _ => blade(&mut out, &ground, spot, seed, order),
            }
        }
    }
    out
}

/// Fronds of a fern, and leaflets along both sides of each.
const FRONDS: usize = 7;
const PAIRS: usize = 8;

/// One leaflet of a fern. Any first part of them is spread over the plant.
fn leaflet(out: &mut Vec<f32>, ground: &Ground, spot: &Spot, round: usize, order: f32) {
    let [x, y, z] = spot.at;
    let (cx, cz) = (0.35 + 0.3 * unit(spot.seed, 0), 0.35 + 0.3 * unit(spot.seed, 8));
    let root = [x as f32 + cx, ground.height(x as f32 + cx, y, z as f32 + cz) - 0.01, z as f32 + cz];
    let at = (round * 37 + 5) % EACH;
    let (frond, pair, side) = (at / (2 * PAIRS), at % (2 * PAIRS) / 2, if at % 2 == 0 { 1.0 } else { -1.0 });
    let own = hash(spot.seed as i32, frond as i32, 41);
    let turn = (frond as f32 + 0.7 * unit(own, 0)) * core::f32::consts::TAU / FRONDS as f32;
    let (sin, cos) = sin_cos(turn);
    let long = 0.58 + 0.42 * unit(own, 8);
    // It rises from the middle and hangs over at its end.
    let rib = |t: f32| {
        let (off, up) = (long * t * (0.55 + 0.4 * t), long * (1.55 * t - 1.05 * t * t));
        [root[0] + cos * off, root[1] + up, root[2] + sin * off]
    };
    let t = (pair as f32 + 1.0) / (PAIRS as f32 + 0.4);
    let reach = long * 0.34 * (0.25 + 1.5 * t).min(1.0) * (1.08 - t);
    let (from, to) = (rib(t - 0.055), rib(t + 0.055));
    let middle = rib(t);
    let tip = [
        middle[0] + (cos * 0.45 - sin * side) * reach,
        middle[1] - 0.16 * reach,
        middle[2] + (sin * 0.45 + cos * side) * reach,
    ];
    let (u0, v0, u1, v1) = textures::block_uv(block::GRASS);
    let (u, v) = (u0 + (u1 - u0) * (0.1 + 0.75 * unit(own, 12)), v0 + (v1 - v0) * (0.1 + 0.7 * unit(own, 20)));
    let shown = normalize([cos * 0.35 * t - sin * side * 0.15, 1.0, sin * 0.35 * t + cos * side * 0.15]);
    let light = 0.62 + 0.45 * t;
    for (p, light) in [(from, light * 0.8), (to, light * 0.8), (tip, light * 1.15)] {
        push_vertex(out, p, (-u, v), light, shown, FIRST + SPAN * order);
    }
}

/// A blade of a clump of high grass.
fn stalk(out: &mut Vec<f32>, ground: &Ground, spot: &Spot, seed: u32, order: f32) {
    let [x, y, z] = spot.at;
    let more = hash(seed as i32, 3, 5);
    let (sin, cos) = sin_cos(unit(seed, 16) * core::f32::consts::TAU);
    let off = 0.20 * unit(more, 0);
    let (px, pz) = (x as f32 + 0.5 + cos * off, z as f32 + 0.5 + sin * off);
    let tall = (0.38 + 0.40 * unit(spot.seed, 4)) * (0.5 + 0.6 * unit(more, 8));
    let bent = tall * (0.10 + 0.55 * unit(more, 4) * unit(more, 12));
    let (u0, v0, u1, v1) = textures::block_uv(block::GRASS);
    let (u, v) = (u0 + (u1 - u0) * (0.1 + 0.75 * unit(more, 12)), v0 + (v1 - v0) * (0.1 + 0.7 * unit(more, 20)));
    let base = ground.height(px, y, pz);
    let shown = normalize([cos * 0.3, 1.0, sin * 0.3]);
    let wide = 0.011 + 0.007 * (1.0 - order);
    for (side, high, far, light) in [(wide, 0.0, 0.0, 0.34), (-wide, 0.0, 0.0, 0.34), (0.0, tall, bent, 1.15 + 0.35 * unit(more, 6))] {
        let p = [px + cos * far - sin * side, base + high - 0.01, pz + sin * far + cos * side];
        push_vertex(out, p, (-u, v), light, shown, FIRST + SPAN * order);
    }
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
    let thin = spot.growth == Growth::Sparse && unit(more, 20) < 0.62;
    let grows = !thin && up[1] > 0.74 && rim > unit(more, 0) * 0.55;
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
