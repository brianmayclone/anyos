//! The workshop around the newspaper machine. Rays are followed once by the
//! processor: for the picture behind the bench, as far out of focus as a
//! camera would have it, and for what brass and copper mirror of the room.

use alloc::vec;
use alloc::vec::Vec;

use crate::math::*;

/// Where the daylight comes from.
pub const SUN: V3 = [-0.47, 0.70, 0.53];
/// The bench: left, right, back and front edge.
pub const BENCH: [f32; 4] = [-1500.0, 1500.0, -380.0, 455.0];

#[derive(Clone, Copy)]
enum Body {
    /// Two corners.
    Box(V3, V3),
    /// Upright: foot, radius, height.
    Post(V3, f32, f32),
    Ball(V3, f32),
}
#[derive(Clone, Copy, PartialEq)]
enum Stuff {
    Plain,
    Wood,
    Brick,
    /// Gives light, more than white.
    Light(f32),
}
struct Thing {
    body: Body,
    color: V3,
    stuff: Stuff,
}
struct Hit {
    far: f32,
    n: V3,
    which: usize,
}

pub struct Room(Vec<Thing>);

const OAK: V3 = [0.20, 0.105, 0.050];
const DARK: V3 = [0.085, 0.048, 0.027];
const IRON: V3 = [0.075, 0.068, 0.062];
const BRASS: V3 = [0.46, 0.27, 0.085];

impl Body {
    fn meet(self, o: V3, d: V3, most: f32) -> Option<(f32, V3)> {
        match self {
            Body::Box(lo, hi) => {
                let (mut near, mut far, mut axis) = (1e-2f32, most, 3);
                for k in 0..3 {
                    let i = 1.0 / if d[k].abs() < 1e-6 { 1e-6 } else { d[k] };
                    let (a, b) = ((lo[k] - o[k]) * i, (hi[k] - o[k]) * i);
                    let (a, b) = (a.min(b), a.max(b));
                    if a > near {
                        (near, axis) = (a, k);
                    }
                    far = far.min(b);
                    if near > far {
                        return None;
                    }
                }
                // Whoever stands inside sees nothing of it.
                let mut n = [0.0; 3];
                *n.get_mut(axis)? = if *d.get(axis)? > 0.0 { -1.0 } else { 1.0 };
                Some((near, n))
            }
            Body::Ball(c, r) => {
                let p = sub(o, c);
                let (b, c2) = (dot(p, d), dot(p, p) - r * r);
                let q = b * b - c2;
                let t = -b - sqrt(q.max(0.0));
                (q > 0.0 && t > 1e-2 && t < most).then(|| (t, scale(add(p, scale(d, t)), 1.0 / r)))
            }
            Body::Post(c, r, h) => {
                let (x, z) = (o[0] - c[0], o[2] - c[2]);
                let a = d[0] * d[0] + d[2] * d[2];
                let (b, e) = (x * d[0] + z * d[2], x * x + z * z - r * r);
                let q = b * b - a * e;
                if q <= 0.0 || a < 1e-9 {
                    return None;
                }
                let t = (-b - sqrt(q)) / a;
                let y = o[1] + d[1] * t;
                if t > 1e-2 && t < most && y >= c[1] && y <= c[1] + h {
                    return Some((t, [(x + d[0] * t) / r, 0.0, (z + d[2] * t) / r]));
                }
                // The lid.
                let t = (c[1] + h - o[1]) / d[1];
                let (x, z) = (x + d[0] * t, z + d[2] * t);
                (d[1] < 0.0 && t > 1e-2 && t < most && x * x + z * z < r * r).then_some((t, [0.0, 1.0, 0.0]))
            }
        }
    }
}

