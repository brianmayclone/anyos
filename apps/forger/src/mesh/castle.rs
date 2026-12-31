//! What makes a castle of the blocks in `land/castle.rs`: round towers with
//! pointed roofs, battlements, arches around the openings, the leaves of the
//! gate, and ivy.

use super::masonry::{sheet, Mason};
use super::vegetation::{hash, unit};
use super::{push_vertex, textures, Vec, World};
use crate::block::{self, *};
use crate::land::castle::{self, CROSS, GATE, HALF, LOW, TOWERS, WINDOWS};
use crate::math::*;

const TAU: f32 = core::f32::consts::TAU;
const ROOF: block::Id = BRICK;

/// What of it stands in a chunk.
pub(super) fn build(world: &World, cx: i32, cz: i32, far: bool, out: &mut Vec<f32>) {
    let Some([x, y, z]) = world.lines.cove().map(|c| c.castle()) else { return };
    let from = [cx * 16, cz * 16];
    let near = |a: i32, b: i32, far: i32| (from[0] - far..from[0] + 16 + far).contains(&(x + a)) && (from[1] - far..from[1] + 16 + far).contains(&(z - b));
    if !near(0, 0, 18) {
        return;
    }
    let foot = [x as f32 + 0.5, y as f32 + 1.0, z as f32 + 0.5];
    let mut all = Vec::new();
    for (i, &([a, b], radius, tall, roof)) in TOWERS.iter().enumerate() {
        if near(a, b, 6) {
            tower(&mut all, add(foot, [a as f32, 0.0, -b as f32]), radius, tall as f32 - 1.0, roof as f32, i);
        }
    }
    battlements(&mut all, foot);
    if near(GATE[0], -HALF, 3) || near(GATE[0], CROSS, 3) {
        gate(&mut all, foot);
    }
    for w in &WINDOWS {
        let (a, b) = if w.along_a { (w.from, w.at) } else { (w.at, w.from) };
        if near(a, b, 3) {
            frame(&mut all, foot, w);
        }
    }
    ivy(&mut all, foot);
    if !far {
        super::study::build(&mut all, foot);
        super::hall::build(&mut all, foot);
    }
    // Every piece belongs to the chunk of its middle, whose light it gets.
    const POINT: usize = super::FLOATS_PER_VERTEX;
    for piece in all.chunks_exact(3 * POINT) {
        let middle = |k: usize| floor((piece[k] + piece[k + POINT] + piece[k + POINT * 2]) / 3.0) >> 4;
        if [middle(0), middle(2)] == [cx, cz] {
            out.extend_from_slice(piece);
        }
    }
}

