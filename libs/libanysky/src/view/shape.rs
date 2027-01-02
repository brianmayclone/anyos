//! Builds triangles from machine parts: boxes, tubes, balls, gears, rings.
//! Every corner has a place, a direction, a paint and a place on the surface
//! of what it is made of (`skin`).

use alloc::boxed::Box;
use alloc::vec::Vec;

use super::parts::Parts;
use super::skin::*;
use crate::math::*;

/// Red, green, blue and what it is made of: 0 dull to 1 polished metal,
/// 1 to 2 glows by itself, 2 to 3 glows at night. From 3 on it is clear glass,
/// up to 4 for something nobody can look through.
pub type Paint = [f32; 4];

/// Place 3, direction 3, paint 4, surface 4: across, along, which one, and the
/// angle of "across" around the direction.
pub const FLOATS: usize = 14;

pub const BRASS: Paint = [0.70, 0.565, 0.36, 0.95];
pub const COPPER: Paint = [0.70, 0.45, 0.345, 0.92];
pub const VERDIGRIS: Paint = [0.31, 0.405, 0.37, 0.40];
pub const IRON: Paint = [0.32, 0.32, 0.34, 0.75];
pub const STEEL: Paint = [0.60, 0.61, 0.63, 0.9];
pub const WOOD: Paint = [0.44, 0.34, 0.25, 0.0];
pub const DARK_WOOD: Paint = [0.32, 0.22, 0.16, 0.0];
pub const BRICK: Paint = [0.47, 0.30, 0.245, 0.0];
pub const SOOT_BRICK: Paint = [0.46, 0.31, 0.26, 0.0];
pub const PLASTER: Paint = [0.60, 0.56, 0.48, 0.0];
pub const STONE: Paint = [0.42, 0.42, 0.40, 0.0];
pub const LEATHER: Paint = [0.38, 0.20, 0.12, 0.1];
pub const CANVAS: Paint = [0.70, 0.60, 0.44, 0.05];
pub const COAL: Paint = [0.13, 0.13, 0.14, 0.1];
/// Roofs: old copper, dark sheet and burnt clay.
pub const COPPER_ROOF: Paint = [0.50, 0.38, 0.32, 0.7];
pub const SHEET_ROOF: Paint = [0.34, 0.35, 0.37, 0.6];
pub const CLAY: Paint = [0.44, 0.29, 0.24, 0.0];
/// Sheets of a boiler, painted long ago.
pub const BOILER: Paint = [0.40, 0.30, 0.25, 0.6];
pub const HULL_SKIN: Paint = [0.60, 0.50, 0.38, 0.8];
pub const RUBBER: Paint = [0.12, 0.12, 0.125, 0.0];
pub const LEAVES: Paint = [0.33, 0.36, 0.15, 0.0];
pub const WINDOW: Paint = [1.0, 0.70, 0.30, 2.9];
pub const FIRE: Paint = [1.0, 0.42, 0.10, 1.95];
pub const LAMP: Paint = [1.0, 0.80, 0.45, 2.95];
pub const GREEN_TUBE: Paint = [0.10, 0.50, 0.27, 1.14];
pub const GREEN_LIGHT: Paint = [0.20, 1.0, 0.45, 1.95];
pub const BLUE_GLASS: Paint = [0.30, 0.48, 0.60, 0.9];

/// The surface that goes with a paint. `Shape::of` takes another one.
fn skin_of(p: Paint) -> f32 {
    match p {
        IRON | BOILER => PLATE,
        BRASS | STEEL => BRUSHED,
        COPPER => PATINA,
        VERDIGRIS | COPPER_ROOF | SHEET_ROOF => SEAM,
        WOOD | DARK_WOOD => PLANKS,
        BRICK | SOOT_BRICK => BRICKS,
        PLASTER => LIME,
        STONE => ASHLAR,
        CLAY => SHINGLE,
        CANVAS => CLOTH,
        HULL_SKIN => HULL,
        COAL | LEAVES => ROUGH,
        _ if p[3] >= 3.0 => PLAIN,
        _ if p[3] >= 0.5 && p[3] <= 1.0 => BRUSHED,
        _ => PLAIN,
    }
}

/// How exactly something is built.
#[derive(Clone, Copy)]
pub struct Detail {
    /// Rounder and with surfaces, for real graphics cards.
    pub fine: bool,
    /// How large a pixel is there. What is smaller is left out, 0 shows all.
    pub dot: f32,
}