impl Room {
    pub fn new() -> Room {
        let mut v = Vec::new();
        let mut add = |body, color, stuff| v.push(Thing { body, color, stuff });
        let cube = |x: [f32; 2], y: [f32; 2], z: [f32; 2]| Body::Box([x[0], y[0], z[0]], [x[1], y[1], z[1]]);
        use Stuff::*;
        // Floor, back wall, left wall with its window, ceiling and the far side.
        add(cube([-2500.0, 2500.0], [-760.0, -740.0], [-1100.0, 2400.0]), [0.05, 0.03, 0.02], Wood);
        add(cube([-1500.0, 2500.0], [-760.0, 1700.0], [-960.0, -920.0]), [0.145, 0.085, 0.060], Brick);
        add(cube([-1480.0, -1440.0], [-760.0, 330.0], [-960.0, 2400.0]), [0.16, 0.095, 0.065], Brick);
        add(cube([-1480.0, -1440.0], [1180.0, 1700.0], [-960.0, 2400.0]), [0.16, 0.095, 0.065], Brick);
        add(cube([-1480.0, -1440.0], [330.0, 1180.0], [560.0, 2400.0]), [0.16, 0.095, 0.065], Brick);
        add(cube([-1540.0, -1500.0], [300.0, 1220.0], [-960.0, 600.0]), [1.0, 0.93, 0.80], Light(5.2));
        for z in [-960.0, -760.0, -560.0, -360.0, -160.0, 40.0, 240.0, 440.0] {
            add(cube([-1485.0, -1452.0], [330.0, 1180.0], [z - 9.0, z + 9.0]), DARK, Plain);
        }
        for y in [330.0, 545.0, 760.0, 975.0] {
            add(cube([-1487.0, -1450.0], [y - 9.0, y + 9.0], [-960.0, 560.0]), DARK, Plain);
        }
        // Another window in the back wall, seen in the left corner.
        add(cube([-1400.0, -860.0], [330.0, 1180.0], [-921.0, -915.0]), [1.0, 0.92, 0.78], Light(2.6));
        for x in [-1400.0, -1220.0, -1040.0, -860.0] {
            add(cube([x - 10.0, x + 10.0], [310.0, 1200.0], [-925.0, -895.0]), DARK, Plain);
        }
        for y in [322.0, 560.0, 800.0] {
            add(cube([-1410.0, -850.0], [y - 10.0, y + 10.0], [-925.0, -890.0]), DARK, Plain);
        }
        add(cube([-2500.0, 2500.0], [1650.0, 1700.0], [-1100.0, 2400.0]), [0.06, 0.04, 0.028], Wood);
        add(cube([-2500.0, 2500.0], [-760.0, 1700.0], [2350.0, 2400.0]), [0.30, 0.21, 0.14], Plain);
        add(cube([2000.0, 2050.0], [-760.0, 1700.0], [-1100.0, 2400.0]), [0.20, 0.125, 0.075], Brick);
        // A bench below the windows with a box of tools, dishes and jars.
        add(cube([-1440.0, -420.0], [128.0, 160.0], [-915.0, -560.0]), OAK, Wood);
        add(cube([-1420.0, -440.0], [-740.0, 128.0], [-900.0, -600.0]), DARK, Wood);
        for i in 0..4 {
            let x = -1380.0 + i as f32 * 235.0;
            add(cube([x, x + 215.0], [-60.0, 108.0], [-600.0, -592.0]), [0.13, 0.07, 0.036], Wood);
            add(Body::Ball([x + 107.0, 30.0, -586.0], 13.0), BRASS, Plain);
        }
        add(cube([-960.0, -700.0], [160.0, 262.0], [-820.0, -680.0]), [0.24, 0.135, 0.065], Wood);
        for i in 0..9 {
            let x = -935.0 + i as f32 * 26.0;
            let h = 70.0 + unit(hash(i + 60)) * 90.0;
            add(Body::Post([x, 255.0, -750.0 + (i % 3) as f32 * 22.0], 6.0 + (i % 2) as f32 * 5.0, h), if i % 3 == 0 { IRON } else { [0.32, 0.18, 0.08] }, Plain);
        }
        add(Body::Post([-1110.0, 160.0, -700.0], 62.0, 24.0), [0.30, 0.19, 0.09], Plain);
        add(Body::Post([-1040.0, 160.0, -800.0], 44.0, 88.0), BRASS, Plain);
        add(Body::Ball([-1040.0, 256.0, -800.0], 24.0), BRASS, Plain);
        add(Body::Post([-600.0, 160.0, -720.0], 40.0, 66.0), IRON, Plain);
        add(Body::Post([-510.0, 160.0, -800.0], 26.0, 120.0), [0.10, 0.16, 0.13], Plain);
        // A pillar of bricks and books on a board.
        add(cube([-690.0, -500.0], [-740.0, 1700.0], [-930.0, -850.0]), [0.19, 0.095, 0.060], Brick);
        add(cube([-440.0, 260.0], [196.0, 214.0], [-920.0, -790.0]), OAK, Wood);
        for i in 0..22 {
            let x = -425.0 + i as f32 * 29.0;
            let (h, c) = (80.0 + unit(hash(i + 90)) * 60.0, unit(hash(i + 190)));
            add(cube([x, x + 25.0], [214.0, 214.0 + h], [-910.0, -810.0]), [0.10 + 0.13 * c, 0.055 + 0.03 * c, 0.03 + 0.03 * (1.0 - c)], Plain);
        }
        // The cabinet at the right with drawers, and tools on the wall.
        add(cube([330.0, 1700.0], [214.0, 246.0], [-915.0, -560.0]), OAK, Wood);
        add(cube([350.0, 1690.0], [-740.0, 214.0], [-900.0, -590.0]), [0.12, 0.062, 0.034], Wood);
        for i in 0..5 {
            for j in 0..3 {
                let (x, y) = (372.0 + i as f32 * 264.0, 90.0 - j as f32 * 130.0);
                add(cube([x, x + 244.0], [y, y + 112.0], [-592.0, -578.0]), [0.19, 0.098, 0.046], Wood);
                add(cube([x + 92.0, x + 152.0], [y + 52.0, y + 66.0], [-578.0, -562.0]), BRASS, Plain);
            }
        }
        add(cube([430.0, 700.0], [246.0, 350.0], [-840.0, -700.0]), [0.21, 0.11, 0.055], Wood);
        for i in 0..6 {
            add(Body::Post([460.0 + i as f32 * 41.0, 340.0, -770.0], 9.0, 60.0 + unit(hash(i + 31)) * 50.0), IRON, Plain);
        }
        add(Body::Ball([1010.0, 296.0, -690.0], 48.0), BRASS, Plain);
        add(Body::Post([1010.0, 246.0, -690.0], 32.0, 20.0), IRON, Plain);
        add(Body::Post([1180.0, 246.0, -740.0], 46.0, 110.0), [0.23, 0.20, 0.17], Plain);
        add(cube([800.0, 930.0], [246.0, 262.0], [-700.0, -610.0]), [0.55, 0.43, 0.27], Plain);
        add(cube([300.0, 1900.0], [446.0, 470.0], [-920.0, -820.0]), OAK, Wood);
        for i in 0..14 {
            let x = 340.0 + i as f32 * 92.0;
            let long = 60.0 + unit(hash(i + 77)) * 90.0;
            add(cube([x, x + 12.0], [440.0 - long, 440.0], [-850.0, -838.0]), IRON, Plain);
            add(cube([x - 12.0, x + 24.0], [426.0 - long, 446.0 - long], [-852.0, -836.0]), if i % 2 == 0 { IRON } else { [0.26, 0.14, 0.06] }, Plain);
        }
        // A work lamp at the right, outside of the picture. Only metal sees it.
        add(Body::Ball([1550.0, 880.0, 620.0], 210.0), [1.0, 0.66, 0.34], Light(4.4));
        Room(v)
    }

