//! Shapes of cables, switches and gates. They have their own texture
//! coordinates, marked by a negative U.

use super::{push_vertex, textures, Vec, World};
use crate::block::{self, *};
use crate::circuit::{climbs, joins, AHEAD};
use crate::physics::step;

/// Outward normal, direction of U and direction of V upwards.
const SIDES: [[[f32; 3]; 3]; 6] = [
    [[0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]],
    [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
    [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]],
    [[-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]],
    [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
    [[0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
];

/// A box inside a cell. `turn` rotates the picture on its top.
fn cuboid(out: &mut Vec<f32>, cell: [i32; 3], low: [f32; 3], high: [f32; 3], tile: u8, glows: bool, turn: usize) {
    let (u0, v0, u1, v1) = textures::block_uv(tile);
    let uv = [[-u0, v1], [-u1, v1], [-u1, v0], [-u0, v0]];
    let light = if glows { 2.18 } else { 0.95 };
    for (side, [n, u, v]) in SIDES.into_iter().enumerate() {
        if side == 1 && low[1] == 0.0 {
            continue;
        }
        let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(a, b)| {
            [0, 1, 2].map(|k| {
                let s = n[k] + u[k] * a + v[k] * b;
                cell[k] as f32 + if s > 0.0 { high[k] } else { low[k] }
            })
        });
        let turn = if side == 0 { turn } else { 0 };
        for i in [0, 1, 2, 0, 2, 3] {
            let [tu, tv] = uv[(i + turn) % 4];
            push_vertex(out, corners[i], (tu, tv), light, n, 0.0);
        }
    }
}

/// From the middle of a cell to one of its sides.
fn arm(d: usize, half: f32, height: f32) -> ([f32; 3], [f32; 3]) {
    let [x, _, z] = AHEAD[d];
    let span = |s: i32| match s {
        1 => (0.5, 1.0),
        -1 => (0.0, 0.5),
        _ => (0.5 - half, 0.5 + half),
    };
    let ((x0, x1), (z0, z1)) = (span(x), span(z));
    ([x0, 0.0, z0], [x1, height, z1])
}

pub fn device(out: &mut Vec<f32>, world: &World, cell: [i32; 3], id: u8) {
    match item(id) {
        CABLE => {
            let on = id == CABLE_ON;
            let tile = if on { textures::COPPER_LIVE } else { CABLE };
            let mut arms = 0;
            for d in 0..4 {
                let next = step(cell, AHEAD[d]);
                let up = climbs(world, cell, step(next, [0, 1, 0]));
                let down = climbs(world, step(next, [0, -1, 0]), cell);
                if !joins(world, cell, next) && !up && !down {
                    continue;
                }
                arms += 1;
                let (low, high) = arm(d, 0.055, 0.07);
                cuboid(out, cell, low, high, tile, on, 0);
                if up {
                    // Along the wall to the cable above.
                    let (mut low, mut high) = (low, high);
                    let axis = if AHEAD[d][0] != 0 { 0 } else { 2 };
                    if AHEAD[d][axis] > 0 { low[axis] = 0.93 } else { high[axis] = 0.07 }
                    high[1] = 1.0;
                    cuboid(out, cell, low, high, tile, on, 0);
                }
            }
            let half = if arms == 0 { 0.16 } else { 0.09 };
            cuboid(out, cell, [0.5 - half, 0.0, 0.5 - half], [0.5 + half, 0.085, 0.5 + half], tile, on, 0);
        }
        SWITCH => {
            let on = id != SWITCH;
            cuboid(out, cell, [0.2, 0.0, 0.2], [0.8, 0.14, 0.8], SWITCH, false, 0);
            for d in 0..4 {
                if joins(world, cell, step(cell, AHEAD[d])) {
                    let (low, high) = arm(d, 0.055, 0.07);
                    cuboid(out, cell, low, high, CABLE, false, 0);
                }
            }
            // The rocker lies on one side or the other.
            let (a, b) = if on { (0.24, 0.12) } else { (0.12, 0.24) };
            cuboid(out, cell, [0.36, 0.14, 0.28], [0.64, 0.14 + a, 0.5], textures::DARK, false, 0);
            cuboid(out, cell, [0.36, 0.14, 0.5], [0.64, 0.14 + b, 0.72], textures::DARK, false, 0);
            let light = if id == SWITCH_LIVE { textures::GLOW } else if on { textures::METAL } else { textures::RED };
            cuboid(out, cell, [0.44, 0.14, 0.75], [0.56, 0.2, 0.79], light, id == SWITCH_LIVE, 0);
        }
        kind => {
            let Some((_, d, on)) = gate(id) else { return };
            let d = d as usize;
            cuboid(out, cell, [0.14, 0.0, 0.14], [0.86, 0.16, 0.86], kind, false, d);
            let inputs: &[usize] = if kind == GATE_NOT { &[2] } else { &[1, 3] };
            for port in inputs {
                let (low, high) = arm((d + port) % 4, 0.055, 0.07);
                cuboid(out, cell, low, high, CABLE, false, 0);
            }
            let (low, high) = arm(d, 0.09, 0.11);
            cuboid(out, cell, low, high, if on { textures::COPPER_LIVE } else { CABLE }, on, 0);
        }
    }
    let _ = block::AIR;
}
