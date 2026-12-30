//! Shapes of cables, switches and gates. They have their own texture
//! coordinates, marked by a negative U.

use super::{push_vertex, textures, Vec, World};
use crate::block::{self, *};
use crate::circuit::{climbs, joins, AHEAD};
use crate::math::*;
use crate::physics::rail::{self, Spot};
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
pub(super) fn cuboid(out: &mut Vec<f32>, cell: [i32; 3], low: [f32; 3], high: [f32; 3], tile: block::Id, glows: bool, turn: usize) {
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

/// A beam from `a` to `b`, seen from above and both sides.
pub fn beam(out: &mut Vec<f32>, a: V3, b: V3, half: f32, height: f32, tile: block::Id) {
    let along = sub(b, a);
    let right = scale(normalize(cross(along, [0.0, 1.0, 0.0])), half);
    let up = [0.0, height, 0.0];
    let (u0, v0, u1, v1) = textures::block_uv(tile);
    let long = (length(along)).clamp(0.1, 1.0);
    let u1 = u0 + (u1 - u0) * long;
    let vs = v0 + (v1 - v0) * (half * 2.0).clamp(0.1, 1.0);
    let side = normalize(right);
    let over = normalize(cross(right, along));
    let mut quad = |p: [V3; 4], n: V3, v1: f32| {
        let uv = [(-u0, v1), (-u1, v1), (-u1, v0), (-u0, v0)];
        for i in [0, 1, 2, 0, 2, 3] {
            push_vertex(out, p[i], uv[i], 0.95, n, if tile == RAIL { -1.0 } else { 0.0 });
        }
    };
    let (al, ar, bl, br) = (sub(a, right), add(a, right), sub(b, right), add(b, right));
    quad([add(ar, up), add(br, up), add(bl, up), add(al, up)], over, vs);
    let low = v0 + (v1 - v0) * height.clamp(0.06, 1.0);
    quad([ar, br, add(br, up), add(ar, up)], side, low);
    quad([bl, al, add(al, up), add(bl, up)], scale(side, -1.0), low);
    let end = normalize(along);
    quad([br, bl, add(bl, up), add(br, up)], end, low);
    quad([al, ar, add(ar, up), add(al, up)], scale(end, -1.0), low);
}

/// A piece of rope between two knots.
pub fn rope(out: &mut Vec<f32>, a: V3, b: V3) {
    // Nothing goes straight up here.
    let b = if (a[0] - b[0]).abs() + (a[2] - b[2]).abs() < 0.004 { [b[0] + 0.004, b[1], b[2]] } else { b };
    beam(out, a, b, 0.017, 0.034, textures::STRAW);
}

/// Sleepers on ballast and two rails on top.
fn track(out: &mut Vec<f32>, cell: [i32; 3], shape: u8) {
    const GAUGE: f32 = 0.33;
    const SLEEPER: f32 = 0.05;
    let at = |part: f32| {
        let mut spot = Spot { cell, shape, from: 0, way: 0.0 };
        spot.way = spot.left() * part;
        let ahead = spot.ahead();
        let level = normalize([ahead[0], 0.0, ahead[2]]);
        (sub(spot.point(), [0.0, rail::TOP, 0.0]), cross(level, [0.0, 1.0, 0.0]))
    };
    let curve = (2..6).contains(&shape);
    let (first, _) = at(0.0);
    let (last, _) = at(1.0);
    if shape < 6 {
        let edge = if curve { 0.04 } else { 0.0 };
        let (x, z) = if shape == 0 { (0.08, 0.0) } else if shape == 1 { (0.0, 0.08) } else { (edge, edge) };
        cuboid(out, cell, [x, 0.0, z], [1.0 - x, SLEEPER, 1.0 - z], GRAVEL, false, 0);
    } else {
        // A ramp below, down to the ground.
        let (high, low) = (first, last);
        beam(out, low, high, 0.42, SLEEPER, GRAVEL);
        let right = scale(at(0.5).1, 0.42);
        let floor = cell[1] as f32;
        let (foot, toe) = ([high[0], floor, high[2]], [low[0], floor, low[2]]);
        let (u0, v0, u1, v1) = textures::block_uv(GRAVEL);
        for k in [1.0, -1.0] {
            let side = scale(right, k);
            let p = [add(toe, side), add(foot, side), add(high, side), add(low, side)];
            let up = |p: V3| v1 + (v0 - v1) * (p[1] - floor);
            let uv = [(-u0, v1), (-u1, v1), (-u1, up(high)), (-u0, up(low))];
            let out_of = dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), side) > 0.0;
            for i in if out_of { [0, 1, 2, 0, 2, 3] } else { [1, 0, 2, 2, 0, 3] } {
                push_vertex(out, p[i], uv[i], 0.95, normalize(side), 0.0);
            }
        }
        let back = normalize(sub(foot, toe));
        let p = [sub(foot, right), add(foot, right), add(high, right), sub(high, right)];
        let p = if dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), back) > 0.0 { p } else { [p[1], p[0], p[3], p[2]] };
        let uv = [(-u0, v1), (-u1, v1), (-u1, v0), (-u0, v0)];
        for i in [0, 1, 2, 0, 2, 3] {
            push_vertex(out, p[i], uv[i], 0.95, back, 0.0);
        }
    }
    let sleepers = if curve { 3 } else { 4 };
    for i in 0..sleepers {
        let (p, right) = at((i as f32 + 0.5) / sleepers as f32);
        let p = add(p, [0.0, SLEEPER, 0.0]);
        beam(out, sub(p, scale(right, 0.46)), add(p, scale(right, 0.46)), 0.07, 0.05, WOOD_LOG);
    }
    let pieces = if curve { 5 } else { 1 };
    for side in [-GAUGE, GAUGE] {
        for i in 0..pieces {
            let end = |k: i32| {
                let (p, right) = at(k as f32 / pieces as f32);
                add(add(p, scale(right, side)), [0.0, 0.09, 0.0])
            };
            beam(out, end(i), end(i + 1), 0.028, rail::TOP - 0.09, RAIL);
        }
    }
}

pub fn device(out: &mut Vec<f32>, world: &World, cell: [i32; 3], id: block::Id) {
    if block::is_plant(id) || block::is_field(id) {
        return super::crops::plant(out, cell, id);
    }
    if block::is_grown(id) {
        return super::caves::draw(out, world, cell, id);
    }
    if id == CASTLE {
        // See `castle::build`.
        return;
    }
    if (BENCH..=REEDS).contains(&id) {
        return super::cove::draw(out, cell, id);
    }
    match item(id) {
        SAIL => super::rigging::moored(out, world, cell, id),
        GANTRY | SUBSTATION | LADDER..=HAY | CAMPFIRE | LAB | CHEST | WATER_WHEEL | LIFT | BELT | DESK..=STATION_ON | HEART..=CONSOLE | RAM..=TAP | STAKE | JOURNAL | SHED..=SHED_HUGE | HIVE | NEST | CANDLE | LANTERN => super::furniture::piece(out, world, cell, id),
        RAIL => track(out, cell, block::rail(id).unwrap_or(0)),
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
            super::duct::close(out, world, cell);
        }
        // Out: a stick with a black head, the lit one has a flame.
        TORCH => {
            cuboid(out, cell, [0.43, 0.0, 0.43], [0.57, 0.62, 0.57], WOOD_PLANKS, false, 0);
            cuboid(out, cell, [0.415, 0.62, 0.415], [0.585, 0.76, 0.585], textures::DARK, false, 0);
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
