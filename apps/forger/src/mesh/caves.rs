//! What grows and hangs in caves: dripstone, ice, crystals, ferns, mushrooms,
//! old bones and falling water.

use super::crops::blade;
use super::devices::beam;
use super::vegetation::{hash, unit};
use super::{push_vertex, textures, Vec, World};
use crate::block::{self, *};
use crate::math::*;
use crate::physics::Cell;

/// Tell still water how little of the sky gets to it.
pub(super) fn darken(sky: Option<&super::skylight::Sky>, water: &mut [f32]) {
    let Some(sky) = sky else { return };
    for v in water.chunks_exact_mut(super::FLOATS_PER_VERTEX).filter(|v| v[4] == 2.0) {
        v[4] += 1.0 - sky.at([v[0], v[1], v[2]], [0.0, 1.0, 0.0]).clamp(0.0, 1.0);
    }
}

/// Corners around a stone.
const SIDES: usize = 7;
/// Marks light of its own, like the fire in a generator.
const SHINES: f32 = 2.18;

/// A round piece between two rings, with its share of the material.
fn ring(out: &mut Vec<f32>, [a, b]: [(V3, f32); 2], [va, vb]: [f32; 2], tile: block::Id, light: f32, polish: f32) {
    let (u0, v0, u1, v1) = textures::block_uv(tile);
    let lean = (a.1 - b.1) / length(sub(b.0, a.0)).max(0.01);
    for i in 0..SIDES {
        for (next, upper) in [(0, false), (0, true), (1, true), (0, false), (1, true), (1, false)] {
            let ((at, r), v) = if upper { (b, vb) } else { (a, va) };
            let part = (i + next) as f32 / SIDES as f32;
            let (s, c) = sin_cos(part * core::f32::consts::TAU);
            let n = normalize([c, lean, s]);
            push_vertex(out, add(at, [c * r, 0.0, s * r]), (-(u0 + (u1 - u0) * part), v0 + (v1 - v0) * v), light, n, polish);
        }
    }
}

/// Where a cell is in a row of its kind: cells before it and all of them.
fn place(world: &World, [x, y, z]: Cell, way: i32) -> (i32, i32) {
    let id = world.seen(x, y, z);
    let count = |way: i32| (1..12).take_while(|d| world.seen(x, y + d * way, z) == id).count() as i32;
    let before = count(-way);
    (before, before + 1 + count(way))
}

/// A stone that gets thinner to its tip. `way` is where that points.
fn cone(out: &mut Vec<f32>, foot: V3, way: f32, long: f32, wide: f32, [from, to]: [f32; 2], tile: block::Id, seed: u32) {
    const PIECES: usize = 3;
    let radius = |t: f32| {
        let wave = unit(seed ^ ((t * 7.0) as u32).wrapping_mul(0x9E37), 4) * 0.2 + 0.9;
        // A broad foot, a slim body and a round tip.
        wide * (0.06 + 0.94 * (1.0 - t) * (0.62 + 0.38 * (1.0 - t))) * wave * if t >= 1.0 { 0.0 } else { 1.0 }
    };
    let lean = [(unit(seed, 3) - 0.5) * 0.1, (unit(seed, 11) - 0.5) * 0.1];
    let at = |h: f32| {
        let t = (h / long).min(1.0);
        (add(foot, [lean[0] * h, way * h.min(long), lean[1] * h]), radius(t))
    };
    for i in 0..PIECES {
        let h = |i: usize| from + (to - from) * i as f32 / PIECES as f32;
        let (a, b) = (h(i), h(i + 1));
        if a >= long {
            break;
        }
        // Upper rings are always the higher ones, so the skin looks outwards.
        let (low, high) = if way > 0.0 { (a, b) } else { (b, a) };
        // Nothing of the tile beside it may show.
        let v = |h: f32| if way > 0.0 { 1.0 - h + from } else { h - from }.clamp(0.0, 1.0);
        ring(out, [at(low), at(high)], [v(low), v(high)], tile, 0.95, if tile == CAVE_ICE { -0.6 } else { 0.0 });
    }
}

