//! Shapes of the place at the still lake: the bench, the old tree, the forks
//! for two rods, and reeds.

use super::letters::carve;
use super::vegetation::{hash, unit};
use super::{push_vertex, textures, Vec};
use crate::block::{self, *};
use crate::math::*;
use crate::physics::Cell;

/// What is carved into the bench.
fn words() -> &'static str {
    match anyos_std::i18n::lang() {
        "en" => "Better with you.",
        "fr" => "Mieux avec toi.",
        "it" => "Meglio con te.",
        _ => "Lieber mit dir.",
    }
}
/// Height of a capital letter.
const TALL: f32 = 0.074;

/// A box with its own axes.
fn plank(out: &mut Vec<f32>, middle: V3, axes: [V3; 3], half: V3, tile: block::Id, light: f32) {
    let (u0, v0, u1, v1) = textures::block_uv(tile);
    for k in 0..3 {
        // The longer way of a side goes along the grain.
        let (a, b) = [(2, 1), (0, 2), (0, 1)][k];
        let (a, b) = if half[a] >= half[b] { (a, b) } else { (b, a) };
        for end in [-1.0f32, 1.0] {
            let n = scale(axes[k], end);
            let at = |i: f32, j: f32| add(add(middle, scale(n, half[k])), add(scale(axes[a], half[a] * i), scale(axes[b], half[b] * j)));
            let p = [at(-1.0, -1.0), at(1.0, -1.0), at(1.0, 1.0), at(-1.0, 1.0)];
            let (long, wide) = ((half[a] * 2.0).min(1.0), (half[b] * 2.0).clamp(0.05, 1.0));
            let shift = (middle[1] * 7.3 + middle[2] * 3.1).abs() % 1.0 * (1.0 - wide);
            let uv = [(0.0, 0.0), (long, 0.0), (long, wide), (0.0, wide)].map(|(u, v)| match tile {
                // The picture shows four rows of boards. One piece of wood is a
                // part of the first between a joint and the knot, from
                // one side or the other.
                WOOD_PLANKS => {
                    let along = 0.08 + 0.34 * u / long;
                    let (along, across) = (if shift * 97.0 % 1.0 < 0.5 { along } else { 1.0 - along }, 0.04 + 0.18 * v / wide.max(0.12));
                    (-(u0 + (u1 - u0) * along), v0 + (v1 - v0) * across)
                }
                _ => (-(u0 + (u1 - u0) * u), v0 + (v1 - v0) * (v + shift)),
            });
            let faces = dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), n) > 0.0;
            for i in if faces { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] } {
                push_vertex(out, p[i], uv[i], light, n, 0.0);
            }
        }
    }
}

/// Round wood along points, each with its radius.
fn wood(out: &mut Vec<f32>, points: &[(V3, f32)], sides: usize, tile: block::Id) {
    bark(out, points, sides, tile, 1);
}

/// The same with one picture of bark over so many `parts`.
fn bark(out: &mut Vec<f32>, points: &[(V3, f32)], sides: usize, tile: block::Id, parts: usize) {
    let (u0, v0, u1, v1) = textures::block_uv(tile);
    // The same for the whole way, or it would twist where it bends.
    let whole = sub(points[points.len() - 1].0, points[0].0).map(f32::abs);
    let hint = if whole[1] < whole[0].max(whole[2]) * 0.4 { [0.0, 1.0, 0.0] } else if whole[0] <= whole[2] { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] };
    let ring = |i: usize| {
        let (before, after) = (points[i.saturating_sub(1)].0, points[(i + 1).min(points.len() - 1)].0);
        let along = normalize(sub(after, before));
        let right = normalize(cross(along, hint));
        (right, cross(right, along))
    };
    for i in 0..points.len() - 1 {
        let ends = [i, i + 1].map(|k| (points[k], ring(k)));
        for s in 0..sides {
            let corner = |k: usize, next: usize| {
                let ((middle, radius), (right, up)) = ends[k];
                let (sin, cos) = sin_cos(((s + next) % sides) as f32 / sides as f32 * core::f32::consts::TAU);
                let n = add(scale(right, cos), scale(up, sin));
                let u = u0 + (u1 - u0) * ((s % 4 + next) as f32 / 4.0);
                (add(middle, scale(n, radius)), (-u, v1 + (v0 - v1) * ((i % parts + k) as f32 / parts as f32)), n)
            };
            let p = [corner(0, 0), corner(0, 1), corner(1, 1), corner(1, 0)];
            let faces = dot(cross(sub(p[1].0, p[0].0), sub(p[2].0, p[0].0)), p[0].2) > 0.0;
            for k in if faces { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] } {
                push_vertex(out, p[k].0, p[k].1, 0.96, p[k].2, 0.0);
            }
        }
    }
}

