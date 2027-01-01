//! The type case of the island newspaper: letters of the system cut larger,
//! with slab serifs put on their stems, and the woodcut of the front page.
//! All sizes are in points of the printed sheet, whatever the window measures.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use super::letters::{Glyph, Pen};
use super::photo;
use super::shape::*;
use super::skin::layers;
use super::{buildings, skin};
use crate::math::*;
use crate::rules::Kind;

pub const PAGE: usize = 1024;
/// The woodcut lies at the lower edge of the page.
pub const CUT: [usize; 2] = [448, 300];
const CUT_TOP: usize = PAGE - CUT[1];
/// A soft round spot beside it, for light and for shadows.
const SPOT: [usize; 3] = [CUT[0] + 8, CUT_TOP + 8, 96];
/// A strip of scrollwork and three gears, both as line drawings.
const BAND: [usize; 4] = [CUT[0] + 8, CUT_TOP + 120, 512, 40];
const GEARS: [usize; 4] = [CUT[0] + 120, CUT_TOP + 4, 112, 112];
const EXTRA: &str = "äöüÄÖÜß·–„“»«";

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Face {
    Body,
    Head,
    Mast,
}
/// Height in points and how many pixels of the page a point has.
const CUTS: [(Face, bool, f32, f32); 3] = [(Face::Body, false, 15.0, 2.0), (Face::Head, true, 20.0, 1.8), (Face::Mast, true, 38.0, 1.3)];

pub struct Type {
    glyphs: BTreeMap<(Face, char), Glyph>,
    height: [f32; 3],
    /// How much each spot is covered.
    pixels: Vec<u8>,
}

pub fn cut_place() -> [f32; 4] {
    let k = 1.0 / PAGE as f32;
    [1.5 * k, (CUT_TOP as f32 + 1.5) * k, (CUT[0] as f32 - 1.5) * k, (PAGE as f32 - 1.5) * k]
}
pub fn spot_place() -> [f32; 4] {
    let k = 1.0 / PAGE as f32;
    [SPOT[0] as f32 * k, SPOT[1] as f32 * k, (SPOT[0] + SPOT[2]) as f32 * k, (SPOT[1] + SPOT[2]) as f32 * k]
}

fn place([x, y, w, h]: [usize; 4]) -> [f32; 4] {
    [x as f32 + 0.5, y as f32 + 0.5, (x + w) as f32 - 0.5, (y + h) as f32 - 0.5].map(|v| v / PAGE as f32)
}
pub fn band_place() -> [f32; 4] {
    place(BAND)
}
pub fn gears_place() -> [f32; 4] {
    place(GEARS)
}

/// Vines that roll up to the left and right in turn.
fn band(x: f32, y: f32) -> f32 {
    let line = |d: f32, wide: f32| (wide - d.abs() + 0.5).clamp(0.0, 1.0);
    let cell = 42.0;
    let n = floor(x / cell);
    let up = if n as i32 % 2 == 0 { 1.0 } else { -1.0 };
    let (a, b) = (x - (n + 0.5) * cell, (y - 20.0) * up);
    let r = sqrt(a * a + b * b);
    let turn = (atan2(b, a) / TAU + 1.0) % 1.0;
    let pitch = 6.6;
    let coil = (fract(r / pitch - turn + 0.5) - 0.5) * pitch;
    let coil = if r < 13.5 { line(coil, 1.35) } else { 0.0 };
    let bud = (2.6 - r + 0.5).clamp(0.0, 1.0);
    let vine = line(b - 13.0 * cos(a / cell * PI) * 1.02 + 0.5, 1.2);
    let leaf = { let (p, q) = (a.abs() - 15.5, b + 8.0); (1.0 - (p * p / 20.0 + (q + p * 0.7) * (q + p * 0.7) / 5.0)).clamp(0.0, 0.5) * 2.0 };
    let rules = line(y - 2.0, 0.9).max(line(y - 37.5, 0.9));
    coil.max(bud).max(vine).max(leaf).max(rules)
}
fn gears(x: f32, y: f32) -> f32 {
    let mut ink = 0.0f32;
    for (cx, cy, r, teeth) in [(40.0, 70.0, 32.0, 16.0), (84.0, 88.0, 17.0, 10.0), (82.0, 50.0, 14.0, 8.0)] {
        let (a, b) = (x - cx, y - cy);
        let (d, t) = (sqrt(a * a + b * b), atan2(b, a) / TAU);
        let rim = r + if fract(t * teeth) < 0.5 { 3.2 } else { -1.2 };
        let line = |at: f32| (1.0 - (d - at).abs() * 0.8).clamp(0.0, 1.0);
        let flank = if d > r - 1.2 && d < r + 3.2 { (1.0 - (fract(t * teeth * 2.0 + 0.5) - 0.5).abs() * TAU * r / teeth * 0.4).clamp(0.0, 1.0) } else { 0.0 };
        let spoke = if d > r * 0.26 && d < r * 0.66 { (1.3 - ((fract(t * 5.0) - 0.5).abs() * TAU * d / 5.0 - r * 0.07).abs()).clamp(0.0, 1.0) } else { 0.0 };
        ink = ink.max(line(rim)).max(line(r * 0.66)).max(line(r * 0.26)).max(line(r * 0.10)).max(flank).max(spoke);
    }
    ink
}

