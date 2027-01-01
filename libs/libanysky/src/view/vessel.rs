//! The glowing vessel of bars and windows: a lying cylinder of glass between
//! brass flanges, in it a green brew with two bulbs. Case and glass are
//! painted once, what moves is drawn behind them in every picture.

use super::dress::Part;
use super::letters::DOT;
use super::plates::{Area, Color, Plates};
use crate::math::*;

/// Size of the drawing. All numbers below are places in it.
const SIZE: [f32; 2] = [160.0, 64.0];
const MID: f32 = SIZE[1] / 2.0;
/// Inside of the glass: left, right and half its height.
const LEFT: f32 = 38.0;
const RIGHT: f32 = SIZE[0] - LEFT;
const GLASS: f32 = 21.0;
const FLOOR: f32 = MID + GLASS;
/// Where the brew ends while it is calm.
const LEVEL: f32 = 22.5;
const BULBS: [f32; 2] = [60.0, 100.0];

const BRASS: V3 = [0.72, 0.53, 0.27];
const COPPER: V3 = [0.78, 0.40, 0.24];
const IRON: V3 = [0.24, 0.23, 0.23];
const VERDIGRIS: V3 = [0.20, 0.42, 0.35];

/// Metal in the light of a workshop: bright from above, a warm reflection from below.
fn metal(n: V3, color: V3, dirt: f32) -> [f32; 4] {
    let n = normalize(n);
    let sun = normalize([-0.40, -0.70, 0.60]);
    let shine = dot(n, normalize(add(sun, [0.0, 0.0, 1.0]))).max(0.0);
    let s = { let q = shine * shine; let q = q * q; let q = q * q; q * q };
    let below = smooth(0.45, 0.85, n[1]) * smooth(1.0, 0.88, n[1]);
    let light = (0.20 + 0.95 * dot(n, sun).max(0.0) + 0.22 * below) * (0.70 + 0.50 * dirt);
    let c: V3 = core::array::from_fn(|i| color[i] * light + s * 0.42 * [1.0, 0.88, 0.64][i]);
    [c[0], c[1], c[2], 1.0]
}

/// Something turned around a lying axis at height `y`, `slope` leans it to the side.
fn round(p: [f32; 2], y: f32, r: f32, slope: f32, color: V3, dirt: f32) -> Option<[f32; 4]> {
    let v = (p[1] - y) / r;
    (v.abs() < 1.0).then(|| metal([slope, v, sqrt(1.0 - v * v)], color, dirt))
}

