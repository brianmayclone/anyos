//! Walls, cut stones and curved surfaces that are not made of blocks. Their
//! materials go on across every edge, one tile for each block of size.

use alloc::vec::Vec;

use super::push_vertex;
use crate::block;
use crate::math::*;
use crate::textures;

const LIGHT: f32 = 0.95;
/// In the joints between two stones.
const JOINT: f32 = 0.4;

type Flat = [f32; 2];

/// What of a shape lies on one side of a line across it.
fn half(shape: &[Flat], axis: usize, at: f32, above: bool) -> Vec<Flat> {
    let over = |p: Flat| if above { p[axis] - at } else { at - p[axis] };
    let mut out = Vec::with_capacity(shape.len() + 1);
    for (i, &a) in shape.iter().enumerate() {
        let b = shape[(i + 1) % shape.len()];
        let (da, db) = (over(a), over(b));
        if da >= 0.0 {
            out.push(a);
        }
        if (da > 0.0 && db < 0.0) || (da < 0.0 && db > 0.0) {
            let t = da / (da - db);
            out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
    }
    out
}

/// A convex shape on a surface. `place` tells position and normal of a point
/// of it, `keep` whether a row of it is there.
pub fn sheet(out: &mut Vec<f32>, shape: &[Flat], tile: block::Id, place: impl Fn(Flat) -> (V3, V3), keep: impl Fn(i32) -> bool) {
    lit(out, shape, tile, LIGHT, place, keep);
}

fn lit(out: &mut Vec<f32>, shape: &[Flat], tile: block::Id, light: f32, place: impl Fn(Flat) -> (V3, V3), keep: impl Fn(i32) -> bool) {
    let (u0, v0, u1, v1) = textures::block_uv(tile);
    let ends = |k: usize| {
        let all = || shape.iter().map(|p| p[k]);
        (floor(all().fold(f32::MAX, f32::min) + 0.0005), floor(all().fold(f32::MIN, f32::max) - 0.0005))
    };
    let ((left, right), (low, high)) = (ends(0), ends(1));
    for row in (low..=high).filter(|row| keep(*row)) {
        let band = half(&half(shape, 1, row as f32, true), 1, row as f32 + 1.0, false);
        for column in left..=right {
            let part = half(&half(&band, 0, column as f32, true), 0, column as f32 + 1.0, false);
            if part.len() < 3 {
                continue;
            }
            let points: Vec<_> = part.iter().map(|&p| (p, place(p))).collect();
            let [a, b, c] = [0, 1, 2].map(|i| points[i].1 .0);
            let front = dot(cross(sub(b, a), sub(c, a)), points[0].1 .1) > 0.0;
            for i in 1..points.len() - 1 {
                for k in if front { [0, i, i + 1] } else { [0, i + 1, i] } {
                    let ([u, v], (at, normal)) = points[k];
                    let uv = (-(u0 + (u1 - u0) * (u - column as f32).clamp(0.0, 1.0)), v1 + (v0 - v1) * (v - row as f32).clamp(0.0, 1.0));
                    push_vertex(out, at, uv, light, normal, 0.0);
                }
            }
        }
    }
}

/// Builds in front of a wall: `out` of it, to the `side`, and up.
pub struct Mason<'a> {
    pub to: &'a mut Vec<f32>,
    /// Middle of the foot of the wall.
    pub at: V3,
    /// Direction out of the wall along x and z.
    pub out: [f32; 2],
    /// Works on what is behind the joints.
    pub deep: bool,
}

