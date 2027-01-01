//! Shadows of the newspaper machine, worked out once by the processor: one
//! picture of depths as the sun sees it, and for every corner how much of the
//! room it sees, from pictures of depths taken from all around.

use alloc::vec;
use alloc::vec::Vec;

use super::reader_room::SUN;
use super::shape::FLOATS;
use crate::math::*;

/// Middle and half size of what throws shadows.
const MIDDLE: V3 = [40.0, 230.0, -20.0];
const HALF: f32 = 1000.0;

/// A view along a direction, without perspective.
#[derive(Clone, Copy)]
struct View {
    u: V3,
    v: V3,
    d: V3,
}
impl View {
    fn new(d: V3) -> View {
        let d = normalize(d);
        let u = normalize(cross(if d[1].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }, d));
        View { u, v: cross(d, u), d }
    }
    /// 0 to 1 across the picture, and how near it is to the light in points.
    fn see(&self, p: V3) -> V3 {
        let q = sub(p, MIDDLE);
        [dot(q, self.u) / (2.0 * HALF) + 0.5, dot(q, self.v) / (2.0 * HALF) + 0.5, dot(q, self.d)]
    }
}

pub struct Depths {
    view: View,
    side: usize,
    near: Vec<f32>,
}
impl Depths {
    fn new(d: V3, side: usize) -> Depths {
        Depths { view: View::new(d), side, near: vec![-9e3; side * side] }
    }
    fn cast(&mut self, corners: &[V3]) {
        let side = self.side;
        let size = side as f32;
        for t in corners.chunks_exact(3) {
            let p = [t[0], t[1], t[2]].map(|p| { let [x, y, z] = self.view.see(p); [x * size - 0.5, y * size - 0.5, z] });
            let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]);
            if area.abs() < 1e-4 {
                continue;
            }
            let span = |k: usize| {
                let (lo, hi) = (p[0][k].min(p[1][k]).min(p[2][k]), p[0][k].max(p[1][k]).max(p[2][k]));
                ((floor(lo) + 1.0).max(0.0) as usize, (floor(hi) + 1.0).clamp(0.0, size) as usize)
            };
            let ((x0, x1), (y0, y1)) = (span(0), span(1));
            let over = 1.0 / area;
            for y in y0..y1 {
                for x in x0..x1 {
                    let (x1, y1) = (x as f32, y as f32);
                    let edge = |a: V3, b: V3| ((b[0] - a[0]) * (y1 - a[1]) - (b[1] - a[1]) * (x1 - a[0])) * over;
                    let (a, b) = (edge(p[1], p[2]), edge(p[2], p[0]));
                    let c = 1.0 - a - b;
                    if a < 0.0 || b < 0.0 || c < 0.0 {
                        continue;
                    }
                    let z = a * p[0][2] + b * p[1][2] + c * p[2][2];
                    let old = &mut self.near[y * side + x];
                    *old = old.max(z);
                }
            }
        }
    }
    /// 1 where nothing stands between this place and the light, soft at edges.
    fn open(&self, p: V3, slack: f32) -> f32 {
        let [x, y, z] = self.view.see(p);
        let size = self.side as f32;
        let (x, y) = (x * size - 0.5, y * size - 0.5);
        if x < 0.0 || y < 0.0 || x >= size - 1.0 || y >= size - 1.0 {
            return 1.0;
        }
        let (i, j) = (x as usize, y as usize);
        let (a, b) = (x - i as f32, y - j as f32);
        let free = |i: usize, j: usize| if self.near[j * self.side + i] <= z + slack { 1.0 } else { 0.0 };
        mix(mix(free(i, j), free(i + 1, j), a), mix(free(i, j + 1), free(i + 1, j + 1), a), b)
    }
}

pub const SUN_SIDE: usize = 1024;
const AO_SIDE: usize = 360;
const AROUND: usize = 24;