/// The case at one point, None where there is only glass or nothing.
fn case(p: [f32; 2], dirt: f32) -> Option<[f32; 4]> {
    // Both ends are alike, only the light is not.
    let side = if p[0] < SIZE[0] / 2.0 { -1.0 } else { 1.0 };
    let q = [p[0].min(SIZE[0] - p[0]), p[1]];
    let off = (p[1] - MID).abs();
    // Leans outwards at the borders of a ring from `a` to `b`.
    let bevel = |a: f32, b: f32| side * (smooth(a + 1.3, a, q[0]) - smooth(b - 1.3, b, q[0])) * 0.9;
    // Clamps with green rust and a bolt through each.
    if (27.0..41.0).contains(&q[0]) && (20.0..30.5).contains(&off) {
        let d = (q[0] - 27.0).min(41.0 - q[0]).min(off - 20.0).min(30.5 - off);
        let far = sqrt((q[0] - 34.0) * (q[0] - 34.0) + (off - 25.2) * (off - 25.2));
        if far < 2.9 {
            return Some(metal([side * (q[0] - 34.0) * -0.25, (p[1] - MID - 25.2 * sign(p[1] - MID)) * 0.25, 0.8], IRON, 1.0));
        }
        let up = smooth(1.6, 0.0, d) * sign(p[1] - MID);
        let color = mix3(VERDIGRIS, [0.46, 0.32, 0.17], smooth(0.50, 0.72, dirt));
        let dark = if far < 3.9 { 0.55 } else { 1.0 };
        return Some(metal([bevel(27.0, 41.0), up - 0.25, 0.8], scale(color, dark), dirt));
    }
    // Bolts along the flanges, their heads at both sides.
    if (25.5..29.0).contains(&q[0]) || (39.0..42.5).contains(&q[0]) {
        for y in [-12.5, 0.0, 12.5] {
            if let Some(c) = round(p, MID + y, 2.7, 0.0, IRON, 1.0) {
                return Some(c);
            }
        }
    }
    // Two flanges with a seal between them.
    if (28.5..39.5).contains(&q[0]) {
        let (r, slope, color) = match q[0] {
            x if x < 33.4 => (27.0, bevel(28.5, 33.4), BRASS),
            x if x < 34.6 => (25.5, 0.0, [0.10, 0.07, 0.05]),
            _ => (27.0, bevel(34.6, 39.5), BRASS),
        };
        return round(p, MID, r, slope, color, dirt);
    }
    // The dome, a nut and the pipe.
    if (13.0..28.5).contains(&q[0]) {
        let x = (28.5 - q[0]) / 17.0;
        return round(p, MID, 8.0 + 15.0 * sqrt(1.0 - x * x), side * x * 0.9, BRASS, dirt);
    }
    if (7.0..13.0).contains(&q[0]) {
        // Six faces, three of them to be seen.
        let v = (p[1] - MID) / 8.0;
        let face = if v < -0.5 { -0.75 } else if v < 0.5 { -0.1 } else { 0.7 };
        return (v.abs() < 1.0).then(|| metal([bevel(7.0, 13.0), face, 0.7], BRASS, dirt));
    }
    if q[0] < 7.0 {
        return round(p, MID, 4.8, 0.0, COPPER, dirt);
    }
    // Rods hold both flanges together.
    let y = MID + 24.0 * sign(p[1] - MID);
    round(p, y, if q[0] < 45.0 { 3.0 } else { 1.5 }, 0.0, if q[0] < 45.0 { BRASS } else { IRON }, 1.0)
}

fn sign(v: f32) -> f32 {
    if v < 0.0 { -1.0 } else { 1.0 }
}

/// Sockets and glass of the bulbs, then the light on the cylinder.
fn glass(p: [f32; 2]) -> [f32; 4] {
    let v = (p[1] - MID) / GLASS;
    if v.abs() >= 1.0 || p[0] < LEFT || p[0] > RIGHT {
        return [0.0; 4];
    }
    let mut c = [0.0f32; 4];
    for x in BULBS {
        let d = p[0] - x;
        let wide = if p[1] > 48.5 { 5.5 } else { 3.6 };
        if p[1] > 45.5 && d.abs() < wide {
            let u = d / wide;
            c = metal([u, 0.0, sqrt(1.0 - u * u)], [0.50, 0.44, 0.20], 0.8);
        } else {
            // A long drop, its border is all one sees of it.
            let e = [d / 7.6, (p[1] - 35.5) / 11.5];
            let far = sqrt(e[0] * e[0] + e[1] * e[1]);
            let rim = smooth(0.80, 0.97, far) * smooth(1.06, 0.99, far);
            c = over(c, [1.0, 0.88, 0.55, rim * 0.42]);
        }
    }
    // Dark towards both borders, a window above, a weak reflection below.
    let edge = v.abs() * v.abs();
    c = over(c, [0.01, 0.05, 0.04, edge * edge * edge * 0.75]);
    let ends = smooth(LEFT + 2.0, LEFT + 9.0, p[0]) * smooth(RIGHT - 2.0, RIGHT - 9.0, p[0]);
    let gap = if (p[0] - 84.0 - v * 4.0).abs() < 1.3 { 0.35 } else { 1.0 };
    let window = smooth(-0.84, -0.76, v) * smooth(-0.50, -0.60, v);
    c = over(c, [0.92, 1.0, 0.95, window * ends * gap * 0.40]);
    let low = smooth(0.72, 0.80, v) * smooth(0.92, 0.85, v);
    c = over(c, [0.70, 1.0, 0.72, low * ends * 0.22]);
    // The flanges throw a shadow on it.
    let near = (p[0] - LEFT).min(RIGHT - p[0]);
    over(c, [0.0, 0.02, 0.01, 0.55 * smooth(8.0, 0.0, near)])
}