fn tower(out: &mut Vec<f32>, foot: V3, radius: f32, tall: f32, roof: f32, n: usize) {
    let around = |r: f32, low: f32| move |[u, v]: [f32; 2]| {
        let (s, c) = sin_cos(u / r);
        (add(foot, [s * r, low + v, c * r]), [s, 0.0, c])
    };
    let whole = |r: f32| TAU * r;
    let wall = |r: f32, low: f32, high: f32| [[0.0, 0.0], [whole(r), 0.0], [whole(r), high - low], [0.0, high - low]];
    // It gets wider at the foot and below the roof.
    sheet(out, &wall(radius, -8.0, tall), COBBLESTONE, around(radius, -8.0), |_| true);
    let foot_wide = radius + 0.28;
    sheet(out, &[[0.0, 0.0], [whole(foot_wide), 0.0], [whole(foot_wide), 8.9], [0.0, 8.9]], STONE, |[u, v]| {
        let (s, c) = sin_cos(u / foot_wide);
        let r = foot_wide - (v - 8.0).max(0.0) * 0.32;
        (add(foot, [s * r, v - 8.0, c * r]), normalize([s, 0.25, c]))
    }, |_| true);
    let head = radius + 0.42;
    sheet(out, &wall(head, tall - 1.3, tall + 0.05), STONE, around(head, tall - 1.3), |_| true);
    let supports = (whole(head) / 0.95) as i32;
    for i in 0..supports {
        let (s, c) = sin_cos(i as f32 / supports as f32 * TAU);
        let axes = [[c, 0.0, -s], [0.0, 1.0, 0.0], [s, 0.0, c]];
        cube(out, add(foot, [s * (radius + 0.2), tall - 1.62, c * (radius + 0.2)]), axes, [0.14, 0.36, 0.24], STONE, 0.8);
    }
    // Narrow openings, dark inside.
    for i in 0..if n == 0 { 5 } else { 4 } {
        let turn = i as f32 * 1.35 + n as f32 * 2.2 + 0.35;
        let (s, c) = sin_cos(turn);
        let axes = [[c, 0.0, -s], [0.0, 1.0, 0.0], [s, 0.0, c]];
        let up = if i % 2 == 0 { tall - 3.6 } else { tall * 0.42 };
        let at = |out: f32, up: f32| add(foot, [s * (radius + out), up, c * (radius + out)]);
        cube(out, at(-0.02, up), axes, [0.13, 0.62, 0.05], textures::DARK, 0.45);
        for side in [-1.0f32, 1.0] {
            cube(out, add(at(0.02, up), scale(axes[0], side * 0.2)), axes, [0.075, 0.68, 0.075], STONE, 0.9);
        }
        cube(out, at(0.02, up + 0.7), axes, [0.3, 0.09, 0.085], STONE, 0.9);
        cube(out, at(0.04, up - 0.7), axes, [0.32, 0.07, 0.12], STONE, 0.95);
    }
    cone(out, add(foot, [0.0, tall, 0.0]), radius + 0.95, roof, n);
}

/// A pointed roof with rows of shingles that hang a little over each other.
fn cone(out: &mut Vec<f32>, foot: V3, radius: f32, tall: f32, n: usize) {
    let (u0, v0, u1, v1) = textures::block_uv(ROOF);
    let rows = (tall * 2.6) as i32;
    // It bends outwards at the eave.
    let at = |k: f32| { let far = 1.0 - k; (radius * (far * 0.86 + 0.14 * far * far * far * far), tall * k) };
    for row in 0..rows {
        let ((low, y0), (high, y1)) = (at(row as f32 / rows as f32), at((row + 1) as f32 / rows as f32));
        let many = ((TAU * low / 0.42) as i32).max(7);
        for i in 0..many {
            let own = hash(i, row, 60 + n as i32);
            let turn = |k: f32| (i as f32 + k + (row % 2) as f32 * 0.5) / many as f32 * TAU;
            let lift = 0.05 + 0.03 * unit(own, 0);
            let point = |k: f32, r: f32, y: f32| { let (s, c) = sin_cos(turn(k)); add(foot, [s * r, y, c * r]) };
            let p = [point(0.04, low + lift, y0 - 0.05), point(0.96, low + lift, y0 - 0.05), point(0.96, high + 0.012, y1 + 0.02), point(0.04, high + 0.012, y1 + 0.02)];
            let (s, c) = sin_cos(turn(0.5));
            let normal = normalize([s * tall, radius, c * tall]);
            let (u, v) = (0.08 + 0.6 * unit(own, 8), 0.08 + 0.6 * unit(own, 16));
            let uv = [[0.0, 0.2], [0.22, 0.2], [0.22, 0.0], [0.0, 0.0]].map(|d| (-(u0 + (u1 - u0) * (u + d[0])), v0 + (v1 - v0) * (v + d[1])));
            quad(out, p, uv, 0.86 + 0.12 * unit(own, 24), normal);
        }
    }
    // Boards below the eave, and the knob on top.
    let r = radius + 0.02;
    sheet(out, &[[0.0, 0.0], [TAU * r, 0.0], [TAU * r, 1.0], [0.0, 1.0]], WOOD_PLANKS, |[u, v]| {
        let (s, c) = sin_cos(u / r);
        let far = r - v * 0.95;
        (add(foot, [s * far, -0.04, c * far]), [0.0, -1.0, 0.0])
    }, |_| true);
    let up = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    cube(out, add(foot, [0.0, tall + 1.1, 0.0]), up, [0.035, 1.35, 0.035], WOOD_LOG, 0.9);
    cube(out, add(foot, [0.0, tall + 2.48, 0.0]), up, [0.07, 0.07, 0.07], textures::SHIRT + 2, 1.0);
}