    fn meet(&self, o: V3, d: V3, most: f32) -> Option<Hit> {
        let mut best: Option<Hit> = None;
        for (which, t) in self.0.iter().enumerate() {
            if let Some((far, n)) = t.body.meet(o, d, best.as_ref().map_or(most, |b| b.far)) {
                best = Some(Hit { far, n, which });
            }
        }
        best
    }

    /// The light that comes along this ray.
    fn light(&self, o: V3, d: V3, shadows: bool) -> V3 {
        let Some(hit) = self.meet(o, d, 9000.0) else { return [0.02, 0.014, 0.01] };
        let t = &self.0[hit.which];
        let p = add(o, scale(d, hit.far));
        if let Stuff::Light(k) = t.stuff {
            return scale(t.color, k);
        }
        let (a, b) = if hit.n[1].abs() > 0.5 { (p[0], p[2]) } else if hit.n[0].abs() > 0.5 { (p[2], p[1]) } else { (p[0], p[1]) };
        let shade = match t.stuff {
            Stuff::Brick => {
                let row = floor(b / 42.0);
                let x = a / 110.0 + if row as i32 % 2 == 0 { 0.5 } else { 0.0 };
                let joint = fract(b / 42.0) < 0.12 || fract(x) < 0.05;
                if joint { 0.55 } else { 0.72 + 0.56 * unit(hash2(floor(x) as i32, row as i32, 7)) }
            }
            Stuff::Wood => 0.72 + 0.56 * noise(a * 0.011, b * 0.10, 9),
            _ => 1.0,
        };
        // The windows from the left and above, and a little from everywhere.
        let w = sub([-1330.0, 820.0, -330.0], p);
        let far = length(w);
        let l = scale(w, 1.0 / far);
        let mut sun = dot(hit.n, l).max(0.0) * 3.4 / (1.0 + far * far / 640_000.0);
        if shadows && sun > 0.02 && self.meet(add(p, scale(hit.n, 2.0)), l, far - 220.0).is_some_and(|h| !matches!(self.0[h.which].stuff, Stuff::Light(_))) {
            sun *= 0.12;
        }
        let around = 0.30 + 0.16 * hit.n[1] + 0.10 * hit.n[2];
        core::array::from_fn(|k| t.color[k] * shade * (sun * [1.0, 0.90, 0.74][k] + around * [1.0, 0.82, 0.62][k]))
    }
}