impl Mason<'_> {
    fn turn(&self, [out, side, up]: V3) -> V3 {
        let [x, z] = self.out;
        [x * out - z * side, up, z * out + x * side]
    }

    /// A flat shape across the axis `across` (0 out, 1 to the side, 2 up)
    /// that looks along it or the other way.
    pub fn flat(&mut self, across: usize, at: f32, forward: bool, shape: &[Flat], tile: block::Id, keep: impl Fn(i32) -> bool) {
        let mut normal = [0.0; 3];
        normal[across] = if forward { 1.0 } else { -1.0 };
        let normal = self.turn(normal);
        let (foot, turn) = (self.at, |p| self.turn(p));
        let place = |[u, v]: Flat| {
            // Whole blocks lie half beside the middle.
            let p = [[at, u - 0.5, v], [u, at, v], [v, u - 0.5, at]][across];
            (add(foot, turn(p)), normal)
        };
        let mut made = Vec::new();
        lit(&mut made, shape, tile, if self.deep { JOINT } else { LIGHT }, place, keep);
        self.to.append(&mut made);
    }

    /// The worn edge of a stone, seen from the front. It takes light from the
    /// side it leans to.
    pub fn worn(&mut self, at: f32, shape: &[Flat], lean: Flat, tile: block::Id) {
        let normal = self.turn(normalize([0.6, lean[0], lean[1]]));
        let place = |[side, up]: Flat| (add(self.at, self.turn([at, side, up])), normal);
        let mut made = Vec::new();
        sheet(&mut made, shape, tile, place, |_| true);
        self.to.append(&mut made);
    }

    /// A shape seen from the front, given to the side and up.
    pub fn front(&mut self, at: f32, forward: bool, shape: &[Flat], tile: block::Id, keep: impl Fn(i32) -> bool) {
        let shape: Vec<Flat> = shape.iter().map(|p| [p[0] + 0.5, p[1]]).collect();
        self.flat(0, at, forward, &shape, tile, keep);
    }

    /// A slab from side to side that is higher at one end, seen from above or
    /// from below.
    pub fn slope(&mut self, depth: [f32; 2], side: [f32; 2], up: [f32; 2], above: bool, tile: block::Id) {
        let rise = (up[1] - up[0]) / (side[1] - side[0]);
        let normal = scale(normalize([0.0, -rise, 1.0]), if above { 1.0 } else { -1.0 });
        let normal = self.turn(normal);
        let place = |[u, v]: Flat| (add(self.at, self.turn([v, u - 0.5, up[0] + (u - 0.5 - side[0]) * rise])), normal);
        let mut made = Vec::new();
        let [a, b] = side.map(|s| s + 0.5);
        sheet(&mut made, &[[a, depth[0]], [b, depth[0]], [b, depth[1]], [a, depth[1]]], tile, place, |_| true);
        self.to.append(&mut made);
    }

    /// A stone with straight edges.
    pub fn stone(&mut self, low: V3, high: V3, tile: block::Id) {
        let all = |_| true;
        let shape = |u: [f32; 2], v: [f32; 2]| [[u[0], v[0]], [u[1], v[0]], [u[1], v[1]], [u[0], v[1]]];
        let [a, b, c] = [0, 1, 2].map(|k| [low[k], high[k]]);
        let beside = b.map(|b| b + 0.5);
        for (end, forward) in [(0, false), (1, true)] {
            if forward {
                self.flat(0, a[end], forward, &shape(beside, c), tile, all);
            }
            self.flat(1, b[end], forward, &shape(a, c), tile, all);
            self.flat(2, c[end], forward, &shape(beside, a), tile, all);
        }
    }

    /// Ground that rises on its way out of the wall.
    pub fn ramp(&mut self, way: [f32; 2], side: [f32; 2], up: [f32; 2], tile: block::Id) {
        let rise = (up[1] - up[0]) / (way[1] - way[0]);
        let normal = self.turn(normalize([-rise, 0.0, 1.0]));
        let place = |[u, v]: Flat| (add(self.at, self.turn([v - 0.5, u - 0.5, up[0] + (v - 0.5 - way[0]) * rise])), normal);
        let mut made = Vec::new();
        let ([a, b], [c, d]) = (side.map(|s| s + 0.5), way.map(|s| s + 0.5));
        sheet(&mut made, &[[a, c], [b, c], [b, d], [a, d]], tile, place, |_| true);
        self.to.append(&mut made);
    }

    /// The front of a ring over half a circle, without joints.
    pub fn arch(&mut self, parts: usize, middle: f32, radii: [f32; 2], depth: f32, tile: block::Id) {
        let at = |i: usize, r: f32| {
            let (s, c) = sin_cos(core::f32::consts::PI * i as f32 / parts as f32);
            [c * r, middle + s * r]
        };
        for i in 0..parts {
            self.front(depth, true, &[at(i, radii[0]), at(i, radii[1]), at(i + 1, radii[1]), at(i + 1, radii[0])], tile, |_| true);
        }
    }

    /// A stone of an arch between two angles, counted from the side.
    pub fn wedge(&mut self, middle: f32, angles: [f32; 2], radii: [f32; 2], depth: [f32; 2], tile: block::Id) {
        let at = |angle: f32, r: f32| {
            let (s, c) = sin_cos(angle);
            [c * r, middle + s * r]
        };
        let ring = [at(angles[0], radii[0]), at(angles[0], radii[1]), at(angles[1], radii[1]), at(angles[1], radii[0])];
        self.front(depth[1], true, &ring, tile, |_| true);
        let inside = scale([ring[0][0] + ring[2][0], ring[0][1] + ring[2][1], 0.0], 0.5);
        for i in 0..4 {
            let (a, b) = (ring[i], ring[(i + 1) % 4]);
            let along = [b[0] - a[0], b[1] - a[1], 0.0];
            let long = length(along);
            let mut n = [along[1] / long, -along[0] / long];
            if n[0] * (a[0] - inside[0]) + n[1] * (a[1] - inside[1]) < 0.0 {
                n = [-n[0], -n[1]];
            }
            let normal = self.turn([0.0, n[0], n[1]]);
            let points = |[u, v]: Flat| {
                let t = u / long;
                (add(self.at, self.turn([v, a[0] + along[0] * t, a[1] + along[1] * t])), normal)
            };
            let mut made = Vec::new();
            sheet(&mut made, &[[0.0, depth[0]], [long, depth[0]], [long, depth[1]], [0.0, depth[1]]], tile, points, |_| true);
            self.to.append(&mut made);
        }
    }
}