/// Colour `b` in front of `a`, neither multiplied by its cover.
fn over(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let cover = b[3] + a[3] * (1.0 - b[3]);
    if cover < 1e-4 {
        return [0.0; 4];
    }
    core::array::from_fn(|i| if i == 3 { cover } else { (b[i] * b[3] + a[i] * a[3] * (1.0 - b[3])) / cover })
}

/// Paint case and glass onto the page of the dress.
pub fn paint(place: [usize; 4], put: &mut dyn FnMut(usize, usize, [f32; 4])) {
    const FINE: usize = 3;
    let [x0, y0, x1, y1] = place;
    let step = [SIZE[0] / (x1 - x0) as f32, SIZE[1] / (y1 - y0) as f32];
    for y in y0..y1 {
        for x in x0..x1 {
            let at = |i: usize, j: usize| [((x - x0) as f32 + (i as f32 + 0.5) / FINE as f32) * step[0], ((y - y0) as f32 + (j as f32 + 0.5) / FINE as f32) * step[1]];
            let m = at(1, 1);
            let dirt = noise(m[0] * 0.16, m[1] * 0.16, 31) * 0.6 + noise(m[0] * 0.6, m[1] * 0.6, 32) * 0.4;
            let mut sum = [0.0f32; 4];
            for k in 0..FINE * FINE {
                let p = at(k % FINE, k / FINE);
                let c = case(p, dirt).unwrap_or_else(|| glass(p));
                (0..3).for_each(|i| sum[i] += c[i] * c[3]);
                sum[3] += c[3];
            }
            let a = sum[3].max(1e-3);
            put(x, y, [sum[0] / a, sum[1] / a, sum[2] / a, sum[3] / (FINE * FINE) as f32]);
        }
    }
}

/// Height of the brew at `x`.
fn surface(x: f32, time: f32) -> f32 {
    LEVEL + 0.75 * sin(x * 0.17 + time * 2.1) + 0.50 * sin(x * 0.31 - time * 3.3) + 0.35 * sin(x * 0.62 + time * 5.2)
}

/// From 0 to 1, now and then a bulb loses its strength for a moment.
fn glow(bulb: usize, time: f32) -> f32 {
    let t = time + bulb as f32 * 3.7;
    let drop = smooth(0.90, 0.98, sin(t * 0.9) * sin(t * 0.37 + 1.0)) * (0.5 + 0.5 * sin(t * 31.0));
    0.90 + 0.10 * sin(t * 2.3) - 0.45 * drop
}

