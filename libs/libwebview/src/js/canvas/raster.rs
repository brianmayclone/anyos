//! CPU rasterization in straight-alpha ARGB, matching ImageCache.
use crate::renderer::raster_utils::{cos_approx, sin_approx};
use alloc::{vec, vec::Vec};

pub(super) type Point = (f32, f32);
pub(super) type Matrix = [f32; 6];
pub(super) const IDENTITY: Matrix = [1., 0., 0., 1., 0., 0.];
const MAX_POINTS: usize = 32768;

#[derive(Clone, Copy)]
pub(super) struct State {
    pub transform: Matrix,
    pub clip: [i32; 4],
}

impl State {
    pub fn map(&self, x: f32, y: f32) -> Point {
        let [a, b, c, d, e, f] = self.transform;
        (
            (a * x + c * y + e).clamp(-1e6, 1e6),
            (b * x + d * y + f).clamp(-1e6, 1e6),
        )
    }
    pub fn compose(&mut self, [u, v, w, x, y, z]: Matrix) {
        let [a, b, c, d, e, f] = self.transform;
        let next = [
            a * u + c * v,
            b * u + d * v,
            a * w + c * x,
            b * w + d * x,
            a * y + c * z + e,
            b * y + d * z + f,
        ];
        if next.iter().all(|n| n.is_finite()) {
            self.transform = next;
        }
    }
}