impl Detail {
    pub const BEST: Detail = Detail { fine: true, dot: 0.0 };
}

pub struct Shape {
    pub v: Vec<f32>,
    pub m: M4,
    pub paint: Paint,
    pub skin: f32,
    /// As in `Detail`.
    pub fine: bool,
    pub dot: f32,
    /// Parts of its size that count when something is left out: less where
    /// the processor has to draw it all.
    pub thrift: f32,
    /// What was built before, only for things that move.
    pub parts: Option<Box<Parts>>,
    /// It will be turned about, all its sides may be seen.
    pub rolls: bool,
    /// Instruments whose needles are drawn later, as the world has it. Without
    /// a list, as on icons, they are built in at rest.
    pub dials: Option<Vec<Mounted>>,
}

/// Where an instrument sits, which one it is and its radius.
pub type Mounted = (M4, super::dials::Dial, f32);

/// Places on a circle, worked out once for all rows of a body.
struct Circle {
    at: [[f32; 2]; Circle::MOST],
    sides: usize,
}
impl Circle {
    const MOST: usize = 65;
    fn new(sides: usize) -> Circle {
        let mut at = [[0.0; 2]; Circle::MOST];
        for (i, a) in at.iter_mut().enumerate().take(sides + 1) {
            *a = Circle::find(i, sides);
        }
        Circle { at, sides }
    }
    fn find(i: usize, sides: usize) -> [f32; 2] {
        let a = i as f32 * TAU / sides as f32;
        [cos(a), sin(a)]
    }
    fn at(&self, i: usize) -> [f32; 2] {
        if i < Circle::MOST { self.at[i] } else { Circle::find(i, self.sides) }
    }
}

/// For pictures without a graphics card.
pub const THRIFT: f32 = 0.33;

impl Default for Shape {
    fn default() -> Self {
        Shape { v: Vec::new(), m: ONE, paint: STONE, skin: ASHLAR, fine: false, dot: 0.0, thrift: 1.0, parts: None, rolls: false, dials: None }
    }
}

impl Shape {
    pub fn new(how: Detail) -> Shape {
        Shape { fine: how.fine, dot: how.dot, thrift: if how.fine { 1.0 } else { THRIFT }, ..Shape::default() }
    }
    /// One that lists its instruments instead of drawing their needles.
    pub fn live(how: Detail) -> Shape {
        Shape { dials: Some(Vec::new()), ..Shape::new(how) }
    }
    /// How large something is on the screen, in pixels.
    pub fn pixels(&self, size: f32) -> f32 {
        if self.dot <= 0.0 { 1e6 } else { self.thrift * size * length([self.m[0], self.m[1], self.m[2]]) / self.dot }
    }
    /// Nobody would see it. Lamps are always seen.
    fn tiny(&self, size: f32) -> bool {
        self.dot > 0.0 && self.paint[3] <= 1.0 && self.pixels(size) < 1.0
    }
    /// Too far away for cleats, bolts and small gears.
    pub fn far(&self) -> bool {
        self.dot > 0.015
    }
    pub fn count(&self) -> i32 {
        (self.v.len() / FLOATS) as i32
    }
    pub fn paint(&mut self, paint: Paint) -> &mut Self {
        self.paint = paint;
        self.skin = skin_of(paint);
        self
    }
    /// Made of something else than its paint says.
    pub fn of(&mut self, skin: f32) -> &mut Self {
        self.skin = skin;
        self
    }
    /// So many sides that a circle of this radius looks round.
    fn round(&self, sides: usize, r: f32) -> usize {
        let most = if self.fine && sides >= 6 { sides * 2 } else { sides };
        if self.dot <= 0.0 { most } else { most.min((sqrt(self.pixels(r)) * 3.0) as usize + 3) }
    }
    /// Do something in a place of its own.
    pub fn within(&mut self, m: M4, f: impl FnOnce(&mut Shape)) -> &mut Self {
        let old = self.m;
        self.m = mul(&old, &m);
        f(self);
        self.m = old;
        self
    }

