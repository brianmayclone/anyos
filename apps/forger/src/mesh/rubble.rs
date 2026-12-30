//! Loose stones that lie on gravel. They stand out of its picture, so a bed of
//! stones has depth from a flat angle too.

use super::ground::Ground;
use super::vegetation::{hash, unit, RING};
use super::{block, push_vertex, textures, Vec};
use crate::math::*;

/// Most stones on one block.
const MOST: u32 = 13;

pub(super) fn scatter(out: &mut Vec<f32>, ground: &Ground, [x, y, z]: [i32; 3]) {
    let seed = hash(x, y, z);
    for i in 0..4 + seed % (MOST - 3) {
        let own = hash(seed as i32, i as i32, 53);
        let (px, pz) = (x as f32 + 0.08 + unit(own, 0) * 0.84, z as f32 + 0.08 + unit(own, 8) * 0.84);
        // Few of them are large.
        let size = 0.02 + unit(own, 16) * unit(own, 16) * 0.042;
        stone(out, [px, ground.height(px, y, pz), pz], size, hash(own as i32, 7, 3));
    }
}

/// A broken stone: five corners around it, and a flat top that leans.
fn stone(out: &mut Vec<f32>, foot: V3, size: f32, seed: u32) {
    const SIDES: usize = 5;
    let (u0, v0, u1, v1) = textures::block_uv(block::LIMESTONE);
    // One colour for each, out of a pale rock.
    let (u, v) = (0.1 + 0.8 * unit(seed, 3), 0.1 + 0.8 * unit(seed, 11));
    let light = 0.72 + unit(seed, 19) * 0.36;
    let corner = |i: usize, up: bool| {
        let [a, b] = RING[(i % SIDES * 8 / SIDES + (seed & 7) as usize) % 8];
        let own = hash(seed as i32, (i % SIDES) as i32, 5);
        let wide = size * (0.8 + unit(own, 0) * 0.5) * if up { 0.62 } else { 1.0 };
        let high = if up { size * (0.45 + unit(own, 8) * 0.45) } else { -0.012 };
        [foot[0] + a * wide, foot[1] + high, foot[2] + b * wide]
    };
    let mut face = |points: [V3; 3], light: f32| {
        let normal = normalize(cross(sub(points[1], points[0]), sub(points[2], points[0])));
        // Light from the bed around it falls on its sides.
        let shown = normalize(add(normal, [0.0, 0.7, 0.0]));
        for p in points {
            push_vertex(out, p, (-(u0 + (u1 - u0) * u), v0 + (v1 - v0) * v), light, shown, 0.0);
        }
    };
    for i in 0..SIDES {
        let [a, b, c, d] = [corner(i, false), corner(i + 1, false), corner(i + 1, true), corner(i, true)];
        face([a, c, b], light * 0.86);
        face([a, d, c], light * 0.86);
        if i > 0 && i + 1 < SIDES {
            face([corner(0, true), c, d], light);
        }
    }
}
