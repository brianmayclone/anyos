//! Which part of each pixel a shape covers.
use crate::{ceil, floor, Area};
use alloc::{vec, vec::Vec};
use libpdf::draw::at;
use libpdf::Segment;

/// Lines of one shape.
const LINES: usize = 2_000_000;

/// Amounts for an area of pixels.
pub struct Cover {
    area: Area,
    amounts: Vec<u8>,
}
impl Cover {
    pub fn new(area: Area) -> Self {
        let size = (area[2] - area[0]).max(0) as usize * (area[3] - area[1]).max(0) as usize;
        Cover { area, amounts: vec![0; size] }
    }
    fn place(&self, x: i32, y: i32) -> Option<usize> {
        let [l, t, r, b] = self.area;
        (x >= l && x < r && y >= t && y < b).then(|| (y - t) as usize * (r - l) as usize + (x - l) as usize)
    }
    pub fn get(&self, x: i32, y: i32) -> u8 {
        self.place(x, y).map_or(0, |i| self.amounts[i])
    }
    pub fn set(&mut self, x: i32, y: i32, amount: u8) {
        if let Some(i) = self.place(x, y) {
            self.amounts[i] = amount;
        }
    }
}

/// One line, from top to bottom.
#[derive(Clone, Copy)]
struct Line {
    top: f64,
    bottom: f64,
    x: f64,
    slope: f64,
    down: bool,
}

/// The outline of a shape in pixels.
#[derive(Default)]
pub struct Lines {
    all: Vec<Line>,
    bounds: Option<[f64; 4]>,
    /// Dashes so far, which stay counted for the whole page.
    pub dashes: usize,
}

/// Straight pieces of a curve, without its beginning.
pub fn flatten(from: [f64; 2], c: [[f64; 2]; 3], fineness: f64, mut to: impl FnMut([f64; 2])) {
    let bend = |i: usize| (from[i] - 2. * c[0][i] + c[1][i]).abs().max((c[0][i] - 2. * c[1][i] + c[2][i]).abs());
    let bend = (bend(0) + bend(1)) * fineness;
    let count = (ceil(libpdf::root(bend.min(1e6) * 3.)) as usize).clamp(1, 64);
    for i in 1..=count {
        let t = i as f64 / count as f64;
        let u = 1. - t;
        let (a, b, d, e) = (u * u * u, 3. * u * u * t, 3. * u * t * t, t * t * t);
        to(core::array::from_fn(|k| a * from[k] + b * c[0][k] + d * c[1][k] + e * c[2][k]));
    }
}

impl Lines {
    pub fn clear(&mut self) {
        self.all.clear();
        self.bounds = None;
    }
    pub fn line(&mut self, a: [f64; 2], b: [f64; 2]) {
        if self.all.len() >= LINES || !(a[0].abs() < 1e7 && a[1].abs() < 1e7 && b[0].abs() < 1e7 && b[1].abs() < 1e7) {
            return;
        }
        let r = self.bounds.unwrap_or([a[0], a[1], a[0], a[1]]);
        self.bounds = Some([r[0].min(a[0]).min(b[0]), r[1].min(a[1]).min(b[1]), r[2].max(a[0]).max(b[0]), r[3].max(a[1]).max(b[1])]);
        if a[1] == b[1] {
            return;
        }
        let down = a[1] < b[1];
        let (p, q) = if down { (a, b) } else { (b, a) };
        self.all.push(Line { top: p[1], bottom: q[1], x: p[0], slope: (q[0] - p[0]) / (q[1] - p[1]), down });
    }
    pub fn add(&mut self, path: &[Segment], m: [f64; 6]) {
        let (mut now, mut first, mut open) = ([0.; 2], [0.; 2], false);
        for s in path {
            match s {
                Segment::Move(p) => {
                    if open {
                        self.line(now, first);
                    }
                    now = at(m, *p);
                    (first, open) = (now, true);
                }
                Segment::Line(p) => {
                    let p = at(m, *p);
                    self.line(now, p);
                    now = p;
                }
                Segment::Curve(c) => {
                    let c = c.map(|p| at(m, p));
                    let from = now;
                    flatten(from, c, 1., |p| {
                        self.line(now, p);
                        now = p;
                    });
                }
                Segment::Close => {
                    self.line(now, first);
                    now = first;
                }
            }
        }
        if open {
            self.line(now, first);
        }
    }
    pub fn add_area(&mut self, a: Area) {
        let [l, t, r, b] = a.map(|v| v as f64);
        self.line([l, t], [r, t]);
        self.line([r, t], [r, b]);
        self.line([r, b], [l, b]);
        self.line([l, b], [l, t]);
    }
    /// The pixels that the shape touches.
    pub fn area(&self) -> Area {
        self.bounds.map_or([0; 4], |b| [floor(b[0]), floor(b[1]), ceil(b[2]), ceil(b[3])])
    }

