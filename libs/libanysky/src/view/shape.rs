//! Builds triangles from machine parts: boxes, tubes, balls, gears, rings.
//! Every corner has a place, a direction and a paint.

use alloc::vec::Vec;

use crate::math::*;

/// Red, green, blue and what it is made of: 0 dull to 1 polished metal,
/// 1 to 2 glows by itself, 2 to 3 glows at night.
pub type Paint = [f32; 4];

pub const FLOATS: usize = 10;

pub const BRASS: Paint = [0.78, 0.55, 0.22, 0.95];
pub const COPPER: Paint = [0.74, 0.38, 0.22, 0.9];
pub const VERDIGRIS: Paint = [0.33, 0.56, 0.48, 0.45];
pub const IRON: Paint = [0.20, 0.21, 0.24, 0.6];
pub const STEEL: Paint = [0.48, 0.51, 0.55, 0.75];
pub const WOOD: Paint = [0.44, 0.27, 0.15, 0.0];
pub const DARK_WOOD: Paint = [0.27, 0.16, 0.10, 0.0];
pub const BRICK: Paint = [0.52, 0.26, 0.19, 0.0];
pub const PLASTER: Paint = [0.74, 0.65, 0.50, 0.0];
pub const STONE: Paint = [0.42, 0.40, 0.38, 0.0];
pub const LEATHER: Paint = [0.40, 0.22, 0.12, 0.1];
pub const CANVAS: Paint = [0.80, 0.68, 0.48, 0.05];
pub const COAL: Paint = [0.09, 0.09, 0.10, 0.1];
pub const WINDOW: Paint = [1.0, 0.70, 0.30, 2.9];
pub const FIRE: Paint = [1.0, 0.42, 0.10, 1.95];
pub const LAMP: Paint = [1.0, 0.80, 0.45, 2.95];
pub const GREEN_TUBE: Paint = [0.25, 0.85, 0.42, 1.45];
pub const BLUE_GLASS: Paint = [0.30, 0.48, 0.60, 0.9];

pub struct Shape {
    pub v: Vec<f32>,
    pub m: M4,
    pub paint: Paint,
}

impl Default for Shape {
    fn default() -> Self {
        Shape { v: Vec::new(), m: ONE, paint: STONE }
    }
}

impl Shape {
    pub fn count(&self) -> i32 {
        (self.v.len() / FLOATS) as i32
    }
    pub fn paint(&mut self, paint: Paint) -> &mut Self {
        self.paint = paint;
        self
    }
    /// Do something in a place of its own.
    pub fn within(&mut self, m: M4, f: impl FnOnce(&mut Shape)) -> &mut Self {
        let old = self.m;
        self.m = mul(&old, &m);
        f(self);
        self.m = old;
        self
    }

    fn corner(&mut self, p: V3, n: V3) {
        let (p, n) = (point(&self.m, p), normalize(direction(&self.m, n)));
        self.v.extend_from_slice(&[p[0], p[1], p[2], n[0], n[1], n[2]]);
        self.v.extend_from_slice(&self.paint);
    }
    pub fn tri(&mut self, p: [V3; 3], n: [V3; 3]) {
        for i in 0..3 {
            self.corner(p[i], n[i]);
        }
    }
    /// Four corners, counted against the clock when seen from outside.
    pub fn quad(&mut self, p: [V3; 4]) -> &mut Self {
        let n = normalize(cross(sub(p[1], p[0]), sub(p[3], p[0])));
        self.quad_n(p, [n; 4])
    }
    pub fn quad_n(&mut self, p: [V3; 4], n: [V3; 4]) -> &mut Self {
        self.tri([p[0], p[1], p[2]], [n[0], n[1], n[2]]);
        self.tri([p[0], p[2], p[3]], [n[0], n[2], n[3]]);
        self
    }

