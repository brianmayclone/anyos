//! Letters cast in metal. A letter is drawn as strokes and plates; from the
//! distance to its border follow a brass rim, a sunken panel, the walls
//! behind them and rivets along the rim.

use alloc::vec::Vec;

use super::shape::*;
use super::skin::*;
use crate::math::*;

pub type P = [f32; 2];

/// What a letter is put together from.
pub enum Bit {
    /// A line through these places, each with half its width there.
    Stroke(Vec<[f32; 3]>),
    /// A plate with straight borders, bulging outwards, counted against the clock.
    Plate(Vec<P>),
}

/// How far the front of a letter is before its middle, and its back behind.
pub const FRONT: f32 = 0.17;
/// The panel lies a little lower than the rim.
pub const PANEL: f32 = 0.125;
/// Where the rim ends, counted from the border.
const RIM: f32 = 0.046;

/// A soft line through a few places.
pub fn bend(p: &[[f32; 3]]) -> Bit {
    const STEPS: usize = 7;
    let mut out = Vec::new();
    for i in 0..p.len() - 1 {
        let (a, b, c, d) = (p[i.saturating_sub(1)], p[i], p[i + 1], p[(i + 2).min(p.len() - 1)]);
        for s in 0..STEPS {
            let t = s as f32 / STEPS as f32;
            out.push(core::array::from_fn(|k| {
                0.5 * (2.0 * b[k] + (c[k] - a[k]) * t + (2.0 * a[k] - 5.0 * b[k] + 4.0 * c[k] - d[k]) * t * t + (3.0 * b[k] - a[k] - 3.0 * c[k] + d[k]) * t * t * t)
            }));
        }
    }
    out.push(p[p.len() - 1]);
    Bit::Stroke(out)
}
pub fn plate(p: &[P]) -> Bit {
    Bit::Plate(p.to_vec())
}
pub fn slab(x0: f32, y0: f32, x1: f32, y1: f32) -> Bit {
    plate(&[[x0, y0], [x1, y0], [x1, y1], [x0, y1]])
}

/// Distance to a line with a width of its own at both ends, positive inside.
fn along(p: P, a: [f32; 3], b: [f32; 3]) -> f32 {
    let (d, q) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
    let t = ((q[0] * d[0] + q[1] * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-6)).clamp(0.0, 1.0);
    let e = [q[0] - d[0] * t, q[1] - d[1] * t];
    mix(a[2], b[2], t) - sqrt(e[0] * e[0] + e[1] * e[1])
}

impl Bit {
    /// Distance to the border, positive inside.
    fn depth(&self, p: P) -> f32 {
        match self {
            Bit::Stroke(w) => w.windows(2).fold(f32::MIN, |m, w| m.max(along(p, w[0], w[1]))),
            Bit::Plate(c) => (0..c.len()).fold(f32::MAX, |m, i| {
                let (a, b) = (c[i], c[(i + 1) % c.len()]);
                let d = [b[0] - a[0], b[1] - a[1]];
                m.min((d[0] * (p[1] - a[1]) - d[1] * (p[0] - a[0])) / sqrt(d[0] * d[0] + d[1] * d[1]))
            }),
        }
    }
    fn span(&self, lo: &mut P, hi: &mut P) {
        let mut take = |x: f32, y: f32, r: f32| {
            (lo[0], lo[1]) = (lo[0].min(x - r), lo[1].min(y - r));
            (hi[0], hi[1]) = (hi[0].max(x + r), hi[1].max(y + r));
        };
        match self {
            Bit::Stroke(w) => w.iter().for_each(|w| take(w[0], w[1], w[2])),
            Bit::Plate(c) => c.iter().for_each(|c| take(c[0], c[1], 0.0)),
        }
    }
}

/// An opening in the panel: from here to there, half as wide as said.
#[derive(Clone, Copy)]
pub struct Window(pub P, pub P, pub f32);

/// One corner of the net over a letter.
#[derive(Clone, Copy)]
struct Knot {
    p: P,
    /// Distance to the border, and how it grows to the right and up.
    d: f32,
    n: P,
    /// Distance into the nearest window.
    w: f32,
    m: P,
}

fn between(a: &Knot, b: &Knot, t: f32) -> Knot {
    let two = |a: P, b: P| [mix(a[0], b[0], t), mix(a[1], b[1], t)];
    Knot { p: two(a.p, b.p), d: mix(a.d, b.d, t), n: two(a.n, b.n), w: mix(a.w, b.w, t), m: two(a.m, b.m) }
}
/// Keep the part of an area where `f` is not negative.
fn cut(area: &[Knot], f: impl Fn(&Knot) -> f32) -> Vec<Knot> {
    let mut out = Vec::with_capacity(area.len() + 2);
    for (i, a) in area.iter().enumerate() {
        let b = &area[(i + 1) % area.len()];
        let (x, y) = (f(a), f(b));
        if x >= 0.0 {
            out.push(*a);
        }
        if (x >= 0.0) != (y >= 0.0) {
            out.push(between(a, b, x / (x - y)));
        }
    }
    out
}
/// Where the border `f` = 0 runs through a triangle, the inside at its left.
fn border(area: &[Knot; 3], f: impl Fn(&Knot) -> f32) -> Option<[Knot; 2]> {
    let mut ends = [None; 2];
    for i in 0..3 {
        let (a, b) = (&area[i], &area[(i + 1) % 3]);
        let (x, y) = (f(a), f(b));
        if (x >= 0.0) != (y >= 0.0) {
            ends[usize::from(x < 0.0)] = Some(between(a, b, x / (x - y)));
        }
    }
    Some([ends[0]?, ends[1]?])
}