/// Stones and ice that hang or stand, over several cells.
fn dripstone(out: &mut Vec<f32>, world: &World, cell: Cell, id: block::Id) {
    let [x, y, z] = cell;
    let way = if id == STALAGMITE { 1 } else { -1 };
    let (before, all) = place(world, cell, way);
    let tile = if id == ICICLE { CAVE_ICE } else { FLOWSTONE };
    let own = hash(x, 0, z);
    let root = if way > 0 { y - before } else { y + before + 1 };
    let wide = match id {
        ICICLE => 0.09 + all as f32 * 0.035,
        STALAGMITE => 0.2 + all as f32 * 0.07,
        _ => 0.14 + all as f32 * 0.06,
    } * (0.8 + unit(own, 6) * 0.4);
    // It reaches a little into the rock that holds it.
    let foot = [x as f32 + 0.38 + unit(own, 0) * 0.24, root as f32 - way as f32 * 0.06, z as f32 + 0.38 + unit(own, 8) * 0.24];
    let long = all as f32 - 0.05 - unit(own, 13) * 0.45;
    cone(out, foot, way as f32, long, wide, [before as f32, before as f32 + 1.06], tile, own);
    if before == 0 {
        for i in 0..2 + own % 3 {
            let near = hash(x, i as i32 + 1, z);
            let (dx, dz) = ((unit(near, 0) - 0.5) * 0.74, (unit(near, 8) - 0.5) * 0.74);
            let at = [x as f32 + 0.5 + dx, foot[1], z as f32 + 0.5 + dz];
            cone(out, at, way as f32, 0.2 + unit(near, 16) * 0.5, wide * (0.3 + unit(near, 5) * 0.3), [0.0, 0.76], tile, near);
        }
    }
}

/// Where stones from above and from below have met.
fn column(out: &mut Vec<f32>, world: &World, cell: Cell) {
    let [x, y, z] = cell;
    let (before, all) = place(world, cell, 1);
    let own = hash(x, 0, z);
    let at = |h: f32| {
        let k = h / all as f32 * 2.0 - 1.0;
        let wave = unit(own ^ ((h * 3.0) as u32).wrapping_mul(77), 4) * 0.06;
        let r = 0.2 + unit(own, 6) * 0.06 + 0.2 * k * k + wave;
        ([x as f32 + 0.5, (y - before) as f32 + h, z as f32 + 0.5], r)
    };
    for i in 0..3 {
        let (a, b) = (before as f32 + i as f32 / 3.0, before as f32 + (i + 1) as f32 / 3.0);
        ring(out, [at(a), at(b)], [1.0 - i as f32 / 3.0, 1.0 - (i + 1) as f32 / 3.0], FLOWSTONE, 0.95, 0.0);
    }
}

/// One piece of a prism with six flat sides.
fn facets(out: &mut Vec<f32>, [a, b]: [(V3, f32); 2], [va, vb]: [f32; 2]) {
    let (u0, v0, u1, v1) = textures::block_uv(CRYSTAL);
    for i in 0..6 {
        let way = |k: usize| sin_cos((k as f32 / 6.0 + 0.04) * core::f32::consts::TAU);
        let at = |(p, r): (V3, f32), k: usize| add(p, [way(k).1 * r, 0.0, way(k).0 * r]);
        let ((s0, c0), (s1, c1)) = (way(i), way(i + 1));
        let lean = (a.1 - b.1) / length(sub(b.0, a.0)).max(0.01);
        // Flat sides, each with its own light.
        let n = normalize([c0 + c1, lean * 2.0, s0 + s1]);
        let light = 0.98 + (i % 3) as f32 * 0.16;
        for (next, upper) in [(0, false), (0, true), (1, true), (0, false), (1, true), (1, false)] {
            let (ring, v) = if upper { (b, vb) } else { (a, va) };
            push_vertex(out, at(ring, i + next), (-(u0 + (u1 - u0) * (0.1 + 0.4 * next as f32)), v0 + (v1 - v0) * v), light, n, -0.6);
        }
    }
}

/// A leaning prism with a sharp end.
fn prism(out: &mut Vec<f32>, foot: V3, tip: V3, wide: f32, ends: bool) {
    if !ends {
        let (low, high) = if tip[1] > foot[1] { (foot, tip) } else { (tip, foot) };
        return facets(out, [(low, wide), (high, wide)], [1.0, 0.0]);
    }
    let neck = add(foot, scale(sub(tip, foot), 0.84));
    if tip[1] > foot[1] {
        facets(out, [(foot, wide), (neck, wide * 0.92)], [1.0, 0.2]);
        facets(out, [(neck, wide * 0.92), (tip, 0.0)], [0.2, 0.0]);
    } else {
        facets(out, [(neck, wide * 0.92), (foot, wide)], [0.2, 1.0]);
        facets(out, [(tip, 0.0), (neck, wide * 0.92)], [0.0, 0.2]);
    }
}