/// One letter, twice as large as it will lie on the page.
struct Plate {
    w: usize,
    h: usize,
    ink: Vec<f32>,
}
impl Plate {
    fn draw(pen: &mut dyn Pen, bold: bool, size: u16, c: char, side: usize) -> Plate {
        let mut one = String::new();
        one.push(c);
        let [w, h] = pen.measure(bold, size, &one);
        let (w, h) = (w.clamp(1, 200) as usize + 2 * side, h.clamp(1, 240) as usize);
        let mut raw = vec![0xFF00_0000u32; w * h];
        pen.draw(bold, size, &one, &mut raw, w, [side as i32, 0]);
        Plate { w, h, ink: raw.iter().map(|p| (p & 255) as f32 / 255.0).collect() }
    }
    fn on(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h && self.ink[y as usize * self.w + x as usize] > 0.5
    }
    fn top(&self) -> Option<i32> {
        (0..self.h as i32).find(|y| (0..self.w as i32).any(|x| self.on(x, *y)))
    }
    fn foot(&self) -> Option<i32> {
        (0..self.h as i32).rev().find(|y| (0..self.w as i32).any(|x| self.on(x, *y)))
    }
    fn set(&mut self, x: i32, y: i32) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            self.ink[y as usize * self.w + x as usize] = 1.0;
        }
    }
    /// Pairs of first and last pixel of the ink in a row.
    fn runs(&self, y: i32) -> Vec<[i32; 2]> {
        let mut out = Vec::new();
        let mut begin = None;
        for x in 0..=self.w as i32 {
            match (begin, self.on(x, y)) {
                (None, true) => begin = Some(x),
                (Some(a), false) => {
                    out.push([a, x - 1]);
                    begin = None;
                }
                _ => {}
            }
        }
        out
    }
    /// Slabs on all stems that end in row `y`. `into` leads into the letter.
    /// The arm of an E or a T gets a beak instead.
    fn serifs(&mut self, y: i32, into: i32, em: f32, left_only: bool) {
        let (reach, thick) = ((em * 0.085) as i32, (em * 0.058).max(1.0) as i32);
        let (near, deep) = ((em * 0.045).max(1.0) as i32, (em * 0.20) as i32);
        let bend = (em * 0.05).max(1.0) as i32;
        let y = y + into;
        for [a, b] in self.runs(y) {
            let wide = b - a + 1;
            // A point, as below a v, spreads on both sides.
            if let Some([c, d]) = self.runs(y + into * deep).into_iter().find(|r| r[1] >= a && r[0] <= b) {
                if (wide as f32) < em * 0.3 && (d - c + 1) as f32 > wide as f32 * 1.7 {
                    continue;
                }
            }
            for (edge, out) in [(a, -1), (b, 1)] {
                // Round letters leave the line at once.
                let straight = (-bend..=bend).any(|s| self.on(edge + s, y + into * near) && !self.on(edge + s + out, y + into * near));
                if !straight {
                    continue;
                }
                let stem = (-2 * bend..=2 * bend).any(|s| self.on(edge + s, y + into * deep));
                if stem && (out < 0 || !left_only) {
                    for d in 0..thick + bend {
                        let over = d - thick + 1;
                        let r = if over <= 0 { reach } else { (reach - bend) * (bend - over) / (2 * bend) };
                        for x in 0..=r {
                            self.set(edge + out * x, y + into * (d - 1));
                        }
                    }
                } else if !stem {
                    for d in 0..deep * 3 / 4 {
                        for x in 0..=(bend * 3 / 2) * (deep - d) / deep {
                            self.set(edge - out * x, y + into * (d - 1));
                        }
                    }
                }
            }
        }
    }
}