/// Pieces between two points of a bough.
const PARTS: usize = 4;

/// The same way with soft bends.
fn bent(points: &[(V3, f32)]) -> Vec<(V3, f32)> {
    let last = points.len() - 1;
    let mut all = Vec::with_capacity(last * PARTS + 1);
    for i in 0..last {
        let near = [i.saturating_sub(1), i, i + 1, (i + 2).min(last)].map(|k| points[k]);
        for part in 0..PARTS {
            let t = part as f32 / PARTS as f32;
            let (tt, ttt) = (t * t, t * t * t);
            let share = [-0.5 * ttt + tt - 0.5 * t, 1.5 * ttt - 2.5 * tt + 1.0, -1.5 * ttt + 2.0 * tt + 0.5 * t, 0.5 * ttt - 0.5 * tt];
            let at = near.iter().zip(share).fold([0.0; 3], |sum, (p, k)| add(sum, scale(p.0, k)));
            all.push((at, near[1].1 + (near[2].1 - near[1].1) * t));
        }
    }
    all.push(points[last]);
    all
}

/// Draw a cell of the place.
pub(super) fn draw(out: &mut Vec<f32>, cell: Cell, id: block::Id) {
    let foot = cell.map(|v| v as f32);
    match id {
        BENCH => bench(out, foot),
        OLD_TREE => tree(out, foot),
        RODS => fork(out, foot),
        REEDS => reeds(out, cell),
        // The first cell draws the rest.
        _ => {}
    }
}

/// Two people wide, with a back. `foot` is below its middle, at the back edge.
fn bench(out: &mut Vec<f32>, foot: V3) {
    let level = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let at = |x: f32, y: f32, z: f32| add(foot, [x, y, z]);
    for (i, z) in [0.34, 0.5, 0.66].into_iter().enumerate() {
        // Old boards do not lie quite level.
        let (s, c) = sin_cos([0.012, -0.007, 0.004][i]);
        plank(out, at(0.0, 0.43, z), [[c, s, 0.0], [-s, c, 0.0], [0.0, 0.0, 1.0]], [0.98, 0.022, 0.072], WOOD_PLANKS, 0.86);
    }
    // The back leans a little.
    let (s, c) = sin_cos(-0.2);
    let back = [[1.0, 0.0, 0.0], [0.0, c, s], [0.0, -s, c]];
    let lean = |up: f32, out: f32| add(at(0.0, 0.45, 0.235), add(scale(back[1], up), scale(back[2], out)));
    plank(out, lean(0.18, 0.0), back, [0.98, 0.065, 0.018], WOOD_PLANKS, 0.86);
    plank(out, lean(0.37, 0.0), back, [0.98, 0.075, 0.018], WOOD_PLANKS, 0.88);
    for x in [-0.74f32, 0.74] {
        for z in [0.34, 0.66] {
            wood(out, &[(at(x, -0.25, z), 0.055), (at(x, 0.41, z), 0.048)], 8, WOOD_LOG);
        }
        plank(out, at(x, 0.385, 0.5), level, [0.035, 0.028, 0.23], WOOD_LOG, 0.8);
        plank(out, add(lean(0.19, -0.04), [x, 0.0, 0.0]), back, [0.035, 0.27, 0.022], WOOD_LOG, 0.8);
    }
    carve(out, words(), TALL, lean(0.35, 0.0195), back);
}