/// The picture behind the bench, bent around it.
pub const WIDE: usize = 768;
pub const HIGH: usize = 224;
const AROUND: [f32; 2] = [-2.35, 2.0];
const UP: [f32; 2] = [-700.0, 980.0];
const AWAY: f32 = 880.0;

/// Spot `u`, `v` of the picture in the room.
pub fn screen(u: f32, v: f32) -> V3 {
    let a = mix(AROUND[0], AROUND[1], u);
    [sin(a) * AWAY * 1.35, mix(UP[1], UP[0], v), -cos(a) * AWAY]
}

pub struct Backdrop {
    raw: Vec<V3>,
}
impl Backdrop {
    pub fn new() -> Self {
        Backdrop { raw: Vec::with_capacity(WIDE * HIGH) }
    }
    /// Some more rows of the picture as seen from `eye`. True once it is done.
    pub fn paint(&mut self, room: &Room, eye: V3, rows: usize) -> bool {
        for _ in 0..rows {
            let y = self.raw.len() / WIDE;
            if y >= HIGH {
                return true;
            }
            for x in 0..WIDE {
                let p = screen((x as f32 + 0.5) / WIDE as f32, (y as f32 + 0.5) / HIGH as f32);
                let d = normalize(sub(p, eye));
                // Nothing in front of the bench belongs to the picture.
                let start = add(eye, scale(d, length(sub(p, eye)) * 0.62));
                self.raw.push(room.light(start, d, true));
            }
        }
        self.raw.len() >= WIDE * HIGH
    }
    /// Out of focus, and as the eye sees it.
    pub fn pixels(&self) -> Vec<u8> {
        let mut v = self.raw.clone();
        for r in [2, 1] {
            v = blur(&v, WIDE, HIGH, r);
        }
        let mut out = Vec::with_capacity(WIDE * HIGH * 4);
        for c in v {
            out.extend_from_slice(&[0, 1, 2].map(|k| {
                let c = c[k] * 1.15 + [0.012, 0.009, 0.006][k];
                let c = c * (c * 2.51 + 0.03) / (c * (c * 2.43 + 0.59) + 0.14);
                (sqrt(c.clamp(0.0, 1.0)) * 255.0) as u8
            }));
            out.push(255);
        }
        out
    }
}