impl Type {
    pub fn new(pen: &mut dyn Pen) -> Type {
        let mut pixels = vec![0u8; PAGE * PAGE];
        for y in 0..6 {
            pixels[y * PAGE..y * PAGE + 6].fill(255);
        }
        let middle = SPOT[2] as f32 / 2.0;
        for y in 0..SPOT[2] {
            for x in 0..SPOT[2] {
                let (a, b) = (x as f32 + 0.5 - middle, y as f32 + 0.5 - middle);
                let v = (1.0 - sqrt(a * a + b * b) / (middle - 1.0)).clamp(0.0, 1.0);
                pixels[(SPOT[1] + y) * PAGE + SPOT[0] + x] = (v * v * (3.0 - 2.0 * v) * 255.0) as u8;
            }
        }
        for (at, draw) in [(BAND, band as fn(f32, f32) -> f32), (GEARS, gears)] {
            for y in 0..at[3] {
                for x in 0..at[2] {
                    pixels[(at[1] + y) * PAGE + at[0] + x] = (draw(x as f32 + 0.5, y as f32 + 0.5) * 240.0) as u8;
                }
            }
        }
        let mut glyphs = BTreeMap::new();
        let mut height = [0.0f32; 3];
        let (mut x, mut y, mut row) = (10, 0, 8);
        for (face, bold, points, per) in CUTS {
            let size = (points * per * 2.0) as u16;
            let em = size as f32;
            let side = (em * 0.11) as usize + 2;
            let line = |pen: &mut dyn Pen, c, foot: bool| {
                let p = Plate::draw(pen, bold, size, c, side);
                if foot { p.foot() } else { p.top() }.unwrap_or(0)
            };
            let feet = [line(pen, 'H', true), line(pen, 'p', true)];
            let tops = [line(pen, 'H', false), line(pen, 'l', false), line(pen, 'x', false)];
            for c in (' '..='~').chain(EXTRA.chars()) {
                let mut p = Plate::draw(pen, bold, size, c, side);
                if c.is_alphabetic() || "147".contains(c) {
                    for level in feet {
                        if p.foot().is_some_and(|f| (f - level).abs() <= 1 || level == feet[0] && "Q".contains(c)) {
                            p.serifs(level, -1, em, false);
                        }
                    }
                    for (n, level) in tops.into_iter().enumerate() {
                        let fits = if n == 2 { "imnrupvwxyzjüö".contains(c) } else { p.top().is_some_and(|t| (t - level).abs() <= 1) || (n == 0 && "ÄÖÜ".contains(c)) };
                        if fits && !(n < 2 && "ftijüöä".contains(c)) {
                            p.serifs(level, 1, em, c.is_lowercase() && !"uvwxyü".contains(c));
                        }
                    }
                }
                let (w, h) = (p.w.div_ceil(2) + 2, p.h.div_ceil(2) + 2);
                if x + w >= PAGE {
                    (x, y, row) = (0, y + row + 1, 0);
                }
                if y + h >= CUT_TOP {
                    break;
                }
                for j in 0..h - 2 {
                    for i in 0..w - 2 {
                        let v: f32 = [(0, 0), (1, 0), (0, 1), (1, 1)].iter().map(|(a, b)| {
                            let (a, b) = (i * 2 + a, j * 2 + b);
                            if a < p.w && b < p.h { p.ink[b * p.w + a] } else { 0.0 }
                        }).sum();
                        pixels[(y + 1 + j) * PAGE + x + 1 + i] = (v * 63.75) as u8;
                    }
                }
                let k = 1.0 / PAGE as f32;
                let ten: String = core::iter::once('|').chain(core::iter::repeat_n(c, 10)).chain(core::iter::once('|')).collect();
                let step = (pen.measure(bold, size, &ten)[0] - pen.measure(bold, size, "||")[0]) as f32 / 10.0;
                let wider = if c.is_alphabetic() { em * 0.055 } else { 0.0 };
                glyphs.insert((face, c), Glyph {
                    uv: [x as f32 * k, y as f32 * k, (x + w) as f32 * k, (y + h) as f32 * k],
                    size: [w as f32 / per, h as f32 / per],
                    step: (step + wider) / (2.0 * per),
                });
                height[face as usize] = height[face as usize].max((h - 2) as f32 / per);
                x += w + 1;
                row = row.max(h);
            }
        }
        Type { glyphs, height, pixels }
    }
    pub fn glyph(&self, face: Face, c: char) -> Glyph {
        self.glyphs.get(&(face, c)).or_else(|| self.glyphs.get(&(face, '?'))).copied().unwrap_or_default()
    }
    /// How far the picture of a letter starts before its place.
    pub fn bearing(face: Face) -> f32 {
        let (_, _, points, per) = CUTS[face as usize];
        (((points * per * 2.0) * 0.11) as usize + 2) as f32 / (2.0 * per) + 1.0 / per
    }
    pub fn height(&self, face: Face) -> f32 {
        self.height[face as usize]
    }
    pub fn wide(&self, face: Face, text: &str) -> f32 {
        text.chars().map(|c| self.glyph(face, c).step).sum()
    }
    /// White with the coverage as alpha, for the graphics card.
    pub fn page(&self) -> Vec<u8> {
        self.pixels.iter().flat_map(|v| [255, 255, 255, *v]).collect()
    }
}