    fn ready(&self, p: V3, n: V3, uv: [f32; 2], t: V3) -> [f32; FLOATS] {
        let (p, n) = (point(&self.m, p), normalize(direction(&self.m, n)));
        // The shader finds a first direction by itself, only the turn from it
        // is kept. Small things that move do without.
        let turn = if self.fine {
            let t = direction(&self.m, t);
            let a = if n[1].abs() <= 0.99 { normalize([n[2], 0.0, -n[0]]) } else { [1.0, 0.0, 0.0] };
            atan2(dot(t, cross(n, a)), dot(t, a))
        } else {
            0.0
        };
        let c = self.paint;
        [p[0], p[1], p[2], n[0], n[1], n[2], c[0], c[1], c[2], c[3], uv[0], uv[1], self.skin, turn]
    }
    /// `t` points along the first direction of the surface.
    pub fn corner(&mut self, p: V3, n: V3, uv: [f32; 2], t: V3) {
        let ready = self.ready(p, n, uv, t);
        self.v.extend_from_slice(&ready);
    }
    /// Lay the surface flat on corners that lie in one plane. Boards run along
    /// the longer side.
    fn lay(&self, p: &[V3], up: V3) -> ([[f32; 2]; 4], V3) {
        let u = normalize(sub(p[1], p[0]));
        let n = normalize(cross(u, sub(up, p[0])));
        let v = cross(n, u);
        let long = self.skin == PLANKS && dot(sub(up, p[0]), v).abs() > 1.6 * length(sub(p[1], p[0]));
        let (u, v) = if long { (v, scale(u, -1.0)) } else { (u, v) };
        let k = 1.0 / SIZES[self.skin as usize & 15];
        let mut uv = [[0.0; 2]; 4];
        for (uv, q) in uv.iter_mut().zip(p) {
            let d = sub(*q, p[0]);
            *uv = [dot(d, u) * k, dot(d, v) * k];
        }
        (uv, u)
    }
    pub fn tri(&mut self, p: [V3; 3], n: [V3; 3]) {
        let (uv, t) = self.lay(&p, p[2]);
        for i in 0..3 {
            self.corner(p[i], n[i], uv[i], t);
        }
    }
    /// Four corners, counted against the clock when seen from outside.
    pub fn quad(&mut self, p: [V3; 4]) -> &mut Self {
        let n = normalize(cross(sub(p[1], p[0]), sub(p[3], p[0])));
        self.quad_n(p, [n; 4])
    }
    pub fn quad_n(&mut self, p: [V3; 4], n: [V3; 4]) -> &mut Self {
        let (uv, t) = self.lay(&p, p[3]);
        self.quad_uv(p, n, uv, [t; 4])
    }
    fn quad_uv(&mut self, p: [V3; 4], n: [V3; 4], uv: [[f32; 2]; 4], t: [V3; 4]) -> &mut Self {
        let c: [[f32; FLOATS]; 4] = core::array::from_fn(|i| self.ready(p[i], n[i], uv[i], t[i]));
        for i in [0, 1, 2, 0, 2, 3] {
            self.v.extend_from_slice(&c[i]);
        }
        self
    }