    /// A box that stands on `at`, its middle below.
    pub fn block(&mut self, at: V3, size: V3) -> &mut Self {
        self.taper(at, size, 1.0)
    }
    /// A box whose top is smaller or larger by this factor.
    pub fn taper(&mut self, [x, y, z]: V3, [w, h, d]: V3, top: f32) -> &mut Self {
        let (a, b) = (w / 2.0, d / 2.0);
        let (c, e) = (a * top, b * top);
        let lo = [[x - a, y, z - b], [x + a, y, z - b], [x + a, y, z + b], [x - a, y, z + b]];
        let hi = [[x - c, y + h, z - e], [x + c, y + h, z - e], [x + c, y + h, z + e], [x - c, y + h, z + e]];
        self.quad([hi[3], hi[2], hi[1], hi[0]]);
        self.quad([lo[0], lo[1], lo[2], lo[3]]);
        for i in 0..4 {
            let k = (i + 1) % 4;
            self.quad([lo[k], lo[i], hi[i], hi[k]]);
        }
        self
    }
    /// A roof with its ridge along x.
    pub fn gable(&mut self, [x, y, z]: V3, [w, h, d]: V3) -> &mut Self {
        let (a, b) = (w / 2.0, d / 2.0);
        let (r0, r1) = ([x - a, y + h, z], [x + a, y + h, z]);
        self.quad([[x - a, y, z + b], [x + a, y, z + b], r1, r0]);
        self.quad([[x + a, y, z - b], [x - a, y, z - b], r0, r1]);
        self.quad([[x + a, y, z + b], [x + a, y, z - b], r1, r1]);
        let n = [1.0, 0.0, 0.0];
        self.tri([[x + a, y, z + b], [x + a, y, z - b], r1], [n; 3]);
        let n = [-1.0, 0.0, 0.0];
        self.tri([[x - a, y, z - b], [x - a, y, z + b], r0], [n; 3]);
        self
    }
    /// A round body from one point to another.
    pub fn tube(&mut self, from: V3, to: V3, r0: f32, r1: f32, sides: usize) -> &mut Self {
        let axis = normalize(sub(to, from));
        let help = if axis[1].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        let u = normalize(cross(help, axis));
        let v = cross(axis, u);
        let slope = (r0 - r1) / length(sub(to, from)).max(1e-4);
        let ring = |i: usize| {
            let a = i as f32 * TAU / sides as f32;
            add(scale(u, cos(a)), scale(v, sin(a)))
        };
        for i in 0..sides {
            let (d, e) = (ring(i), ring(i + 1));
            let (n, m) = (add(d, scale(axis, slope)), add(e, scale(axis, slope)));
            let at = |o: V3, d: V3, r: f32| add(o, scale(d, r));
            self.quad_n([at(from, d, r0), at(from, e, r0), at(to, e, r1), at(to, d, r1)], [n, m, m, n]);
            if r1 > 0.0 {
                self.tri([to, at(to, d, r1), at(to, e, r1)], [axis; 3]);
            }
            if r0 > 0.0 {
                self.tri([from, at(from, e, r0), at(from, d, r0)], [scale(axis, -1.0); 3]);
            }
        }
        self
    }
    /// A tube that stands upright.
    pub fn post(&mut self, [x, y, z]: V3, h: f32, r: f32, sides: usize) -> &mut Self {
        self.tube([x, y, z], [x, y + h, z], r, r, sides)
    }
    /// The part of an ellipsoid between two heights, -1 to 1.
    pub fn cap(&mut self, c: V3, r: V3, sides: usize, rows: usize, low: f32, high: f32) -> &mut Self {
        let row = |j: usize| {
            let y = mix(low, high, j as f32 / rows as f32);
            // Rings closer together where it is round.
            let y = sin(y * PI / 2.0);
            (y, sqrt(1.0 - y * y))
        };
        let at = |i: usize, (y, k): (f32, f32)| {
            let a = i as f32 * TAU / sides as f32;
            [cos(a) * k, y, -sin(a) * k]
        };
        for j in 0..rows {
            let (lo, hi) = (row(j), row(j + 1));
            for i in 0..sides {
                let n = [at(i, lo), at(i + 1, lo), at(i + 1, hi), at(i, hi)];
                let p = n.map(|n| [c[0] + n[0] * r[0], c[1] + n[1] * r[1], c[2] + n[2] * r[2]]);
                let n = n.map(|n| [n[0] / r[0], n[1] / r[1], n[2] / r[2]]);
                self.quad_n(p, n);
            }
        }
        self
    }
    pub fn ball(&mut self, c: V3, r: V3, sides: usize) -> &mut Self {
        self.cap(c, r, sides, (sides / 2).max(3), -1.0, 1.0)
    }
    pub fn dome(&mut self, c: V3, r: V3, sides: usize) -> &mut Self {
        self.cap(c, r, sides, (sides / 4).max(3), 0.0, 1.0)
    }
    /// A ring around the y axis.
    pub fn ring(&mut self, c: V3, big: f32, small: f32, sides: usize) -> &mut Self {
        const ROUND: usize = 6;
        let at = |i: usize, j: usize| {
            let (a, b) = (i as f32 * TAU / sides as f32, j as f32 * TAU / ROUND as f32);
            let n = [cos(a) * cos(b), sin(b), -sin(a) * cos(b)];
            ([c[0] + cos(a) * big + n[0] * small, c[1] + n[1] * small, c[2] - sin(a) * big + n[2] * small], n)
        };
        for i in 0..sides {
            for j in 0..ROUND {
                let q = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
                self.quad_n(q.map(|t| t.0), q.map(|t| t.1));
            }
        }
        self
    }
    /// A toothed wheel around the z axis with spokes and hub.
    pub fn gear(&mut self, r: f32, thick: f32, teeth: usize) -> &mut Self {
        let half = thick / 2.0;
        let n = teeth * 4;
        let inner = r * 0.62;
        let at = |i: usize, r: f32, z: f32| {
            let a = i as f32 * TAU / n as f32;
            [cos(a) * r, sin(a) * r, z]
        };
        let out = |i: usize| if i % 4 < 2 { r } else { r * 0.84 };
        for i in 0..n {
            let (o, p) = (out(i), out(i + 1));
            // The flank belongs to the corner after it.
            let (a, b) = (at(i, o, half), at(i + 1, o, half));
            let (c, d) = (at(i, inner, half), at(i + 1, inner, half));
            let back = |v: V3| [v[0], v[1], -v[2]];
            self.quad([c, a, b, d]);
            self.quad([back(d), back(b), back(a), back(c)]);
            self.quad([back(a), back(b), b, a]);
            self.quad([d, back(d), back(c), c]);
            if o != p {
                let e = at(i + 1, p, half);
                if o > p { self.quad([b, back(b), back(e), e]) } else { self.quad([e, back(e), back(b), b]) };
            }
        }
        for k in 0..3 {
            self.within(turned(2, k as f32 * PI / 3.0), |s| {
                s.block([0.0, -r * 0.07, 0.0], [inner * 2.04, r * 0.14, thick * 0.7]);
            });
        }
        self.tube([0.0, 0.0, -thick * 0.8], [0.0, 0.0, thick * 0.8], r * 0.2, r * 0.2, 8)
    }
    /// A spoked wheel around the z axis.
    pub fn wheel(&mut self, r: f32, thick: f32, spokes: usize) -> &mut Self {
        self.within(turned(0, PI / 2.0), |s| { s.ring([0.0; 3], r - thick / 2.0, thick / 2.0, 14); });
        for k in 0..spokes {
            let a = k as f32 * TAU / spokes as f32;
            self.tube([0.0; 3], [cos(a) * r * 0.94, sin(a) * r * 0.94, 0.0], thick * 0.22, thick * 0.22, 4);
        }
        self.tube([0.0, 0.0, -thick * 0.7], [0.0, 0.0, thick * 0.7], thick * 0.6, thick * 0.6, 6)
    }
    /// Little heads along a circle around the y axis.
    pub fn rivets(&mut self, c: V3, r: f32, size: f32, count: usize) -> &mut Self {
        for i in 0..count {
            let a = i as f32 * TAU / count as f32;
            self.block([c[0] + cos(a) * r, c[1] - size / 2.0, c[2] + sin(a) * r], [size; 3]);
        }
        self
    }
    pub fn append(&mut self, other: &Shape) {
        for v in other.v.chunks_exact(FLOATS) {
            let (p, n) = (point(&self.m, [v[0], v[1], v[2]]), direction(&self.m, [v[3], v[4], v[5]]));
            self.v.extend_from_slice(&[p[0], p[1], p[2], n[0], n[1], n[2]]);
            self.v.extend_from_slice(&v[6..10]);
        }
    }
}