    /// Calls `put` with column, row and amount from 1 to 255.
    pub fn cover(&mut self, area: Area, even_odd: bool, mut put: impl FnMut(i32, i32, u8)) {
        let [left, top, right, bottom] = area;
        let width = (right - left) as usize;
        // Small shapes are mostly letters and get finer rows.
        let fine = if self.area()[3] - self.area()[1] < 48 { 16 } else { 8 };
        self.all.sort_unstable_by(|a, b| a.top.total_cmp(&b.top));
        let mut next = 0;
        let mut active: Vec<Line> = Vec::new();
        let mut crossings: Vec<(f64, bool)> = Vec::new();
        let mut steps = vec![0f32; width + 2];
        for y in top..bottom {
            while next < self.all.len() && self.all[next].top < (y + 1) as f64 {
                active.push(self.all[next]);
                next += 1;
            }
            active.retain(|l| l.bottom > y as f64);
            if active.is_empty() {
                if next == self.all.len() {
                    break;
                }
                continue;
            }
            // Among thousands of lines nobody sees the finer rows.
            let rows = if active.len() > 2000 { 2 } else { fine };
            let share = 255. / rows as f32;
            let (mut from, mut to) = (width, 0usize);
            for row in 0..rows {
                let middle = y as f64 + (row as f64 + 0.5) / rows as f64;
                crossings.clear();
                crossings.extend(active.iter().filter(|l| l.top <= middle && l.bottom > middle).map(|l| (l.x + (middle - l.top) * l.slope, l.down)));
                crossings.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
                let mut turns = 0i32;
                let mut begin = 0.;
                for (x, down) in &crossings {
                    let before = if even_odd { turns & 1 != 0 } else { turns != 0 };
                    turns += if *down { 1 } else { -1 };
                    let after = if even_odd { turns & 1 != 0 } else { turns != 0 };
                    if !before && after {
                        begin = *x;
                    } else if before && !after {
                        let limit = |x: f64| (x - left as f64).clamp(0., width as f64);
                        let (a, b) = (limit(begin), limit(*x));
                        if b > a {
                            for (x, sign) in [(a, share), (b, -share)] {
                                let i = x as usize;
                                let part = (x - i as f64) as f32;
                                steps[i] += sign * (1. - part);
                                steps[i + 1] += sign * part;
                            }
                            from = from.min(a as usize);
                            to = to.max((b as usize + 1).min(width));
                        }
                    }
                }
            }
            let mut sum = 0.;
            for (i, step) in steps[from.min(to)..to].iter_mut().enumerate() {
                sum += core::mem::take(step);
                let amount = (sum + 0.5) as u8;
                if amount > 0 {
                    put(left + (from + i) as i32, y, amount);
                }
            }
            steps[width] = 0.;
            steps[width + 1] = 0.;
            if to < width {
                steps[to] = 0.;
            }
        }
    }
}