    /// A box that stands on `at`, its middle below.
    pub fn block(&mut self, at: V3, size: V3) -> &mut Self {
        self.taper(at, size, 1.0)
    }
    /// A box whose top is smaller or larger by this factor.
    pub fn taper(&mut self, [x, y, z]: V3, [w, h, d]: V3, top: f32) -> &mut Self {
        if self.tiny(w.max(h).max(d)) {
            return self;
        }
        let (a, b) = (w / 2.0, d / 2.0);
        let (c, e) = (a * top, b * top);
        let lo = [[x - a, y, z - b], [x + a, y, z - b], [x + a, y, z + b], [x - a, y, z + b]];
        let hi = [[x - c, y + h, z - e], [x + c, y + h, z - e], [x + c, y + h, z + e], [x - c, y + h, z + e]];
        self.quad([hi[3], hi[2], hi[1], hi[0]]);
        // From far away nobody sees what looks down.
        let upright = !self.rolls && self.m[5] > 0.9 * length([self.m[4], self.m[5], self.m[6]]);
        if self.dot <= 0.0 || !upright {
            self.quad([lo[0], lo[1], lo[2], lo[3]]);
        }
        // Rails and sleepers are too low there to have sides.
        if self.thrift < 1.0 && self.dot > 0.0 && upright && self.pixels(h) < 0.5 {
            return self;
        }
        for i in 0..4 {
            let k = (i + 1) % 4;
            self.quad([lo[k], lo[i], hi[i], hi[k]]);
        }
        self
    }
    /// A roof with its ridge along x and a little thickness at its edges.
    pub fn gable(&mut self, [x, y, z]: V3, [w, h, d]: V3) -> &mut Self {
        const T: f32 = 0.05;
        let (a, b) = (w / 2.0, d / 2.0);
        let (r0, r1) = ([x - a, y + h, z], [x + a, y + h, z]);
        self.quad([[x - a, y, z + b], [x + a, y, z + b], r1, r0]);
        self.quad([[x + a, y, z - b], [x - a, y, z - b], r0, r1]);
        let low = |p: V3| [p[0], p[1] - T, p[2]];
        for (p, q) in [([x - a, y, z + b], [x + a, y, z + b]), ([x + a, y, z - b], [x - a, y, z - b]), ([x + a, y, z + b], r1), (r1, [x + a, y, z - b]), ([x - a, y, z - b], r0), (r0, [x - a, y, z + b])] {
            self.quad([low(p), low(q), q, p]);
        }
        let i = a - 0.06;
        self.tri([[x + i, y - T, z + b], [x + i, y - T, z - b], [x + i, y + h - T, z]], [[1.0, 0.0, 0.0]; 3]);
        self.tri([[x - i, y - T, z - b], [x - i, y - T, z + b], [x - i, y + h - T, z]], [[-1.0, 0.0, 0.0]; 3]);
        self
    }
    /// A body turned around the y axis from heights and radii, bottom first.
    /// `soft`: light flows over the edges.
    pub fn lathe(&mut self, c: V3, profile: &[[f32; 2]], sides: usize, soft: bool) -> &mut Self {
        let most = profile.iter().fold(0.0f32, |m, p| m.max(p[1]));
        let high = profile.iter().fold(0.0f32, |m, p| m.max((p[0] - profile[0][0]).abs()));
        if self.tiny(high.max(most * 2.0)) {
            return self;
        }
        let sides = self.round(sides, most);
        let k = 1.0 / SIZES[self.skin as usize & 15];
        let turns = floor(TAU * most * k + 0.5).max(1.0);
        let slope = |i: usize| -> [f32; 2] {
            let (a, b) = (profile[i], profile[i + 1]);
            let (d, e) = (b[0] - a[0], a[1] - b[1]);
            let l = sqrt(d * d + e * e).max(1e-6);
            [d / l, e / l]
        };
        let circle = Circle::new(sides);
        let mut far = 0.0;
        for i in 0..profile.len() - 1 {
            let (a, b) = (profile[i], profile[i + 1]);
            let here = slope(i);
            let (mut n0, mut n1) = (here, here);
            if soft {
                let blend = |p: [f32; 2], q: [f32; 2]| [p[0] + q[0], p[1] + q[1]];
                if i > 0 { n0 = blend(here, slope(i - 1)); }
                if i + 2 < profile.len() { n1 = blend(here, slope(i + 1)); }
            }
            let next = far + sqrt((b[0] - a[0]) * (b[0] - a[0]) + (b[1] - a[1]) * (b[1] - a[1])) * k;
            for s in 0..sides {
                let dir = |s: usize| { let [c, s] = circle.at(s); [c, -s] };
                let (d, e) = (dir(s), dir(s + 1));
                let at = |d: [f32; 2], p: [f32; 2]| [c[0] + d[0] * p[1], c[1] + p[0], c[2] + d[1] * p[1]];
                let n = |d: [f32; 2], n: [f32; 2]| normalize([d[0] * n[0], n[1], d[1] * n[0]]);
                let t = |d: [f32; 2]| [d[1], 0.0, -d[0]];
                let (u, v) = (s as f32 / sides as f32 * turns, (s + 1) as f32 / sides as f32 * turns);
                self.quad_uv([at(d, a), at(e, a), at(e, b), at(d, b)], [n(d, n0), n(e, n0), n(e, n1), n(d, n1)], [[u, far], [v, far], [v, next], [u, next]], [t(d), t(e), t(e), t(d)]);
            }
            far = next;
        }
        self
    }
    /// A round body from one point to another.
    pub fn tube(&mut self, from: V3, to: V3, r0: f32, r1: f32, sides: usize) -> &mut Self {
        if self.tiny(length(sub(to, from)).max(r0.max(r1) * 2.0)) {
            return self;
        }
        let axis = normalize(sub(to, from));
        let help = if axis[1].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        let u = normalize(cross(help, axis));
        let v = cross(axis, u);
        let slope = (r0 - r1) / length(sub(to, from)).max(1e-4);
        let sides = self.round(sides, r0.max(r1));
        let ends = self.pixels(r0.max(r1)) > 1.2;
        let k = 1.0 / SIZES[self.skin as usize & 15];
        let (turns, far) = (floor(TAU * r0.max(r1) * k + 0.5).max(1.0), length(sub(to, from)) * k);
        let boards = self.skin == PLANKS;
        let circle = Circle::new(sides);
        let ring = |i: usize| {
            let [c, s] = circle.at(i);
            add(scale(u, c), scale(v, s))
        };
        for i in 0..sides {
            let (d, e) = (ring(i), ring(i + 1));
            let (n, m) = (add(d, scale(axis, slope)), add(e, scale(axis, slope)));
            let at = |o: V3, d: V3, r: f32| add(o, scale(d, r));
            let (a, b) = (i as f32 / sides as f32 * turns, (i + 1) as f32 / sides as f32 * turns);
            let (uv, t) = if boards {
                ([[0.0, -a], [0.0, -b], [far, -b], [far, -a]], [axis; 4])
            } else {
                let (s, t) = (cross(axis, d), cross(axis, e));
                ([[a, 0.0], [b, 0.0], [b, far], [a, far]], [s, t, t, s])
            };
            self.quad_uv([at(from, d, r0), at(from, e, r0), at(to, e, r1), at(to, d, r1)], [n, m, m, n], uv, t);
            if r1 > 0.0 && ends {
                self.tri([to, at(to, d, r1), at(to, e, r1)], [axis; 3]);
            }
            if r0 > 0.0 && ends {
                self.tri([from, at(from, e, r0), at(from, d, r0)], [scale(axis, -1.0); 3]);
            }
        }
        self
    }
    /// A round pipe along a bent way that lies in one plane, `side` stands
    /// upright on that plane. Light flows over the bends, the ends stay open.
    pub fn sweep(&mut self, way: &[V3], r: f32, side: V3, sides: usize) -> &mut Self {
        if way.len() < 2 || self.tiny(r * 2.0) {
            return self;
        }
        let sides = self.round(sides, r);
        let circle = Circle::new(sides);
        let k = 1.0 / SIZES[self.skin as usize & 15];
        let turns = floor(TAU * r * k + 0.5).max(1.0);
        let ahead = |i: usize| normalize(sub(way[(i + 1).min(way.len() - 1)], way[i.saturating_sub(1)]));
        let out = |i: usize, j: usize| {
            let [c, s] = circle.at(j);
            add(scale(side, c), scale(cross(ahead(i), side), s))
        };
        let mut far = 0.0;
        for i in 0..way.len() - 1 {
            let next = far + length(sub(way[i + 1], way[i])) * k;
            for j in 0..sides {
                let n = [out(i, j), out(i, j + 1), out(i + 1, j + 1), out(i + 1, j)];
                let (p, q) = (way[i], way[i + 1]);
                let at = [add(p, scale(n[0], r)), add(p, scale(n[1], r)), add(q, scale(n[2], r)), add(q, scale(n[3], r))];
                let (a, b) = (j as f32 / sides as f32 * turns, (j + 1) as f32 / sides as f32 * turns);
                let (f, g) = (ahead(i), ahead(i + 1));
                self.quad_uv(at, n, [[a, far], [b, far], [b, next], [a, next]], [cross(f, n[0]), cross(f, n[1]), cross(g, n[2]), cross(g, n[3])]);
            }
            far = next;
        }
        self
    }
    /// A tube that stands upright.
    pub fn post(&mut self, [x, y, z]: V3, h: f32, r: f32, sides: usize) -> &mut Self {
        self.tube([x, y, z], [x, y + h, z], r, r, sides)
    }
    /// The part of an ellipsoid between two heights, -1 to 1.
    pub fn cap(&mut self, c: V3, r: V3, sides: usize, rows: usize, low: f32, high: f32) -> &mut Self {
        let most = r[0].max(r[1]).max(r[2]);
        if self.tiny(most * 2.0) {
            return self;
        }
        let (sides, rows) = (self.round(sides, most), self.round(rows.max(6), most * (high - low) / 4.0).min(if self.fine { rows * 2 } else { rows }));
        let k = 1.0 / SIZES[self.skin as usize & 15];
        let turns = floor(TAU * r[0].max(r[2]) * k + 0.5).max(1.0);
        let row = |j: usize| {
            let y = mix(low, high, j as f32 / rows as f32);
            // Rings closer together where it is round.
            let y = sin(y * PI / 2.0);
            (y, sqrt(1.0 - y * y))
        };
        let circle = Circle::new(sides);
        let at = |i: usize, (y, k): (f32, f32)| {
            let [c, s] = circle.at(i);
            [c * k, y, -s * k]
        };
        for j in 0..rows {
            let (lo, hi) = (row(j), row(j + 1));
            for i in 0..sides {
                let n = [at(i, lo), at(i + 1, lo), at(i + 1, hi), at(i, hi)];
                let p = n.map(|n| [c[0] + n[0] * r[0], c[1] + n[1] * r[1], c[2] + n[2] * r[2]]);
                let t = n.map(|n| [n[2] * r[0], 0.0, -n[0] * r[2]]);
                let n = n.map(|n| [n[0] / r[0], n[1] / r[1], n[2] / r[2]]);
                let (a, b) = (i as f32 / sides as f32 * turns, (i + 1) as f32 / sides as f32 * turns);
                let (v, w) = [j, j + 1].map(|j| mix(low, high, j as f32 / rows as f32) * PI / 2.0 * r[1] * k).into();
                self.quad_uv(p, n, [[a, v], [b, v], [b, w], [a, w]], t);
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
        if self.tiny(small * 3.5) {
            return self;
        }
        let round = match self.pixels(small) { p if p < 1.0 => 3, p if p < 2.5 => 4, _ => 6 };
        let sides = self.round(sides, big);
        let (long, thin) = (Circle::new(sides), Circle::new(round));
        let at = |i: usize, j: usize| {
            let ([ca, sa], [cb, sb]) = (long.at(i), thin.at(j));
            let n = [ca * cb, sb, -sa * cb];
            ([c[0] + ca * big + n[0] * small, c[1] + n[1] * small, c[2] - sa * big + n[2] * small], n)
        };
        for i in 0..sides {
            for j in 0..round {
                let q = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
                self.quad_n(q.map(|t| t.0), q.map(|t| t.1));
            }
        }
        self
    }
    /// A toothed wheel around the z axis with spokes and hub.
    pub fn gear(&mut self, r: f32, thick: f32, teeth: usize) -> &mut Self {
        self.part([1, r.to_bits(), thick.to_bits(), teeth as u32, 0], true, |s| { s.new_gear(r, thick, teeth); })
    }
    fn new_gear(&mut self, r: f32, thick: f32, teeth: usize) -> &mut Self {
        if self.tiny(r * 2.0) {
            return self;
        }
        let half = thick / 2.0;
        if self.pixels(r) < 5.0 {
            return self.tube([0.0, 0.0, -half], [0.0, 0.0, half], r * 0.92, r * 0.92, 8);
        }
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
        self.part([2, r.to_bits(), thick.to_bits(), spokes as u32, 0], true, |s| { s.new_wheel(r, thick, spokes); })
    }
    fn new_wheel(&mut self, r: f32, thick: f32, spokes: usize) -> &mut Self {
        self.within(turned(0, PI / 2.0), |s| { s.ring([0.0; 3], r - thick / 2.0, thick / 2.0, 14); });
        for k in 0..spokes {
            let a = k as f32 * TAU / spokes as f32;
            self.tube([0.0; 3], [cos(a) * r * 0.94, sin(a) * r * 0.94, 0.0], thick * 0.22, thick * 0.22, 4);
        }
        self.tube([0.0, 0.0, -thick * 0.7], [0.0, 0.0, thick * 0.7], thick * 0.6, thick * 0.6, 6)
    }
    /// A tyre with cleats on a dished rim, around the z axis.
    pub fn tyre(&mut self, r: f32, thick: f32, cleats: usize, rim: Paint) -> &mut Self {
        // The only rims there are differ in their red.
        self.part([3, r.to_bits(), thick.to_bits(), cleats as u32, rim[0].to_bits()], true, |s| { s.new_tyre(r, thick, cleats, rim); })
    }
    fn new_tyre(&mut self, r: f32, thick: f32, cleats: usize, rim: Paint) -> &mut Self {
        let (h, i) = (thick / 2.0, r * 0.62);
        self.within(turned(0, PI / 2.0), |s| {
            s.paint(RUBBER).lathe([0.0; 3], &[[-h * 0.8, i], [-h, r * 0.76], [-h * 0.86, r * 0.92], [-h * 0.5, r], [h * 0.5, r], [h * 0.86, r * 0.92], [h, r * 0.76], [h * 0.8, i]], 14, true);
            s.paint(rim).lathe([0.0; 3], &[[-h * 0.8, r * 0.2], [-h * 0.35, r * 0.3], [-h * 0.45, r * 0.52], [-h * 0.95, r * 0.60], [-h * 0.8, i]], 14, false);
            s.lathe([0.0; 3], &[[h * 0.8, i], [h * 0.95, r * 0.60], [h * 0.45, r * 0.52], [h * 0.35, r * 0.3], [h * 0.8, r * 0.2]], 14, false);
            for side in if s.far() { [].iter() } else { [-1.0, 1.0].iter() } {
                s.rivets([0.0, side * h * 0.42, 0.0], r * 0.40, r * 0.07, 8);
            }
        });
        self.paint(BRASS).tube([0.0, 0.0, -h * 1.15], [0.0, 0.0, h * 1.15], r * 0.2, r * 0.2, 8);
        self.paint(RUBBER);
        for k in 0..if self.far() { 0 } else { cleats } {
            for side in [-1.0f32, 1.0] {
                let a = (k as f32 + if side > 0.0 { 0.5 } else { 0.0 }) * TAU / cleats as f32;
                self.within(mul(&turned(2, a), &moved([0.0, r * 0.97, side * h * 0.5])), |s| {
                    s.within(turned(1, side * 0.6), |s| { s.block([0.0, 0.0, 0.0], [r * 0.09, r * 0.09, h * 1.05]); });
                });
            }
        }
        self
    }
    /// Little heads along a circle around the y axis.
    pub fn rivets(&mut self, c: V3, r: f32, size: f32, count: usize) -> &mut Self {
        for i in 0..if self.tiny(size) { 0 } else { count } {
            let a = i as f32 * TAU / count as f32;
            let at = [c[0] + cos(a) * r, c[1], c[2] + sin(a) * r];
            if self.fine { self.ball(at, [size * 0.55; 3], 5) } else { self.block([at[0], at[1] - size / 2.0, at[2]], [size; 3]) };
        }
        self
    }
    /// Put clear glass behind everything else, as it is drawn later. Returns
    /// how many corners are not glass.
    pub fn sort_glass(&mut self) -> i32 {
        let clear: Vec<f32> = self.v.chunks_exact(3 * FLOATS).filter(|t| t[9] >= 3.0).fold(Vec::new(), |mut all, t| { all.extend_from_slice(t); all });
        if !clear.is_empty() {
            self.keep(|t| t[9] < 3.0);
        }
        let count = self.count();
        self.v.extend_from_slice(&clear);
        count
    }
    /// Only these triangles stay, in their order. A tile of ground has more
    /// than a hundred thousand of them, so they move in place.
    fn keep(&mut self, stays: impl Fn(&[f32]) -> bool) {
        const T: usize = 3 * FLOATS;
        let mut to = 0;
        for from in (0..self.v.len() / T * T).step_by(T) {
            if stays(&self.v[from..from + T]) {
                if to < from {
                    self.v.copy_within(from..from + T, to);
                }
                to += T;
            }
        }
        self.v.truncate(to);
    }
    /// For computers without a graphics card: what is in a glass hides it.
    pub fn no_glass(&mut self) {
        self.keep(|t| t[9] < 3.0 || t[9] > 3.4);
        for c in self.v.chunks_exact_mut(FLOATS).filter(|c| c[9] >= 3.0) {
            c[9] = 1.18;
        }
    }
    pub fn append(&mut self, other: &Shape) {
        for v in other.v.chunks_exact(FLOATS) {
            let (p, n) = (point(&self.m, [v[0], v[1], v[2]]), normalize(direction(&self.m, [v[3], v[4], v[5]])));
            self.v.extend_from_slice(&[p[0], p[1], p[2], n[0], n[1], n[2]]);
            self.v.extend_from_slice(&v[6..FLOATS]);
        }
    }
}