pub(super) struct Raster {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
    pub dirty: bool,
    pub state: State,
    paths: Vec<Vec<Point>>,
    points: usize,
}
impl Raster {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; width * height],
            dirty: true,
            state: State {
                transform: IDENTITY,
                clip: [0, 0, width as i32, height as i32],
            },
            paths: Vec::new(),
            points: 0,
        }
    }
    /// Inverse map destination pixel centres through the current affine
    /// transform. Drawing from a snapshot also supports overlapping copies.
    pub fn blit(
        &mut self,
        src: &[u32],
        width: usize,
        source: [f32; 4],
        dest: [f32; 4],
        alpha: f32,
    ) {
        let [a, b, c, d, e, f] = self.state.transform;
        let determinant = a * d - b * c;
        if width == 0
            || !determinant.is_finite()
            || determinant == 0.
            || !source.iter().chain(dest.iter()).all(|n| n.is_finite())
            || alpha <= 0.
            || !alpha.is_finite()
        {
            return;
        }
        let [sx, sy, sw, sh] = source;
        let [dx, dy, dw, dh] = dest;
        if sw == 0. || sh == 0. || dw == 0. || dh == 0. {
            return;
        }
        let (sx, sy, dx, dy) = (
            sx.min(sx + sw),
            sy.min(sy + sh),
            dx.min(dx + dw),
            dy.min(dy + dh),
        );
        let (sw, sh, dw, dh) = (sw.abs(), sh.abs(), dw.abs(), dh.abs());
        let points = [
            self.state.map(dx, dy),
            self.state.map(dx + dw, dy),
            self.state.map(dx, dy + dh),
            self.state.map(dx + dw, dy + dh),
        ];
        let [left, top, right, bottom] = self.state.clip;
        let x0 = points.iter().map(|p| p.0 as i32).min().unwrap().max(left);
        let y0 = points.iter().map(|p| p.1 as i32).min().unwrap().max(top);
        let x1 = (points.iter().map(|p| p.0 as i32).max().unwrap() + 1).min(right);
        let y1 = (points.iter().map(|p| p.1 as i32).max().unwrap() + 1).min(bottom);
        let height = src.len() / width;
        let opacity = alpha.min(1.);
        for y in y0..y1 {
            let py = y as f32 + 0.5 - f;
            for x in x0..x1 {
                let px = x as f32 + 0.5 - e;
                let local_x = (d * px - c * py) / determinant - dx;
                let local_y = (a * py - b * px) / determinant - dy;
                if !(0.0..dw).contains(&local_x) || !(0.0..dh).contains(&local_y) {
                    continue;
                }
                let xx = sx + local_x * sw / dw;
                let yy = sy + local_y * sh / dh;
                if !(0.0..width as f32).contains(&xx) || !(0.0..height as f32).contains(&yy) {
                    continue;
                }
                let pixel = src[yy as usize * width + xx as usize];
                let a = ((pixel >> 24) as f32 * opacity + 0.5) as u32;
                if a != 0 {
                    self.pixel(x, y, (pixel & 0x00ff_ffff) | (a << 24), false);
                }
            }
        }
    }

    pub fn pixel(&mut self, x: i32, y: i32, color: u32, clear: bool) {
        let [x0, y0, x1, y1] = self.state.clip;
        if x < x0 || y < y0 || x >= x1 || y >= y1 {
            return;
        }
        let dst = &mut self.pixels[y as usize * self.width + x as usize];
        *dst = if clear { 0 } else { over(*dst, color) };
        self.dirty = true;
    }
    pub fn begin(&mut self) {
        self.paths.clear();
        self.points = 0;
    }
    pub fn point(&mut self, p: Point, new_path: bool) {
        if self.points >= MAX_POINTS || !p.0.is_finite() || !p.1.is_finite() {
            return;
        }
        if new_path || self.paths.is_empty() {
            self.paths.push(vec![p]);
        } else if let Some(path) = self.paths.last_mut() {
            path.push(p);
        }
        self.points += 1;
    }
    pub fn close(&mut self) {
        if let Some(first) = self.paths.last().and_then(|path| path.first()).copied() {
            self.point(first, false);
        }
    }
    pub fn rectangle(&self, x: f32, y: f32, w: f32, h: f32) -> [Point; 5] {
        let p = |x, y| self.state.map(x, y);
        [p(x, y), p(x + w, y), p(x + w, y + h), p(x, y + h), p(x, y)]
    }
    pub fn arc(
        &mut self,
        center: Point,
        rx: f32,
        ry: f32,
        rot: f32,
        start: f32,
        end: f32,
        ccw: bool,
    ) {
        if rx <= 0. || ry <= 0. {
            return;
        }
        let tau = core::f32::consts::TAU;
        let mut delta = end - start;
        if ccw {
            if delta <= -tau {
                delta = -tau;
            } else if delta > 0. {
                delta = delta % tau - tau;
            }
        } else if delta >= tau {
            delta = tau;
        } else if delta < 0. {
            delta = delta % tau + tau;
        }
        let count = (delta.abs() * rx.max(ry) * 0.6) as usize;
        let count = count.clamp(8, 192);
        let (c, s) = (cos_approx(rot), sin_approx(rot));
        for i in 0..=count {
            let t = start + delta * i as f32 / count as f32;
            let (x, y) = (rx * cos_approx(t), ry * sin_approx(t));
            self.point(
                self.state
                    .map(center.0 + c * x - s * y, center.1 + s * x + c * y),
                false,
            );
        }
    }
    pub fn curve(&mut self, b: Point, c: Option<Point>, d: Point) {
        let Some(a) = self.paths.last().and_then(|p| p.last()).copied() else {
            self.point(d, false);
            return;
        };
        let mix = |a: Point, b: Point, t: f32| ((1. - t) * a.0 + t * b.0, (1. - t) * a.1 + t * b.1);
        for i in 1..=16 {
            let t = i as f32 / 16.;
            let p = if let Some(c) = c {
                let bc = mix(b, c, t);
                mix(mix(mix(a, b, t), bc, t), mix(bc, mix(c, d, t), t), t)
            } else {
                mix(mix(a, b, t), mix(b, d, t), t)
            };
            self.point(p, false);
        }
    }
    pub fn clip(&mut self) {
        // Axis-aligned path bounds, exact for chart plot-area rectangles.
        let mut bounds = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
        for &(x, y) in self.paths.iter().flatten() {
            bounds[0] = bounds[0].min(x as i32);
            bounds[1] = bounds[1].min(y as i32);
            bounds[2] = bounds[2].max(x as i32);
            bounds[3] = bounds[3].max(y as i32);
        }
        let [l, t, r, b] = self.state.clip;
        self.state.clip = [
            l.max(bounds[0]),
            t.max(bounds[1]),
            r.min(bounds[2]),
            b.min(bounds[3]),
        ];
    }
    pub fn paint(&mut self, color: u32, stroke: Option<f32>) {
        let paths = core::mem::take(&mut self.paths);
        for path in &paths {
            if let Some(width) = stroke {
                self.stroke(path, color, width);
            } else {
                self.fill(path, color, false);
            }
        }
        self.paths = paths;
    }
    pub fn fill(&mut self, path: &[Point], color: u32, clear: bool) {
        if path.len() < 3 {
            return;
        }
        let [l, t, r, b] = self.state.clip;
        let min = path.iter().map(|p| p.1 as i32).min().unwrap().max(t);
        let max = path
            .iter()
            .map(|p| p.1 as i32)
            .max()
            .unwrap()
            .saturating_add(1)
            .min(b);
        let mut edges = Vec::new();
        for row in min..max {
            let y = row as f32 + 0.5;
            edges.clear();
            let (mut x0, mut y0) = path[path.len() - 1];
            for &(x1, y1) in path {
                if (y0 <= y && y < y1) || (y1 <= y && y < y0) {
                    let x = x0 + (x1 - x0) * (y - y0) / (y1 - y0);
                    edges.push((x + 0.5) as i32);
                }
                (x0, y0) = (x1, y1);
            }
            edges.sort_unstable();
            for pair in edges.chunks_exact(2) {
                let x0 = pair[0].max(l);
                let x1 = pair[1].min(r);
                if x0 >= x1 {
                    continue;
                }
                let base = row as usize * self.width;
                let dst = &mut self.pixels[base + x0 as usize..base + x1 as usize];
                if clear || color >> 24 == 255 {
                    dst.fill(if clear { 0 } else { color });
                } else {
                    for p in dst {
                        *p = over(*p, color);
                    }
                }
                self.dirty = true;
            }
        }
    }
    pub fn stroke(&mut self, path: &[Point], color: u32, width: f32) {
        let half = ((width * 0.5) as i32).clamp(0, 32);
        for edge in path.windows(2) {
            let (x, y) = edge[0];
            let dx = edge[1].0 - x;
            let dy = edge[1].1 - y;
            let steps = dx.abs().max(dy.abs()) as usize;
            // Clip before stepping. Coordinates outside the viewport must not
            // turn a single path into millions of invisible pixel operations.
            let [l, t, r, b] = self.state.clip;
            let (mut start, mut end) = (0f32, 1f32);
            for (p, d, a, z) in [(x, dx, l, r), (y, dy, t, b)] {
                let (lo, hi) = (a as f32 - half as f32, z as f32 + half as f32);
                if d.abs() < f32::EPSILON {
                    if p < lo || p >= hi {
                        end = -1.;
                    }
                } else {
                    let (u, v) = ((lo - p) / d, (hi - p) / d);
                    start = start.max(u.min(v));
                    end = end.min(u.max(v));
                }
            }
            if start > end {
                continue;
            }
            let n = steps.max(1);
            for i in (start * n as f32) as usize..=(end * n as f32) as usize {
                let u = i as f32 / n as f32;
                let a = (x + dx * u) as i32;
                let b = (y + dy * u) as i32;
                for d in -half..=half {
                    let (xx, yy) = if dx.abs() >= dy.abs() {
                        (a, b + d)
                    } else {
                        (a + d, b)
                    };
                    self.pixel(xx, yy, color, false);
                }
            }
        }
    }
}

fn over(dst: u32, src: u32) -> u32 {
    let a = src >> 24;
    if a == 255 || dst >> 24 == 0 {
        return src;
    }
    if a == 0 {
        return dst;
    }
    let b = ((dst >> 24) * (255 - a) + 127) / 255;
    let alpha = a + b;
    let channel =
        |shift: u32| (((src >> shift) & 255) * a + ((dst >> shift) & 255) * b + alpha / 2) / alpha;
    (alpha << 24) | (channel(16) << 16) | (channel(8) << 8) | channel(0)
}