/// Goes on from picture to picture, so that the game does not stand still.
pub struct Bake {
    /// All triangles that throw shadows, corner by corner.
    corners: Vec<V3>,
    sun: Depths,
    /// Place and direction of everything that gets shadows.
    spots: Vec<(V3, V3)>,
    /// Which of them a corner has. Neighbours in a field share theirs.
    which: Vec<u32>,
    light: Vec<[f32; 2]>,
    next: usize,
}
impl Bake {
    pub fn new() -> Bake {
        Bake { corners: Vec::new(), sun: Depths::new(SUN, SUN_SIDE), spots: Vec::new(), which: Vec::new(), light: Vec::new(), next: 0 }
    }
    /// Add a mesh that stands at `m`. Returns where its corners begin.
    pub fn add(&mut self, v: &[f32], m: &M4, casts: bool) -> usize {
        let first = self.which.len();
        for v in v.chunks_exact(FLOATS) {
            let spot = (point(m, [v[0], v[1], v[2]]), normalize(direction(m, [v[3], v[4], v[5]])));
            let back = self.spots.iter().rev().take(5).position(|s| *s == spot);
            self.which.push((self.spots.len() - back.map_or(0, |n| n + 1)) as u32);
            if back.is_none() {
                self.spots.push(spot);
            }
        }
        if casts {
            for (t, v) in self.which[first..].chunks_exact(3).zip(v.chunks_exact(3 * FLOATS)) {
                // Glass is clear, and the smallest screws throw nothing.
                let t = [0, 1, 2].map(|i| self.spots[t[i] as usize]);
                let size = cross(sub(t[1].0, t[0].0), sub(t[2].0, t[0].0));
                if v[9] < 3.0 && dot(size, size) > 9.0 {
                    self.corners.extend(t.iter().map(|t| t.0));
                }
            }
        }
        first
    }
    /// One more direction. True once all are done.
    pub fn step(&mut self) -> bool {
        if self.next == 0 {
            self.light = vec![[0.0, 1e-3]; self.spots.len()];
            self.sun.cast(&self.corners);
        }
        if self.next >= AROUND {
            return true;
        }
        // Evenly over the upper half, a little below the horizon as well.
        let k = (self.next as f32 + 0.5) / AROUND as f32;
        let y = 1.0 - k * 1.08;
        let r = sqrt((1.0 - y * y).max(0.0));
        let a = self.next as f32 * 2.399_963;
        let d = [cos(a) * r, y, sin(a) * r];
        let mut view = Depths::new(d, AO_SIDE);
        view.cast(&self.corners);
        for ((p, n), l) in self.spots.iter().zip(&mut self.light) {
            let k = dot(*n, view.view.d);
            if k > 0.02 {
                l[0] += k * view.open(add(*p, scale(*n, 5.0)), 4.0);
                l[1] += k;
            }
        }
        self.next += 1;
        self.next >= AROUND
    }
    /// How much of the room a corner sees and whether the sun reaches it.
    pub fn light(&self, n: usize) -> [f32; 2] {
        let n = self.which[n] as usize;
        let ([a, b], (p, d)) = (self.light[n], self.spots[n]);
        let all = (a / b) * (b * 3.4 / AROUND as f32).clamp(0.35, 1.0);
        (all.clamp(0.0, 1.0), self.sun.open(add(p, scale(d, 3.0)), 3.0)).into()
    }
    /// The depths for the shader, high and low byte.
    pub fn picture(&self) -> Vec<u8> {
        self.sun.near.iter().flat_map(|z| {
            let v = ((z / (2.0 * HALF) + 0.5).clamp(0.0, 1.0) * 65535.0) as u32;
            [(v >> 8) as u8, v as u8, 0, 255]
        }).collect()
    }
    /// From a place to the picture and its depth, 0 to 1 each.
    pub fn matrix(&self) -> M4 {
        let View { u, v, d } = self.sun.view;
        let k = 1.0 / (2.0 * HALF);
        let mut m = [0.0; 16];
        for (row, axis) in [u, v, d].into_iter().enumerate() {
            for c in 0..3 {
                m[c * 4 + row] = axis[c] * k;
            }
            m[12 + row] = 0.5 - dot(axis, MIDDLE) * k;
        }
        m[15] = 1.0;
        m
    }
}