/// Stones on the walls of the front rooms, a few have fallen.
fn battlements(out: &mut Vec<f32>, foot: V3) {
    let up = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let top = LOW as f32;
    let mut stone = |a: f32, b: f32, along_a: bool, n: i32| {
        let own = hash(n, 3, 61);
        if own % 11 == 0 {
            return;
        }
        let tall = 0.42 - 0.12 * unit(own, 8) * (own % 3 == 0) as u32 as f32;
        let half = if along_a { [0.42, tall, 0.4] } else { [0.4, tall, 0.42] };
        let (s, c) = sin_cos((unit(own, 0) - 0.5) * 0.05);
        let axes = [[c, 0.0, s], up[1], [-s, 0.0, c]];
        cube(out, add(foot, [a, top + tall, -b]), axes, half, COBBLESTONE, 0.95);
        cube(out, add(foot, [a, top + tall * 2.0 + 0.05, -b]), axes, [half[0] + 0.05, 0.055, half[2] + 0.05], STONE, 1.0);
    };
    let edge = HALF as f32;
    for i in 0..9 {
        let along = -edge + 0.2 + i as f32 * 1.95;
        stone(along, -edge, true, i);
    }
    for i in 0..3 {
        let along = -edge + 2.1 + i as f32 * 1.95;
        stone(-edge, along, false, 20 + i);
        stone(edge, along, false, 30 + i);
    }
    // A flat course all along below them.
    let wide = edge + 0.58;
    let deep = (HALF + CROSS) as f32 * 0.5;
    cube(out, add(foot, [0.0, top - 0.06, edge]), up, [wide, 0.07, 0.58], STONE, 0.95);
    for side in [-1.0f32, 1.0] {
        cube(out, add(foot, [side * edge, top - 0.06, edge - deep]), up, [0.58, 0.07, deep], STONE, 0.95);
    }
}

/// Round arches of cut stones around the way in and into the hall, and two
/// heavy leaves that have been open for long.
fn gate(out: &mut Vec<f32>, foot: V3) {
    let middle = (GATE[0] + GATE[1]) as f32 * 0.5;
    let pi = core::f32::consts::PI;
    for (b, tall, faces) in [(-HALF as f32, 4.0f32, [1.0f32, -1.0]), (CROSS as f32, 6.0, [1.0, -1.0])] {
        for face in faces {
            let mut m = Mason { to: out, at: add(foot, [middle, 0.0, -b + face * 0.5]), out: [0.0, face], deep: false };
            let spring = tall - 2.0;
            const STONES: usize = 11;
            for i in 0..STONES {
                let angle = |k: usize| pi * k as f32 / STONES as f32;
                let gap = 0.012;
                let far = if i % 2 == 0 { 1.42 } else { 1.34 };
                m.wedge(spring, [angle(i) + gap, angle(i + 1) - gap], [0.98, far], [-0.5, 0.09 + 0.02 * (i % 2) as f32], STONE);
            }
            // The corners the arch leaves open.
            for side in [-1.0f32, 1.0] {
                let n = 5;
                for i in 0..n {
                    let at = |k: usize| { let (s, c) = sin_cos(pi * 0.5 * k as f32 / n as f32); [side * c, spring + s] };
                    let corner = [side * 1.02, spring + 1.02];
                    m.front(-0.03, true, &[at(i), at(i + 1), corner], COBBLESTONE, |_| true);
                }
                let mut low = 0.0;
                let mut k = 0;
                while low < spring - 0.05 {
                    let high = (low + 0.46f32).min(spring);
                    let wide = if k % 2 == 0 { 0.44 } else { 0.32 };
                    let (a, b) = (side * 0.97, side * (0.97 + wide));
                    m.stone([-0.5, a.min(b), low + 0.012], [0.09, a.max(b), high - 0.012], STONE);
                    (low, k) = (high, k + 1);
                }
            }
        }
    }
    let hinge = -(-HALF as f32) - 0.42;
    for side in [-1.0f32, 1.0] {
        // They stand inwards, not quite at the wall.
        let (s, c) = sin_cos(1.32);
        let along = [-side * c, 0.0, -s];
        let across = [s, 0.0, -side * c];
        let at = |k: f32, y: f32, out_of: f32| add(foot, add([middle + side * 1.02, y, hinge], add(scale(along, k), scale(across, out_of))));
        for i in 0..5 {
            let k = 0.1 + i as f32 * 0.19;
            let tall = if i == 0 { 1.05 } else { 1.05 + 0.44 * sqrt(1.0 - (1.0 - k) * (1.0 - k)) };
            cube(out, at(k, tall + 0.04, 0.0), [along, [0.0, 1.0, 0.0], across], [0.09, tall, 0.035], WOOD_PLANKS, 0.8);
        }
        for y in [0.5, 1.75] {
            cube(out, at(0.5, y, 0.0), [along, [0.0, 1.0, 0.0], across], [0.47, 0.06, 0.055], textures::DARK, 0.8);
        }
    }
}