/// A floating island with the place of the story on it.
fn island(kind: Kind) -> Shape {
    let mut shape = Shape::new(Detail { fine: false, dot: 0.0 });
    let s = &mut shape;
    const SIDES: usize = 26;
    const ROWS: [[f32; 2]; 7] = [[0.0, 1.0], [-0.10, 1.03], [-0.34, 0.90], [-0.72, 0.66], [-1.10, 0.44], [-1.52, 0.22], [-1.95, 0.03]];
    let at = |i: usize, j: usize| {
        let i = i % SIDES;
        let a = i as f32 * TAU / SIDES as f32;
        let rough = 0.80 + 0.36 * unit(hash2(i as i32, j as i32 / 2, 71)) * if j == 0 { 0.5 } else { 1.0 };
        let (h, r) = (ROWS[j][0], ROWS[j][1] * rough * 3.1);
        [cos(a) * r * 1.22, h + if j > 1 { (unit(hash2(i as i32, j as i32, 72)) - 0.5) * 0.6 } else { 0.0 }, -sin(a) * r]
    };
    for j in 0..ROWS.len() - 1 {
        s.paint(if j == 0 { [0.34, 0.36, 0.30, 0.0] } else { [0.50, 0.48, 0.44, 0.0] });
        for i in 0..SIDES {
            s.quad([at(i, j + 1), at(i + 1, j + 1), at(i + 1, j), at(i, j)]);
        }
    }
    s.paint([0.66, 0.68, 0.58, 0.0]);
    for i in 0..SIDES {
        s.quad([at(i, 0), at(i + 1, 0), [0.0; 3], [0.0; 3]]);
    }
    let model = buildings::model(kind, 1, 1, Detail { fine: false, dot: 0.0 });
    let wide = model.v.chunks_exact(FLOATS).fold(0.5f32, |m, v| m.max(v[0].abs()).max(v[2].abs()));
    let k = (1.75 / wide).clamp(0.5, 1.7);
    s.within(sized([k; 3]), |s| s.append(&model));
    for i in 0..34u32 {
        let a = unit(hash(i + 900)) * TAU;
        let r = 2.0 + unit(hash(i + 940)) * 0.72;
        let p = [cos(a) * r * 1.25, 0.0, sin(a) * r];
        let h = 0.55 + unit(hash(i + 980)) * 0.65;
        s.paint([0.20, 0.23, 0.18, 0.0]);
        for l in 0..3 {
            let f = l as f32;
            s.lathe([p[0], h * (0.14 + 0.27 * f), p[2]], &[[0.0, h * (0.30 - 0.07 * f)], [h * 0.40, 0.0]], 7, false);
        }
    }
    // Little houses around the large one, and the hover core below.
    for i in 0..7u32 {
        let a = i as f32 * 0.93 + 0.4;
        let p = [cos(a) * 2.2, 0.0, sin(a) * 1.75];
        s.within(mul(&moved(p), &turned(1, a)), |s| {
            s.paint(PLASTER).block([0.0; 3], [0.42, 0.42, 0.36]);
            s.paint([0.30, 0.22, 0.20, 0.0]).gable([0.0, 0.42, 0.0], [0.52, 0.30, 0.48]);
        });
    }
    s.paint(BRASS).lathe([0.0, -2.35, 0.0], &[[0.0, 0.34], [0.5, 0.52], [0.9, 0.30]], 14, false);
    s.paint([1.0, 1.0, 1.0, 1.9]).lathe([0.0, -3.55, 0.0], &[[0.0, 0.0], [1.2, 0.24]], 10, false);
    shape
}