fn crystals(out: &mut Vec<f32>, world: &World, cell: Cell) {
    let [x, y, z] = cell;
    let hangs = world.seen(x, y + 1, z) == CRYSTAL && !block::is_solid(world.seen(x, y - 1, z)) || block::is_solid(world.seen(x, y + 1, z)) && !block::is_solid(world.seen(x, y - 1, z));
    let (foot, way) = if hangs { (y as f32 + 1.05, -1.0) } else { (y as f32 - 0.05, 1.0) };
    // The large one goes on through all cells of its row.
    let next = world.seen(x, y + way as i32, z) == CRYSTAL;
    let pillar = hash(x, 0, z);
    let lean = [(unit(pillar, 3) - 0.5) * 0.12, (unit(pillar, 11) - 0.5) * 0.12];
    let axis = |h: f32| [x as f32 + 0.5 + lean[0] * (h - y as f32), h, z as f32 + 0.5 + lean[1] * (h - y as f32)];
    let straight = |h: f32| if next || world.seen(x, y - way as i32, z) == CRYSTAL { [x as f32 + 0.5, h, z as f32 + 0.5] } else { axis(h) };
    prism(out, straight(foot), straight(foot + way * if next { 1.0 } else { 0.95 }), 0.2 + unit(pillar, 6) * 0.1, !next);
    // Small ones only stand around its foot.
    let foremost = world.seen(x, y - way as i32, z) != CRYSTAL;
    for i in 0..if foremost { 5 } else { 0 } {
        let own = hash(x, y * 8 + i, z);
        let side = |shift: u32| unit(own, shift) - 0.5;
        let at = [x as f32 + 0.5 + side(0) * 0.4, foot, z as f32 + 0.5 + side(8) * 0.4];
        prism(out, at, add(at, [side(3) * 0.8, way * (0.35 + unit(own, 16) * 0.55), side(11) * 0.8]), 0.06 + unit(own, 5) * 0.08, true);
    }
}

fn bones(out: &mut Vec<f32>, [x, y, z]: Cell) {
    let own = hash(x, y, z);
    let at = |a: f32, h: f32, b: f32| [x as f32 + a, y as f32 + h, z as f32 + b];
    for i in 0..4 {
        let n = hash(x + i, y, z * 3 - i);
        let (s, c) = sin_cos(unit(n, 0) * 6.28);
        let (a, b) = (0.25 + unit(n, 8) * 0.5, 0.25 + unit(n, 16) * 0.5);
        let long = 0.12 + unit(n, 4) * 0.12;
        let ends = [at(a - c * long, 0.012, b - s * long), at(a + c * long, 0.03, b + s * long)];
        beam(out, ends[0], ends[1], 0.018, 0.034, textures::WOOL);
        for e in ends {
            beam(out, sub(e, [s * 0.03, 0.0, -c * 0.03]), add(e, [s * 0.03, 0.001, -c * 0.03]), 0.022, 0.046, textures::WOOL);
        }
    }
    if own % 3 == 0 {
        // A skull with two dark holes.
        let (a, b) = (0.35 + unit(own, 3) * 0.3, 0.35 + unit(own, 11) * 0.3);
        let shape = [(0.0, 0.05), (0.05, 0.1), (0.13, 0.11), (0.19, 0.06), (0.21, 0.0)];
        for w in shape.windows(2) {
            ring(out, [(at(a, w[0].0, b), w[0].1), (at(a, w[1].0, b), w[1].1)], [0.9, 0.5], textures::WOOL, 0.95, 0.0);
        }
        beam(out, at(a, 0.02, b + 0.06), at(a, 0.0, b + 0.21), 0.05, 0.08, textures::WOOL);
        for side in [-0.045, 0.045] {
            beam(out, at(a + side, 0.09, b + 0.08), at(a + side, 0.09, b + 0.108), 0.022, 0.036, textures::DARK);
        }
    }
}