fn blur(v: &[V3], w: usize, h: usize, r: usize) -> Vec<V3> {
    let pass = |v: &[V3], step: usize, along: usize, lines: usize, other: usize| {
        let mut out = vec![[0.0; 3]; v.len()];
        for l in 0..lines {
            for i in 0..along {
                let (a, b) = (i.saturating_sub(r), (i + r).min(along - 1));
                let sum = (a..=b).fold([0.0; 3], |s, j| add(s, v[l * other + j * step]));
                out[l * other + i * step] = scale(sum, 1.0 / (b - a + 1) as f32);
            }
        }
        out
    };
    let v = pass(v, 1, w, h, w);
    pass(&v, w, h, w, 1)
}

/// What metal mirrors. Two halves of the room, above and below, side by side,
/// and one below the other for four kinds of polish.
pub const TILE: usize = 64;
pub const LEVELS: usize = 4;
/// Brighter light than this is cut off. `reader_light` knows it as well.
pub const BRIGHT: f32 = 6.0;
/// The part of a tile that the half of the room takes. The rest is a margin.
const INSIDE: f32 = 0.45;

pub fn mirror(room: &Room) -> Vec<u8> {
    let n = TILE;
    let ray = |x: usize, y: usize, half: usize, n: usize| {
        let (a, b) = (((x as f32 + 0.5) / n as f32 - 0.5) / INSIDE, ((y as f32 + 0.5) / n as f32 - 0.5) / INSIDE);
        let q = a * a + b * b;
        let up = (1.0 - q) / (1.0 + q);
        ([2.0 * a / (1.0 + q), if half == 0 { up } else { -up }, 2.0 * b / (1.0 + q)], 4.0 / ((1.0 + q) * (1.0 + q)))
    };
    let at = [0.0, 300.0, 60.0];
    let seen = |d: V3| {
        // The bench below, brown where the sun lies on it.
        if d[1] < -0.02 {
            let t = -at[1] / d[1];
            let (x, z) = (d[0] * t, at[2] + d[2] * t);
            if x > BENCH[0] && x < BENCH[1] && z > BENCH[2] && z < BENCH[3] {
                return [0.30, 0.155, 0.070];
            }
        }
        room.light(at, d, false)
    };
    let sharp: Vec<V3> = (0..2 * n * n).map(|i| seen(ray(i % (2 * n) % n, i / (2 * n), i % (2 * n) / n, n).0)).collect();
    // A coarse copy is enough for what is blurred anyway.
    const ROUGH: usize = 20;
    let few: Vec<(V3, V3, f32)> = (0..2 * ROUGH * ROUGH).filter_map(|i| {
        let (d, size) = ray(i % ROUGH, i / ROUGH % ROUGH, i / (ROUGH * ROUGH), ROUGH);
        // Not the margin, it shows the other half once more.
        (d[1] >= 0.0) .eq(&(i / (ROUGH * ROUGH) == 0)).then(|| (d, core::array::from_fn(|k| {
            let q = |s: f32, t: f32| seen(normalize(add(d, [s, 0.0, t])))[k];
            (q(0.03, 0.03) + q(-0.03, 0.03) + q(0.03, -0.03) + q(-0.03, -0.03)) / 4.0
        }), size))
    }).collect();
    let mut out = vec![0u8; 2 * n * n * LEVELS * 4];
    for level in 0..LEVELS {
        // How narrow the cone is.
        let tight = [0.0, 60.0, 14.0, 2.0][level];
        for i in 0..2 * n * n {
            let (x, y) = (i % (2 * n), i / (2 * n));
            let c = if level == 0 {
                sharp[i]
            } else {
                let d = ray(x % n, y, x / n, n).0;
                let (mut sum, mut all) = ([0.0; 3], 1e-4);
                for (e, c, size) in &few {
                    let k = dot(d, *e);
                    if k > 0.0 {
                        // Close to k to the power of `tight`.
                        let w = { let b = 1.0 / (1.0 + tight * (1.0 - k)); b * b * b } * k * size;
                        sum = add(sum, scale(*c, w));
                        all += w;
                    }
                }
                scale(sum, 1.0 / all)
            };
            let to = ((level * n + y) * 2 * n + x) * 4;
            for k in 0..3 {
                out[to + k] = (sqrt((c[k] / BRIGHT).clamp(0.0, 1.0)) * 255.0) as u8;
            }
            out[to + 3] = 255;
        }
    }
    out
}
