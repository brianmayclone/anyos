//! The hall of the old castle: four in armour close together on one stone, a
//! book before them, and light from the windows.

use super::castle::cube;
use super::knight::{limb, place, stand, Knight, BRASS};
use super::letters::engrave;
use super::vegetation::{hash, unit};
use super::{push_vertex, textures, Vec};
use crate::block::{self, *};
use crate::land::castle::{BOOK, STAND};
use crate::math::*;

const UP: [V3; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
/// Right of who looks at something that faces south, up, and towards them.
const SOUTH: [V3; 3] = UP;
/// Upper side of the stone they stand on.
const STEP: f32 = 1.0;
/// So much larger than life.
const SIZE: f32 = 1.5;
const BLUE: block::Id = WOOLS + block::BLUE;
const RED: block::Id = WOOLS + block::RED;

const WHO: [Knight; 4] = [
    Knight { name: "Florian", tall: 1.17, wide: 0.97, belly: 0.0, cape: None, crown: false, plume: None },
    Knight { name: "Andreas", tall: 1.03, wide: 1.06, belly: 0.05, cape: Some(BLUE), crown: false, plume: Some(BLUE) },
    Knight { name: "Bella", tall: 0.93, wide: 0.87, belly: 0.0, cape: Some(RED), crown: true, plume: None },
    Knight { name: "Christian", tall: 1.0, wide: 1.22, belly: 0.32, cape: None, crown: false, plume: None },
];
/// Where each stands on the stone, and how far they turn to each other.
const PLACES: [([f32; 2], f32); 4] = [([-1.72, -5.98], 0.3), ([-0.56, -6.3], 0.1), ([0.52, -6.3], -0.1), ([1.72, -5.98], -0.3)];

/// The shoes of the tall one, from the middle of the castle's floor.
pub fn shoes() -> [V3; 2] {
    let ([x, z], turn) = PLACES[0];
    [-1.0, 1.0].map(|side| place([x, STEP, z], turn, SIZE, [side * 0.14, 0.09, 0.08]))
}

pub(super) fn build(out: &mut Vec<f32>, foot: V3) {
    for (who, ([x, z], turn)) in WHO.iter().zip(PLACES) {
        stand(out, add(foot, [x, STEP, z]), turn, SIZE, who);
    }
    pedestal(out, foot);
    lectern(out, add(foot, [BOOK[0] as f32, 0.0, -BOOK[1] as f32]));
    for side in [-1.0f32, 1.0] {
        standard(out, add(foot, [side * STAND[0] as f32, 0.0, -STAND[1] as f32]));
    }
    super::vault::build(out, foot);
}

/// One wide stone for all, with a step before it and a plate for each.
fn pedestal(out: &mut Vec<f32>, foot: V3) {
    let (half, front, back) = (2.62f32, -5.42f32, -7.5f32);
    let middle = (front + back) * 0.5;
    let deep = (front - back) * 0.5;
    cube(out, add(foot, [0.0, 0.07, middle + 0.14]), UP, [half + 0.3, 0.07, deep + 0.14], LIMESTONE, 0.85);
    cube(out, add(foot, [0.0, 0.19, middle + 0.05]), UP, [half + 0.1, 0.05, deep + 0.05], LIMESTONE, 0.9);
    super::vault::ashlar(out, add(foot, [-half, 0.24, front]), [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], half * 2.0, &[0.0, 0.32, 0.62], 71, &[]);
    for side in [-1.0f32, 1.0] {
        let from = if side < 0.0 { back } else { front };
        super::vault::ashlar(out, add(foot, [side * half, 0.24, from]), [0.0, 0.0, -side], [side, 0.0, 0.0], deep * 2.0, &[0.0, 0.32, 0.62], 72, &[]);
    }
    // The upper slab stands out a little, in three pieces.
    for (i, x) in [-1.8f32, 0.0, 1.8].into_iter().enumerate() {
        cube(out, add(foot, [x, STEP - 0.07 - 0.002 * i as f32, middle + 0.04]), UP, [0.896, 0.07, deep + 0.08], LIMESTONE, 0.95);
    }
    for (who, ([x, _], _)) in WHO.iter().zip(PLACES) {
        plate(out, add(foot, [x * 1.04, 0.55, front + 0.045]), who.name);
    }
}

fn plate(out: &mut Vec<f32>, at: V3, name: &str) {
    cube(out, add(at, [0.0, 0.0, 0.0]), SOUTH, [0.53, 0.165, 0.012], textures::DARK, 0.9);
    let [w, h] = [0.51f32, 0.147f32];
    let corner = |x: f32, y: f32, z: f32| add(at, [x * w, y * h, z]);
    let (u0, v0, u1, v1) = textures::block_uv(BRASS);
    let uv = (-(u0 + (u1 - u0) * 0.43), v0 + (v1 - v0) * 0.43);
    for i in [0, 1, 2, 0, 2, 3] {
        let p = [corner(-1.0, -1.0, 0.02), corner(1.0, -1.0, 0.02), corner(1.0, 1.0, 0.02), corner(-1.0, 1.0, 0.02)];
        // Dull from age, so the name can be read from every side.
        push_vertex(out, p[i], uv, 1.0, [0.0, 0.0, 1.0], -0.2);
    }
    for (x, y) in [(-0.475, -0.11), (0.475, -0.11), (-0.475, 0.11), (0.475, 0.11)] {
        cube(out, add(at, [x, y, 0.021]), SOUTH, [0.011, 0.011, 0.005], textures::DARK, 1.0);
    }
    engrave(out, name, 0.185, add(at, [0.0, -0.012, 0.026]), SOUTH);
}

/// A lamp on a high foot of iron.
fn standard(out: &mut Vec<f32>, foot: V3) {
    let iron = textures::DARK;
    limb(out, &[(add(foot, [0.0, 0.42, 0.0]), 0.03), (add(foot, [0.0, 0.5, 0.0]), 0.05), (add(foot, [0.0, 0.55, 0.0]), 0.024), (add(foot, [0.0, 1.5, 0.0]), 0.02), (add(foot, [0.0, 1.58, 0.0]), 0.045), (add(foot, [0.0, 1.66, 0.0]), 0.022), (add(foot, [0.0, 1.93, 0.0]), 0.03), (add(foot, [0.0, 1.97, 0.0]), 0.17), (add(foot, [0.0, 2.0, 0.0]), 0.18), (add(foot, [0.0, 2.0, 0.0]), 0.0)], iron);
    for i in 0..3 {
        let (s, c) = sin_cos(i as f32 * 2.094_395 + 0.5);
        let at = |r: f32, y: f32| add(foot, [s * r, y, c * r]);
        limb(out, &[(at(0.0, 0.5), 0.018), (at(0.13, 0.42), 0.018), (at(0.22, 0.2), 0.016), (at(0.27, 0.04), 0.018), (at(0.34, 0.02), 0.02), (at(0.36, 0.03), 0.0)], iron);
    }
}

/// A stand of oak with an open book. Who reads looks at the four.
fn lectern(out: &mut Vec<f32>, foot: V3) {
    cube(out, add(foot, [0.0, 0.04, 0.0]), UP, [0.26, 0.04, 0.22], WOOD_LOG, 0.9);
    limb(out, &[(add(foot, [0.0, 0.08, 0.0]), 0.1), (add(foot, [0.0, 0.16, 0.0]), 0.055), (add(foot, [0.0, 0.5, 0.0]), 0.045), (add(foot, [0.0, 0.54, 0.0]), 0.065), (add(foot, [0.0, 0.58, 0.0]), 0.045), (add(foot, [0.0, 0.94, 0.0]), 0.06)], WOOD_LOG);
    let (s, c) = sin_cos(0.5);
    // Along the lines, up the page, and out of it.
    let axes = [[1.0, 0.0, 0.0], [0.0, s, -c], [0.0, c, s]];
    let middle = add(foot, [0.0, 1.0, 0.0]);
    let on = |x: f32, y: f32, z: f32| add(middle, add(add(scale(axes[0], x), scale(axes[1], y)), scale(axes[2], z)));
    cube(out, on(0.0, 0.0, 0.0), axes, [0.37, 0.27, 0.018], WOOD_PLANKS, 0.95);
    cube(out, on(0.0, -0.262, 0.03), axes, [0.37, 0.014, 0.028], WOOD_LOG, 0.95);
    cube(out, on(0.0, -0.01, 0.022), axes, [0.315, 0.215, 0.006], textures::RED, 0.9);
    // Pages bend down to the middle.
    let (u0, v0, u1, v1) = textures::block_uv(SNOW);
    for side in [-1.0f32, 1.0] {
        let rows: [[f32; 2]; 7] = [[0.0, 0.03], [0.02, 0.05], [0.06, 0.06], [0.12, 0.06], [0.2, 0.053], [0.29, 0.043], [0.3, 0.03]];
        for pair in rows.windows(2) {
            let p = [on(side * pair[0][0], -0.215, pair[0][1]), on(side * pair[1][0], -0.215, pair[1][1]), on(side * pair[1][0], 0.195, pair[1][1]), on(side * pair[0][0], 0.195, pair[0][1])];
            let n = normalize(cross(sub(p[1], p[0]), sub(p[3], p[0])));
            let n = if dot(n, axes[2]) < 0.0 { scale(n, -1.0) } else { n };
            let faces = dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), n) > 0.0;
            for i in if faces { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] } {
                push_vertex(out, p[i], (-(u0 + (u1 - u0) * 0.4), v0 + (v1 - v0) * 0.4), 0.92, n, 0.0);
            }
        }
        for end in [-0.215f32, 0.195] {
            cube(out, on(side * 0.155, end, 0.036), axes, [0.145, 0.0015, 0.012], SNOW, 0.8);
        }
        // Lines of writing, too small to be read from here.
        for i in 0..15 {
            let y = 0.155 - i as f32 * 0.0225;
            let own = hash(i, side as i32, 82);
            let end = if own % 5 == 0 { 0.12 + 0.1 * unit(own, 8) } else { 0.262 };
            let mut x = 0.045;
            let mut n = 0;
            while x < end {
                let long = (0.012 + 0.026 * unit(hash(i, n, 83 + side as i32), 0)).min(end - x + 0.006);
                let z = 0.0615 - (x - 0.09).max(0.0) * 0.068;
                let from = if side > 0.0 { x } else { 0.31 - x - long };
                cube(out, on(side * 0.0 + if side > 0.0 { from + long * 0.5 } else { -0.31 + x + long * 0.5 }, y, if side > 0.0 { z } else { 0.0615 - ((0.31 - x) - 0.09).max(0.0) * 0.068 }), axes, [long * 0.5, 0.0028, 0.0008], textures::DARK, 0.8);
                x += long + 0.009;
                n += 1;
            }
        }
    }
    // A ribbon to find the page again.
    cube(out, on(0.006, -0.12, 0.052), axes, [0.006, 0.13, 0.001], BLUE, 0.95);
    cube(out, on(0.006, -0.292, 0.03), axes, [0.006, 0.05, 0.001], BLUE, 0.95);
}