fn fern(out: &mut Vec<f32>, [x, y, z]: Cell) {
    let own = hash(x, y, z);
    let foot = [x as f32 + 0.5, y as f32 - 0.02, z as f32 + 0.5];
    let count = 6 + own % 3;
    for i in 0..count {
        let n = hash(x + i as i32, y, z - i as i32);
        let (s, c) = sin_cos((i as f32 + unit(n, 0) * 0.6) / count as f32 * core::f32::consts::TAU);
        let (long, tall) = (0.38 + unit(n, 8) * 0.22, 0.42 + unit(n, 16) * 0.24);
        // Up, over and down again.
        let at = |t: f32| add(foot, [c * long * t, tall * (t * 2.1 - t * t * 1.35), s * long * t]);
        let side = [-s, 0.0, c];
        for k in 0..4 {
            let (a, b) = (k as f32 / 4.0, (k + 1) as f32 / 4.0);
            blade(out, at(a), at(b), side, [0.012, 0.008], [0.5 + a * 0.4, 0.5 + b * 0.4], GRASS);
            for way in [-1.0, 1.0] {
                // Leaflets get shorter to the tip.
                let leaf = add(at(b), add(scale(side, way * 0.15 * (1.08 - b)), [c * 0.04, -0.02, s * 0.04]));
                blade(out, at(a + 0.1), leaf, [c, 0.0, s], [0.03, 0.006], [0.6 + a * 0.4, 0.95], GRASS);
            }
        }
    }
}

pub fn glowcaps(out: &mut Vec<f32>, [x, y, z]: Cell) {
    let own = hash(x, y, z);
    for i in 0..3 + own % 3 {
        let n = hash(x - i as i32, y + 3, z + i as i32 * 5);
        let near = if i == 0 { 0.1 } else { 0.62 };
        let at = [x as f32 + 0.5 + (unit(n, 0) - 0.5) * near, y as f32, z as f32 + 0.5 + (unit(n, 8) - 0.5) * near];
        let tall = if i == 0 { 0.4 } else { 0.12 + unit(n, 16) * 0.18 };
        let wide = tall * 0.42 + 0.02;
        let up = |h: f32| add(at, [0.0, h, 0.0]);
        ring(out, [(up(-0.02), tall * 0.1 + 0.01), (up(tall), tall * 0.07 + 0.008)], [1.0, 0.0], textures::WOOL, 1.2, 0.0);
        // Dark above, and light falls from below its hat.
        ring(out, [(up(tall * 0.99), 0.0), (up(tall * 0.92), wide * 0.96)].map(|r| r), [0.5, 0.6], textures::GLOW, SHINES, 0.0);
        let hat = [(0.9, 1.0), (1.02, 0.94), (1.16, 0.7), (1.25, 0.36), (1.28, 0.0)];
        for (k, w) in hat.windows(2).enumerate() {
            ring(out, [(up(tall * w[0].0), wide * w[0].1), (up(tall * w[1].0), wide * w[1].1)], [0.5, 0.4], textures::GLOW, if k == 0 { SHINES } else { 0.75 }, 0.0);
        }
    }
}

/// Strands of water. Drops fly beside them, see `caverns`.
fn cascade(out: &mut Vec<f32>, [x, y, z]: Cell) {
    for i in 0..5 {
        // The same strand in all cells below each other.
        let n = hash(x, i, z);
        let (s, c) = sin_cos(unit(n, 0) * core::f32::consts::PI);
        let at = |h: f32| [x as f32 + 0.32 + unit(n, 8) * 0.36, y as f32 + h, z as f32 + 0.32 + unit(n, 16) * 0.36];
        let wide = 0.03 + unit(n, 5) * 0.06;
        blade(out, at(0.0), at(1.0), [c, 0.0, s], [wide, wide], [1.25, 1.25], textures::WOOL);
    }
}

pub(super) fn draw(out: &mut Vec<f32>, world: &World, cell: Cell, id: block::Id) {
    match id {
        DRIPSTONE => column(out, world, cell),
        STALACTITE | STALAGMITE | ICICLE => dripstone(out, world, cell, id),
        CRYSTAL => crystals(out, world, cell),
        BONES => bones(out, cell),
        FERN => fern(out, cell),
        GLOWCAP => glowcaps(out, cell),
        _ => cascade(out, cell),
    }
}