/// Clouds for all woodcuts, painted once: how dense they are.
#[derive(Default)]
pub struct Sky(Vec<f32>);
impl Sky {
    /// Some more rows. True once all are there.
    pub fn paint(&mut self, rows: usize) -> bool {
        let [w, h] = CUT;
        for _ in 0..rows.min(h - self.0.len() / w) {
            let v = (self.0.len() / w) as f32 / h as f32;
            self.0.extend((0..w).map(|x| layers(x as f32 / w as f32 * 0.9, v * 1.5, 4, 4, 5, 510)));
        }
        self.0.len() == w * h
    }
}

/// Lines cut into the plate: the darker a spot, the wider they get, and they
/// swell around whatever stands out from the sky.
pub fn woodcut(clouds: &Sky, kind: Kind, space: bool) -> Vec<u8> {
    let [w, h] = CUT;
    let ship = photo::take(&island(kind), &mul(&turned(0, 0.34), &turned(1, -0.55)), [w, h], 2, 0.90);
    let tone = |x: usize, y: usize| -> (f32, f32) {
        let p = ship[y * w + x];
        let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
        let heap = clouds.0[y * w + x];
        let bank = smooth(0.44, 0.60, heap + (v - 0.62) * 0.75);
        let lit = clouds.0[(y + 4).min(h - 1) * w + (x + 6).min(w - 1)];
        let mut sky = mix(if space { 0.22 } else { 0.56 }, 0.90 + (lit - heap) * 3.2, bank);
        let (a, b) = ((u - 0.84) * 1.5, v - 0.17);
        let r = sqrt(a * a + b * b);
        sky = mix(1.0, sky, smooth(0.072, 0.080, r));
        if space && bank < 0.3 && unit(hash2(x as i32 / 3, y as i32 / 3, 41)) > 0.992 {
            sky = 1.0;
        }
        let l = (p[0] * 0.3 + p[1] * 0.55 + p[2] * 0.15) * 1.22;
        (mix(sky, l * l * 0.55 + l * 0.48, p[3]), p[3])
    };
    let all: Vec<(f32, f32)> = (0..w * h).map(|i| tone(i % w, i / w)).collect();
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let (l, a) = all[y * w + x];
            let bow = if a > 0.5 { sin(x as f32 * 0.045) * 3.0 } else { sin(x as f32 * 0.016 + y as f32 * 0.01) * 5.0 };
            let wave = |v: f32| { let f = fract(v); 1.0 - (f * 2.0 - 1.0).abs() };
            let first = wave((y as f32 + bow) / 4.6);
            let second = wave((x as f32 * 0.72 + y as f32 * 0.69) / 5.2);
            let dark = (1.0 - l).clamp(0.0, 1.0);
            let mut ink = ((dark * 1.05 - first) * 3.0 + 0.5).clamp(0.0, 1.0);
            if dark > 0.55 {
                ink = ink.max((((dark - 0.55) * 1.7 - second) * 3.0 + 0.5).clamp(0.0, 1.0));
            }
            // Contours where the picture changes at once.
            let (i, j) = ((x + 1).min(w - 1), (y + 1).min(h - 1));
            let edge = (all[y * w + i].0 - l).abs().max((all[j * w + x].0 - l).abs()) + ((all[y * w + i].1 - a).abs() + (all[j * w + x].1 - a).abs()) * 0.8;
            ink = ink.max(smooth(0.16, 0.42, edge) * 0.95);
            let rim = x.min(y).min(w - 1 - x).min(h - 1 - y);
            let v = if (2..5).contains(&rim) { 1.0 } else if rim < 9 { 0.0 } else { ink };
            out.push((v * 235.0) as u8);
        }
    }
    out
}
pub fn cut_at() -> [i32; 2] {
    [0, CUT_TOP as i32]
}