fn tree(out: &mut Vec<f32>, foot: V3) {
    let at = |[x, y, z]: V3| add(foot, [0.5 + x, y, 0.5 + z]);
    let mut limb = |points: &[(V3, f32)], sides: usize| {
        bark(out, &bent(&points.iter().map(|&(p, r)| (at(p), r)).collect::<Vec<_>>()), sides, WOOD_LOG, PARTS);
    };
    limb(&[([0.0, -0.6, 0.0], 0.98), ([0.0, 0.1, 0.0], 0.78), ([0.04, 0.8, 0.02], 0.6), ([0.1, 1.8, 0.05], 0.53), ([0.08, 2.9, 0.0], 0.5), ([0.0, 3.8, -0.06], 0.46), ([-0.12, 5.0, -0.1], 0.36), ([-0.2, 6.8, 0.0], 0.22), ([-0.1, 8.6, 0.1], 0.08)], 14);
    for (i, long) in [1.7f32, 1.3, 1.9, 1.4, 1.6, 1.2, 1.5].into_iter().enumerate() {
        let (s, c) = sin_cos(i as f32 * 0.9 + 0.35 * (i % 2) as f32);
        let away = |k: f32, y: f32| [s * k, y, c * k];
        limb(&[(away(0.3, 0.62), 0.26), (away(0.72, 0.2), 0.21), (away(long * 0.75, 0.0), 0.14), (away(long, -0.16), 0.06)], 7);
    }
    // The low bough reaches over the bench, a lantern hangs from it.
    limb(&[([0.0, 2.35, 0.0], 0.3), ([0.75, 3.0, 0.38], 0.25), ([1.65, 3.27, 0.92], 0.19), ([2.6, 3.32, 1.4], 0.145), ([3.45, 3.55, 1.72], 0.11), ([4.15, 4.2, 1.9], 0.075), ([4.6, 5.4, 1.95], 0.03)], 9);
    limb(&[([0.0, 3.9, 0.0], 0.28), ([-0.9, 4.6, 0.7], 0.2), ([-2.2, 5.5, 1.5], 0.12), ([-3.6, 6.8, 2.1], 0.05)], 8);
    limb(&[([0.0, 4.2, 0.0], 0.26), ([0.4, 5.1, -1.1], 0.18), ([0.8, 6.2, -2.4], 0.11), ([1.0, 7.4, -3.6], 0.04)], 8);
    limb(&[([-0.1, 4.8, 0.0], 0.24), ([-1.1, 5.7, -0.9], 0.16), ([-2.4, 7.0, -1.9], 0.08), ([-3.2, 8.2, -2.5], 0.03)], 8);
    limb(&[([-0.1, 5.2, 0.0], 0.22), ([0.8, 6.3, 0.9], 0.15), ([1.7, 7.7, 2.0], 0.08), ([2.1, 8.9, 2.7], 0.03)], 8);
}

/// A forked stick in the bank, a rod leans in it.
fn fork(out: &mut Vec<f32>, foot: V3) {
    let at = |x: f32, y: f32| add(foot, [0.16 + x, y, 0.95]);
    wood(out, &[(at(0.02, -0.9), 0.026), (at(0.01, 0.2), 0.023), (at(0.0, 0.45), 0.021)], 7, WOOD_LOG);
    wood(out, &[(at(0.0, 0.43), 0.019), (at(-0.055, 0.52), 0.016), (at(-0.075, 0.63), 0.012)], 6, WOOD_LOG);
    wood(out, &[(at(0.0, 0.43), 0.019), (at(0.055, 0.51), 0.015), (at(0.085, 0.6), 0.011)], 6, WOOD_LOG);
}