/// Cut stones around a window, and lead between its panes.
fn frame(out: &mut Vec<f32>, foot: V3, w: &castle::Window) {
    let middle = w.from as f32 + (w.wide - 1) as f32 * 0.5;
    let face = w.at.signum() as f32;
    let (at, look) = if w.along_a { ([middle, 0.0, -(w.at as f32) - face * 0.5], [0.0, -face]) } else { ([w.at as f32 + face * 0.5, 0.0, -middle], [face, 0.0]) };
    let (half, low, high) = (w.wide as f32 * 0.5, w.sill as f32 - 1.0, (w.sill + w.tall) as f32 - 1.0);
    let mut m = Mason { to: out, at: add(foot, at), out: look, deep: false };
    for side in [-1.0f32, 1.0] {
        let mut y = low;
        let mut k = 0;
        while y < high - 0.05 {
            let up = (y + 0.5).min(high);
            let wide = if k % 2 == 0 { 0.3 } else { 0.2 };
            let (a, b) = (side * (half - 0.03), side * (half + wide));
            m.stone([-0.02, a.min(b), y + 0.01], [0.07, a.max(b), up - 0.01], STONE);
            (y, k) = (up, k + 1);
        }
    }
    m.stone([-0.02, -half - 0.36, high - 0.02], [0.1, half + 0.36, high + 0.24], STONE);
    m.stone([-0.02, -half - 0.34, low - 0.16], [0.18, half + 0.34, low + 0.02], STONE);
    // The glass lies deep in the wall.
    for i in 1..w.wide * 2 {
        let u = -half + i as f32 * 0.5;
        m.stone([-0.03, u - 0.018, low], [0.015, u + 0.018, high], textures::DARK);
    }
    for i in 1..w.tall * 2 {
        let y = low + i as f32 * 0.5;
        m.stone([-0.03, -half, y - 0.014], [0.012, half, y + 0.014], textures::DARK);
    }
}