pub struct Cast<'a> {
    pub bits: &'a [Bit],
    pub windows: &'a [Window],
    pub panel: Paint,
    pub skin: f32,
}

impl Cast<'_> {
    fn depth(&self, p: P) -> f32 {
        self.bits.iter().fold(-9.0, |m, b| m.max(b.depth(p)))
    }
    fn open(&self, p: P) -> f32 {
        self.windows.iter().fold(-9.0, |m, w| m.max(along(p, [w.0[0], w.0[1], w.2], [w.1[0], w.1[1], w.2])))
    }

    /// Build it. The net has meshes of this size.
    pub fn pour(&self, s: &mut Shape, mesh: f32) {
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        self.bits.iter().for_each(|b| b.span(&mut lo, &mut hi));
        let lo = [lo[0] - mesh, lo[1] - mesh];
        let count = [0, 1].map(|k| ((hi[k] - lo[k]) / mesh) as usize + 2);
        let knot = |i: usize, k: usize| {
            let p = [lo[0] + i as f32 * mesh, lo[1] + k as f32 * mesh];
            const E: f32 = 0.004;
            let slope = |f: &dyn Fn(P) -> f32| [f([p[0] + E, p[1]]) - f([p[0] - E, p[1]]), f([p[0], p[1] + E]) - f([p[0], p[1] - E])].map(|v| v / (2.0 * E));
            let d = self.depth(p);
            let edge = d > -2.0 * mesh && d < RIM + 0.02 + 2.0 * mesh;
            let w = self.open(p);
            Knot { p, d, n: if edge { slope(&|p| self.depth(p)) } else { [0.0; 2] }, w, m: if w.abs() < 2.0 * mesh { slope(&|p| self.open(p)) } else { [0.0; 2] } }
        };
        let net: Vec<Knot> = (0..count[1]).flat_map(|k| (0..count[0]).map(move |i| (i, k))).map(|(i, k)| knot(i, k)).collect();
        let dark: Paint = [BRASS[0] * 0.62, BRASS[1] * 0.56, BRASS[2] * 0.50, BRASS[3]];
        // From, to, height at both, paint and surface.
        let bands = [
            (0.0, 0.016, FRONT - 0.022, FRONT, BRASS, BRUSHED),
            (0.016, 0.034, FRONT, FRONT, BRASS, BRUSHED),
            (0.034, RIM, FRONT, PANEL, dark, BRUSHED),
            (RIM, 9.0, PANEL, PANEL, self.panel, self.skin),
        ];
        let mut heads: Vec<P> = Vec::new();
        for k in 0..count[1] - 1 {
            for i in 0..count[0] - 1 {
                let at = |a: usize, b: usize| net[(k + b) * count[0] + i + a];
                for t in [[at(0, 0), at(1, 0), at(1, 1)], [at(0, 0), at(1, 1), at(0, 1)]] {
                    if t.iter().all(|c| c.d < 0.0) {
                        continue;
                    }
                    for (from, to, z0, z1, paint, skin) in bands {
                        if t.iter().all(|c| c.d < from) || t.iter().all(|c| c.d > to) {
                            continue;
                        }
                        let area = cut(&cut(&cut(&t, |c| c.d - from), |c| to - c.d), |c| -c.w);
                        s.paint(paint).of(skin);
                        let rise = (z1 - z0) / (to - from);
                        for j in 2..area.len() {
                            for c in [&area[0], &area[j - 1], &area[j]] {
                                if from == RIM {
                                    s.paint(worn(paint, c)).of(skin);
                                }
                                let z = z0 + (c.d - from).clamp(0.0, to - from) * rise;
                                face(s, c.p, z, [-c.n[0] * rise, -c.n[1] * rise, 1.0]);
                            }
                        }
                    }
                    if let Some([a, b]) = border(&t, |c| c.d) {
                        // Brass at the front, dark iron behind, so that the rim stands out.
                        if s.fine {
                            s.paint(BRASS).of(BRUSHED);
                            wall(s, &a, &b, FRONT - 0.022, FRONT - 0.07, -1.0);
                            s.paint(IRON);
                            wall(s, &a, &b, FRONT - 0.07, 0.05 - FRONT, -1.0);
                            s.paint(dark).of(BRUSHED);
                            wall(s, &a, &b, 0.05 - FRONT, -FRONT, -1.0);
                        } else {
                            s.paint(dark);
                            wall(s, &a, &b, FRONT - 0.022, -FRONT, -1.0);
                        }
                    }
                    if let Some([a, b]) = border(&t, |c| -c.w).filter(|e| e[0].d > 0.0) {
                        s.paint(dark).of(BRUSHED);
                        wall_of(s, &a, &b, PANEL, -0.02, a.m, b.m);
                    }
                    if let Some([a, _]) = border(&t, |c| c.d - 0.076).filter(|e| e[0].w < -0.02) {
                        let far = |h: &P| (h[0] - a.p[0]) * (h[0] - a.p[0]) + (h[1] - a.p[1]) * (h[1] - a.p[1]);
                        if heads.iter().all(|h| far(h) > 0.0225) {
                            heads.push(a.p);
                        }
                    }
                }
            }
        }
        for w in self.windows {
            self.frame(s, w);
        }
        // Without the graphics card their heads are flat.
        let fine = core::mem::replace(&mut s.fine, false);
        s.paint(BRASS);
        for h in heads {
            if fine {
                s.ball([h[0], h[1], PANEL], [0.017, 0.017, 0.015], 8);
            } else {
                let z = PANEL + 0.012;
                s.quad([[h[0] - 0.013, h[1] - 0.013, z], [h[0] + 0.013, h[1] - 0.013, z], [h[0] + 0.013, h[1] + 0.013, z], [h[0] - 0.013, h[1] + 0.013, z]]);
            }
        }
        s.fine = fine;
    }

    /// A dark ground and a brass ring for a window.
    fn frame(&self, s: &mut Shape, w: &Window) {
        let d = [w.1[0] - w.0[0], w.1[1] - w.0[1]];
        let l = sqrt(d[0] * d[0] + d[1] * d[1]);
        let turn = atan2(d[1], d[0]) - PI / 2.0;
        s.within(mul(&moved([w.0[0], w.0[1], 0.0]), &turned(2, turn)), |s| {
            s.paint([0.10, 0.075, 0.06, 0.3]).of(PLAIN);
            let (r, z) = (w.2 + 0.004, -0.02);
            s.quad([[-r, -r, z], [r, -r, z], [r, l + r, z], [-r, l + r, z]]);
            s.paint(BRASS);
            let r = w.2 + 0.006;
            const N: usize = 10;
            let place = |i: usize| {
                let half = i > N;
                let a = (i - usize::from(half)) as f32 * PI / N as f32;
                [cos(a) * r, sin(a) * r + if half { 0.0 } else { l }, PANEL + 0.004]
            };
            for i in 0..2 * N + 2 {
                s.tube(place(i), place((i + 1) % (2 * N + 2)), 0.013, 0.013, 6);
            }
        });
    }
}