/// Long blades and some brown heads, standing in the wet edge.
fn reeds(out: &mut Vec<f32>, [x, y, z]: Cell) {
    let seed = hash(x, y, z);
    let foot = [x as f32 + 0.5, y as f32 - 0.5, z as f32 + 0.5];
    for i in 0..14 {
        let own = hash(seed as i32, i, 9);
        let (s, c) = sin_cos(unit(own, 0) * core::f32::consts::TAU);
        let far = 0.62 * unit(own, 8);
        let base = add(foot, [s * far, 0.0, c * far]);
        let tall = 1.25 + unit(own, 16) * 1.1;
        let bend = 0.08 + unit(own, 4) * 0.5;
        let (ds, dc) = sin_cos(unit(own, 12) * core::f32::consts::TAU);
        let tile = if i % 4 == 0 { textures::STRAW } else { block::GRASS };
        let (u0, v0, u1, v1) = textures::block_uv(tile);
        let (u, v) = (u0 + (u1 - u0) * (0.15 + 0.6 * unit(own, 20)), v0 + (v1 - v0) * (0.15 + 0.6 * unit(own, 2)));
        let wide = 0.014 + 0.012 * unit(own, 6);
        let point = |t: f32, side: f32| {
            let out = bend * t * t;
            add(base, [ds * out + dc * side, tall * t * (1.0 - 0.12 * bend * t), dc * out - ds * side])
        };
        let normal = [-ds * 0.3, 1.0, -dc * 0.3];
        let steps = [(0.0, 1.0, 0.45), (0.45, 1.0, 0.8), (0.8, 0.7, 1.0), (1.0, 0.0, 1.15)];
        for w in steps.windows(2) {
            let (a, b) = (w[0], w[1]);
            for (t, k, light) in [(a.0, a.1, a.2), (a.0, -a.1, a.2), (b.0, -b.1, b.2), (a.0, a.1, a.2), (b.0, -b.1, b.2), (b.0, b.1, b.2)] {
                push_vertex(out, point(t, wide * k), (-u, v), light, normal, 0.3);
            }
        }
        if i < (seed % 4) as i32 {
            let top = add(base, [0.05 * ds, 1.45 + unit(own, 24) * 0.45, 0.05 * dc]);
            wood(out, &[(base, 0.008), (top, 0.007)], 4, block::GRASS);
            let up = |k: f32| add(top, [0.0, k, 0.0]);
            wood(out, &[(up(0.0), 0.012), (up(0.02), 0.026), (up(0.2), 0.026), (up(0.225), 0.008), (up(0.33), 0.004)], 6, textures::HAIR);
        }
    }
}

/// Blossoms on a face of a crown, given by its corners and their normals.
pub(super) fn blossoms(out: &mut Vec<f32>, corners: [(V3, V3); 4], seed: u32) {
    for i in 0..11 {
        let own = hash(seed as i32, i, 21);
        let (a, b) = (unit(own, 0), unit(own, 8));
        let mix = |p: [V3; 4]| add(scale(add(scale(p[0], 1.0 - a), scale(p[1], a)), 1.0 - b), scale(add(scale(p[3], 1.0 - a), scale(p[2], a)), b));
        let up = normalize(mix(corners.map(|c| c.1)));
        let at = add(mix(corners.map(|c| c.0)), scale(up, 0.03));
        let u = normalize(cross(up, if up[1].abs() > 0.8 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
        let long = 0.095 + unit(own, 16) * 0.05;
        let tile = if own >> 24 & 3 == 0 { block::FOXGLOVE } else { textures::WOOL };
        super::flowers::star(out, at, [u, cross(up, u), up], unit(own, 4) * 6.0, (5, long, long * 1.1, 0.35), tile);
    }
}