/// Ivy climbs where the sun does not come all day.
fn ivy(out: &mut Vec<f32>, foot: V3) {
    // Foot of the wall along `a` or `b`, where it looks to, and how high.
    let walls: [(V3, V3, f32, f32); 5] = [
        ([-6.2, 0.0, 8.5], [0.0, 0.0, 1.0], 2.6, 5.4),
        ([7.6, 0.0, 8.5], [0.0, 0.0, 1.0], 1.3, 3.4),
        ([8.5, 0.0, 3.2], [1.0, 0.0, 0.0], 3.4, 6.2),
        ([-8.5, 0.0, -3.4], [-1.0, 0.0, 0.0], 3.6, 7.0),
        ([-1.2, 0.0, -8.5], [0.0, 0.0, -1.0], 3.2, 6.4),
    ];
    for (n, (at, look, wide, tall)) in walls.into_iter().enumerate() {
        let side = [look[2], 0.0, -look[0]];
        for i in 0..(wide * tall * 34.0) as i32 {
            let own = hash(i, n as i32, 62);
            let more = hash(i, n as i32, 63);
            let u = unit(own, 0) * 2.0 - 1.0;
            // It ends in some long shoots.
            let reach = tall * (1.0 - u * u * 0.8) * (0.62 + 0.38 * sin_cos(u * 9.0 + n as f32).0.abs());
            let v = unit(own, 8) * unit(more, 8).max(0.3);
            leaf(out, add(add(foot, at), add(scale(side, u * wide), scale(look, 0.03 + 0.1 * unit(own, 16)))), v * reach, look, side, own, more);
        }
    }
    // And around the big tower.
    let ([a, b], radius, ..) = TOWERS[0];
    for i in 0..900 {
        let (own, more) = (hash(i, 9, 62), hash(i, 9, 63));
        let u = unit(own, 0) * 2.0 - 1.0;
        let (s, c) = sin_cos(-0.5 + u * 0.95);
        let look = [s, 0.0, c];
        let reach = 8.6 * (1.0 - u * u * 0.85) * (0.6 + 0.4 * sin_cos(u * 11.0).0.abs());
        let r = radius + 0.05 + 0.1 * unit(own, 16);
        leaf(out, add(foot, [a as f32 + s * r, 0.0, -b as f32 + c * r]), unit(own, 8) * unit(more, 8).max(0.3) * reach, look, [c, 0.0, -s], own, more);
    }
}

fn leaf(out: &mut Vec<f32>, foot: V3, up: f32, look: V3, side: V3, own: u32, more: u32) {
    let (u0, v0, u1, v1) = textures::block_uv(LEAVES);
    let size = 0.1 + 0.07 * unit(more, 0);
    let (s, c) = sin_cos((unit(more, 16) - 0.5) * 2.4);
    let normal = normalize(add(look, add(scale(side, (unit(own, 24) - 0.5) * 0.9), [0.0, 0.25 + 0.4 * unit(more, 24), 0.0])));
    let right = normalize(cross([0.0, 1.0, 0.0], normal));
    let over = cross(normal, right);
    let (along, across) = (add(scale(over, -c), scale(right, s)), add(scale(right, c), scale(over, s)));
    let at = |k: f32, j: f32| add(add(foot, [0.0, up, 0.0]), add(scale(along, k * size), scale(across, j * size)));
    let (u, v) = (0.1 + 0.6 * unit(own, 4), 0.1 + 0.6 * unit(own, 12));
    let uv = [[0.0, 0.1], [0.1, 0.2], [0.2, 0.1], [0.1, 0.0]].map(|d| (-(u0 + (u1 - u0) * (u + d[0])), v0 + (v1 - v0) * (v + d[1])));
    quad(out, [at(-0.7, 0.0), at(0.1, 0.85), at(1.25, 0.0), at(0.1, -0.85)], uv, 0.72 + 0.3 * unit(more, 8), normal);
}

pub(super) fn quad(out: &mut Vec<f32>, p: [V3; 4], uv: [(f32, f32); 4], light: f32, normal: V3) {
    let faces = dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), normal) > 0.0;
    for i in if faces { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] } {
        push_vertex(out, p[i], uv[i], light, normal, 0.0);
    }
}

/// A box with its own axes, its picture goes on every block of its length.
pub(super) fn cube(out: &mut Vec<f32>, middle: V3, axes: [V3; 3], half: V3, tile: block::Id, light: f32) {
    let _ = light;
    for k in 0..3 {
        let (a, b) = [(2, 1), (0, 2), (0, 1)][k];
        for end in [-1.0f32, 1.0] {
            let n = scale(axes[k], end);
            let shape = [[0.0, 0.0], [half[a] * 2.0, 0.0], [half[a] * 2.0, half[b] * 2.0], [0.0, half[b] * 2.0]];
            sheet(out, &shape, tile, |[u, v]| (add(add(middle, scale(n, half[k])), add(scale(axes[a], u - half[a]), scale(axes[b], v - half[b]))), n), |_| true);
        }
    }
}