/// What metal, wood and paper look like close by, repeats at all sides:
/// strokes of a brush, stains, grain of wood along u, and pits.
pub const GRAIN: usize = 512;
pub struct Grain {
    scratch: Vec<f32>,
    pub pixels: Vec<u8>,
}
impl Grain {
    pub fn new() -> Grain {
        Grain { scratch: scratches(), pixels: Vec::with_capacity(GRAIN * GRAIN * 4) }
    }
    /// Some more rows. True once all are there.
    pub fn paint(&mut self, rows: usize) -> bool {
        let n = GRAIN;
        let first = self.pixels.len() / (n * 4);
        for y in first..(first + rows).min(n) {
            for x in 0..n {
                let (u, v) = (x as f32 / n as f32, y as f32 / n as f32);
                let brushed = layers(u, v, 6, 130, 2, 601);
                let stain = layers(u, v, 4, 4, 5, 611);
                let bend = layers(u, v, 2, 5, 2, 621) * 0.16;
                let rings = fract((v + bend) * 13.0);
                let wood = 0.45 * (1.0 - (rings * 2.0 - 1.0).abs()) + 0.55 * layers(u, v, 5, 110, 2, 631);
                let pits = 1.0 - skin::cells(u, v, 44, 1.0, 641).0;
                let a = brushed * 0.55 + self.scratch[y * n + x] * 0.45;
                let b = pits.clamp(0.0, 1.0) * 0.6 + layers(u, v, 60, 60, 2, 651) * 0.4;
                self.pixels.extend_from_slice(&[a, smooth(0.25, 0.75, stain), wood, b].map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8));
            }
        }
        self.pixels.len() == n * n * 4
    }
}
fn scratches() -> Vec<f32> {
    let n = GRAIN;
    let mut scratch = vec![0f32; n * n];
    for i in 0..900u32 {
        let r = |k: u32| unit(hash(i * 7 + k + 5000));
        let (x, y, a) = (r(0) * n as f32, r(1) * n as f32, (r(2) - 0.5) * if i % 5 == 0 { 6.0 } else { 0.5 });
        let (long, deep) = (12.0 + r(3) * 90.0, 0.25 + r(4) * 0.75);
        for t in 0..long as usize {
            let f = t as f32;
            let fade = sin(f / long * PI);
            let (px, py) = (floor(x + f * cos(a)) as i32, floor(y + f * sin(a)) as i32);
            let at = py.rem_euclid(n as i32) as usize * n + px.rem_euclid(n as i32) as usize;
            scratch[at] = scratch[at].max(deep * fade);
        }
    }
    scratch
}