/// Dirt gathers below the rim, and rust runs down in streaks.
fn worn(paint: Paint, c: &Knot) -> Paint {
    let [x, y] = c.p;
    let rust = noise(x * 5.0 + 3.0, y * 2.2, 31) * 0.6 + noise(x * 17.0, y * 5.0, 32) * 0.4;
    let near = smooth(0.09, 0.0, c.d - RIM).max(smooth(0.05, 0.0, -c.w));
    let k = (smooth(0.50, 0.74, rust) * 0.75 + near * 0.30).min(0.85);
    let q = mix3([paint[0], paint[1], paint[2]], [0.34, 0.20, 0.12], k);
    let q = scale(q, 1.0 - 0.38 * near);
    [q[0], q[1], q[2], paint[3]]
}

/// One corner of the front. The surface lies flat on the whole letter.
fn face(s: &mut Shape, p: P, z: f32, n: V3) {
    let k = 1.0 / SIZES[s.skin as usize & 15];
    s.corner([p[0], p[1], z], normalize(n), [p[0] * k, p[1] * k], [1.0, 0.0, 0.0]);
}
fn wall(s: &mut Shape, a: &Knot, b: &Knot, top: f32, low: f32, side: f32) {
    wall_of(s, a, b, top, low, a.n.map(|v| v * side), b.n.map(|v| v * side));
}
fn wall_of(s: &mut Shape, a: &Knot, b: &Knot, top: f32, low: f32, na: P, nb: P) {
    let (na, nb) = ([na[0], na[1], 0.0], [nb[0], nb[1], 0.0]);
    let q = [[a.p[0], a.p[1], top], [a.p[0], a.p[1], low], [b.p[0], b.p[1], low], [b.p[0], b.p[1], top]];
    // Whichever way round looks along the normal.
    let up = cross(sub(q[1], q[0]), sub(q[3], q[0]));
    let k = 1.0 / SIZES[s.skin as usize & 15];
    let uv = |p: V3| [(p[0] + p[1]) * k, p[2] * k];
    let order = if dot(up, na) >= 0.0 { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] };
    for i in order {
        let n = if i < 2 { na } else { nb };
        s.corner(q[i], normalize(n), uv(q[i]), normalize(cross([0.0, 0.0, 1.0], n)));
    }
}