impl Plates {
    /// The vessel around a middle, `wide` pixels wide.
    pub fn vessel(&mut self, [x, y]: [f32; 2], wide: f32, time: f32) {
        let k = wide / SIZE[0];
        let from = [floor(x - wide / 2.0), floor(y - MID * k)];
        let at = |x: f32, y: f32| [from[0] + x * k, from[1] + y * k];
        let area = |x: f32, y: f32, w: f32, h: f32| Area::new(from[0] + x * k, from[1] + y * k, w * k, h * k);
        // Empty glass above, the brew in narrow strips below its waves.
        self.fade(area(LEFT, MID - GLASS, RIGHT - LEFT, 2.0 * GLASS), [0.10, 0.13, 0.12, 1.0], [0.05, 0.12, 0.08, 1.0]);
        const STRIPS: usize = 28;
        let step = (RIGHT - LEFT) / STRIPS as f32;
        for i in 0..STRIPS {
            let x = LEFT + i as f32 * step;
            let top = surface(x + step / 2.0, time);
            self.fade(area(x, top, step, FLOOR - top), [0.20, 0.66, 0.27, 1.0], [0.05, 0.36, 0.13, 1.0]);
            self.fade(area(x, top - 0.5, step, 1.6), [0.72, 1.0, 0.62, 0.85], [0.35, 0.90, 0.40, 0.25]);
        }
        let mut soft = |x: f32, y: f32, r: [f32; 2], c: Color| self.soft(area(x - r[0], y - r[1], 2.0 * r[0], 2.0 * r[1]), c);
        // Light of the bulbs in the brew, and of the burner between them.
        for (i, x) in BULBS.into_iter().enumerate() {
            let g = glow(i, time);
            soft(x, 38.0, [23.0, 15.0], [1.0, 0.72, 0.20, 0.62 * g]);
            soft(x, 37.0, [10.0, 13.0], [1.0, 0.66, 0.18, 0.80 * g]);
        }
        soft(80.0, 50.0, [13.0, 9.0], [0.85, 1.0, 0.35, 0.45 + 0.10 * sin(time * 4.1)]);
        // Bubbles: most of them in the middle, small ones everywhere.
        for i in 0..34u32 {
            let [a, b, c] = [0, 1, 2].map(|n| unit(hash(i * 3 + n + 900)));
            let middle = i < 20;
            let run = time * (0.22 + 0.30 * b) + a;
            let up = fract(run);
            // Another place on every way up.
            let place = unit(hash(i * 131 + (floor(run) as i64 % 4096) as u32 * 7919)) - 0.5;
            let x = if middle { 80.0 + place * (5.0 + 17.0 * up) } else { (LEFT + RIGHT) / 2.0 + place * 76.0 } + sin(time * 3.0 + a * TAU) * 0.8;
            let r = if middle { 0.9 + 1.3 * c } else { 0.6 + 0.6 * c } * (0.6 + 0.5 * up);
            let y = mix(FLOOR - 2.0, surface(x, time) + r * 0.4, up);
            let seen = smooth(0.0, 0.08, up);
            soft(x, y, [r * 1.7; 2], [0.66, 1.0, 0.58, 0.75 * seen]);
            soft(x - r * 0.3, y - r * 0.4, [r * 0.75; 2], [1.0, 1.0, 0.88, 0.90 * seen]);
        }
        // Foam rides on the waves.
        for i in 0..15u32 {
            let a = unit(hash(i + 700));
            let x = 80.0 + (i as f32 - 7.0) * 3.1 + a * 2.0 + sin(time * 0.9 + a * TAU) * 1.4;
            let r = 1.1 + a * 1.1 + 0.3 * sin(time * 2.7 + a * 9.0);
            soft(x, surface(x, time) - r * 0.3, [r * 1.5; 2], [0.80, 1.0, 0.70, 0.60]);
        }
        // The wires, up and down four times in each bulb.
        for (i, x) in BULBS.into_iter().enumerate() {
            let g = glow(i, time);
            let wire = |n: usize| at(x + (n / 2) as f32 * 2.8 - 4.2, if (n + 1) / 2 % 2 == 0 { 44.5 } else { 28.5 });
            for (thick, c) in [(2.6, [1.0, 0.55, 0.12, 0.45 * g]), (1.1, [1.0, 0.62 + 0.32 * g, 0.25 + 0.45 * g, 1.0])] {
                for n in 0..7 {
                    self.line(wire(n), wire(n + 1), (thick * k).max(0.8), c);
                }
            }
        }
        self.part(Part::Tube, Area::new(from[0], from[1], wide, SIZE[1] * k), 1.0);
    }
    /// A spot of light without a border.
    fn soft(&mut self, a: Area, c: Color) {
        // `sheet` counts from the page of letters, half as wide as the whole one.
        self.sheet(0, a, DOT.map(|v| v * 2.0), c, c);
    }
}

