//! CPU rasterization in straight-alpha ARGB, matching ImageCache. Shapes are
//! filled with area coverage: exact horizontally, four samples per row.
use crate::renderer::raster_utils::{cos_approx, sin_approx};
use alloc::{rc::Rc, vec, vec::Vec};

pub(super) type Point = (f32, f32);
pub(super) type Matrix = [f32; 6];
pub(super) const IDENTITY: Matrix = [1., 0., 0., 1., 0., 0.];
const MAX_POINTS: usize = 32768;
const ROWS: usize = 4;

pub(super) fn sqrt(n: f32) -> f32 {
    libjs::vm::native_math::sqrt_f64(n as f64) as f32
}

#[derive(Clone)]
pub(super) struct State {
    pub transform: Matrix,
    pub clip: [i32; 4],
    /// Coverage of a clip that is not a pixel-aligned rectangle.
    mask: Option<Rc<Vec<u8>>>,
}

impl State {
    pub fn map(&self, x: f32, y: f32) -> Point {
        let [a, b, c, d, e, f] = self.transform;
        (
            (a * x + c * y + e).clamp(-1e6, 1e6),
            (b * x + d * y + f).clamp(-1e6, 1e6),
        )
    }
    /// The user-space point shown at a canvas position.
    pub fn unmap(&self, x: f32, y: f32) -> Option<Point> {
        let [a, b, c, d, e, f] = self.transform;
        let determinant = a * d - b * c;
        let (x, y) = (x - e, y - f);
        (determinant != 0. && determinant.is_finite())
            .then(|| ((d * x - c * y) / determinant, (a * y - b * x) / determinant))
    }
    fn scale(&self) -> f32 {
        let [a, b, c, d, ..] = self.transform;
        sqrt((a * d - b * c).abs())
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

#[derive(Clone, Default)]
pub(super) struct Path {
    parts: Vec<(Vec<Point>, bool)>,
    points: usize,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Blend {
    Over, DestinationOver, SourceIn, DestinationIn, SourceOut, DestinationOut, SourceAtop, DestinationAtop,
    Xor, Copy, Lighter, Multiply, Screen, Darken, Lighten, Overlay, Difference,
}

impl Blend {
    pub fn parse(name: &str) -> Self {
        match name {
            "destination-over" => Self::DestinationOver,
            "source-in" => Self::SourceIn,
            "destination-in" => Self::DestinationIn,
            "source-out" => Self::SourceOut,
            "destination-out" => Self::DestinationOut,
            "source-atop" => Self::SourceAtop,
            "destination-atop" => Self::DestinationAtop,
            "xor" => Self::Xor,
            "copy" => Self::Copy,
            "lighter" => Self::Lighter,
            "multiply" => Self::Multiply,
            "screen" => Self::Screen,
            "darken" => Self::Darken,
            "lighten" => Self::Lighten,
            "overlay" => Self::Overlay,
            "difference" => Self::Difference,
            _ => Self::Over,
        }
    }
    /// Operators that also change pixels the shape does not cover.
    fn unbounded(self) -> bool {
        matches!(self, Self::SourceIn | Self::DestinationIn | Self::SourceOut | Self::DestinationAtop | Self::Copy)
    }
    fn mix(self, dst: u32, src: u32) -> u32 {
        if self == Self::Over {
            return over(dst, src);
        }
        let unit = |p: u32, shift: u32| ((p >> shift) & 255) as f32 / 255.;
        let (sa, da) = (unit(src, 24), unit(dst, 24));
        let (fa, fb) = match self {
            Self::DestinationOver => (1. - da, 1.),
            Self::SourceIn => (da, 0.),
            Self::DestinationIn => (0., sa),
            Self::SourceOut => (1. - da, 0.),
            Self::DestinationOut => (0., 1. - sa),
            Self::SourceAtop => (da, 1. - sa),
            Self::DestinationAtop => (1. - da, sa),
            Self::Xor => (1. - da, 1. - sa),
            Self::Copy => (1., 0.),
            Self::Lighter => (1., 1.),
            _ => (1., 1. - sa),
        };
        let alpha = (sa * fa + da * fb).min(1.);
        if alpha <= 0. {
            return 0;
        }
        let channel = |shift: u32| {
            let (s, d) = (unit(src, shift), unit(dst, shift));
            let blended = match self {
                Self::Multiply => s * d,
                Self::Screen => s + d - s * d,
                Self::Darken => s.min(d),
                Self::Lighten => s.max(d),
                Self::Overlay if d <= 0.5 => 2. * s * d,
                Self::Overlay => 1. - 2. * (1. - s) * (1. - d),
                Self::Difference => (s - d).abs(),
                _ => s,
            };
            let s = (1. - da) * s + da * blended;
            let value = ((s * sa * fa + d * da * fb) / alpha).clamp(0., 1.);
            ((value * 255. + 0.5) as u32) << shift
        };
        (((alpha * 255. + 0.5) as u32) << 24) | channel(16) | channel(8) | channel(0)
    }
}

pub(super) enum Shape {
    Linear([f32; 4]),
    Radial([f32; 6]),
    Conic([f32; 3]),
}

/// What a shape is filled with.
pub(super) enum Paint {
    Solid(u32),
    Gradient { shape: Shape, colors: Vec<u32> },
    Pattern { pixels: alloc::sync::Arc<Vec<u32>>, width: usize, height: usize, repeat: (bool, bool), alpha: f32 },
}

impl Paint {
    fn at(&self, state: &State, x: i32, y: i32) -> u32 {
        if let Self::Solid(color) = self {
            return *color;
        }
        let Some((x, y)) = state.unmap(x as f32 + 0.5, y as f32 + 0.5) else { return 0 };
        match self {
            Self::Solid(color) => *color,
            Self::Gradient { shape, colors } => {
                let Some(t) = shape.position(x, y) else { return 0 };
                colors[(t.clamp(0., 1.) * (colors.len() - 1) as f32 + 0.5) as usize]
            }
            Self::Pattern { pixels, width, height, repeat, alpha } => {
                let place = |v: f32, size: usize, repeat: bool| {
                    let v = if v < 0. { v as i64 - 1 } else { v as i64 };
                    if repeat { Some(v.rem_euclid(size as i64) as usize) }
                    else { (0..size as i64).contains(&v).then_some(v as usize) }
                };
                let (Some(x), Some(y)) = (place(x, *width, repeat.0), place(y, *height, repeat.1)) else { return 0 };
                fade(pixels[y * width + x], *alpha)
            }
        }
    }
}

impl Shape {
    fn position(&self, x: f32, y: f32) -> Option<f32> {
        match *self {
            Self::Linear([x0, y0, x1, y1]) => {
                let (dx, dy) = (x1 - x0, y1 - y0);
                let length = dx * dx + dy * dy;
                (length > 0.).then(|| ((x - x0) * dx + (y - y0) * dy) / length)
            }
            // The largest circle with a non-negative radius through the point.
            Self::Radial([x0, y0, r0, x1, y1, r1]) => {
                let (dx, dy, dr) = (x1 - x0, y1 - y0, r1 - r0);
                let (px, py) = (x - x0, y - y0);
                let a = dx * dx + dy * dy - dr * dr;
                let b = px * dx + py * dy + r0 * dr;
                let c = px * px + py * py - r0 * r0;
                let valid = |t: f32| (r0 + t * dr >= 0.).then_some(t);
                if a.abs() < 1e-6 {
                    return (b != 0.).then(|| c / (2. * b)).and_then(valid);
                }
                let root = b * b - a * c;
                if root < 0. {
                    return None;
                }
                let root = sqrt(root);
                let (t0, t1) = ((b + root) / a, (b - root) / a);
                valid(t0.max(t1)).or_else(|| valid(t0.min(t1)))
            }
            Self::Conic([start, cx, cy]) => {
                let turn = (crate::style::atan2_degrees(y - cy, x - cx) - start.to_degrees()) / 360.;
                let turn = turn % 1.;
                Some(if turn < 0. { turn + 1. } else { turn })
            }
        }
    }
}

pub(super) struct Pen<'a> {
    pub width: f32,
    pub cap: &'a str,
    pub join: &'a str,
    pub miter: f32,
    pub dashes: Vec<f32>,
    pub offset: f32,
}

pub(super) struct Raster {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
    pub dirty: bool,
    pub state: State,
    pub blend: Blend,
    pub path: Path,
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
                mask: None,
            },
            blend: Blend::Over,
            path: Path::default(),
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
                    self.pixel(x, y, (pixel & 0x00ff_ffff) | (a << 24));
                }
            }
        }
    }

    pub fn pixel(&mut self, x: i32, y: i32, color: u32) {
        let [x0, y0, x1, y1] = self.state.clip;
        if x < x0 || y < y0 || x >= x1 || y >= y1 {
            return;
        }
        let at = y as usize * self.width + x as usize;
        let color = match &self.state.mask {
            Some(mask) => fade(color, mask[at] as f32 / 255.),
            None => color,
        };
        self.pixels[at] = self.blend.mix(self.pixels[at], color);
        self.dirty = true;
    }
    /// Whether pixels may be written without looking at clip or operator.
    pub fn plain(&self) -> bool {
        self.state.mask.is_none() && self.blend == Blend::Over
    }
    pub fn begin(&mut self) {
        self.path = Path::default();
    }
    pub fn point(&mut self, p: Point, new_path: bool) {
        let path = &mut self.path;
        if path.points >= MAX_POINTS || !p.0.is_finite() || !p.1.is_finite() {
            return;
        }
        // Drawing on after closePath starts at the closed part's first point.
        match path.parts.last_mut() {
            Some((points, false)) if !new_path => points.push(p),
            Some((points, true)) if !new_path => {
                let first = points[0];
                path.parts.push((vec![first, p], false));
            }
            _ => path.parts.push((vec![p], false)),
        }
        path.points += 1;
    }
    pub fn close(&mut self) {
        if let Some((_, closed)) = self.path.parts.last_mut() {
            *closed = true;
        }
    }
    /// The current point on the canvas.
    fn current(&self) -> Option<Point> {
        let (points, closed) = self.path.parts.last()?;
        if *closed { points.first() } else { points.last() }.copied()
    }
    pub fn rectangle(&self, x: f32, y: f32, w: f32, h: f32) -> Path {
        let p = |x, y| self.state.map(x, y);
        Path { parts: vec![(vec![p(x, y), p(x + w, y), p(x + w, y + h), p(x, y + h)], true)], points: 4 }
    }
    pub fn add_rectangle(&mut self, x: f32, y: f32, w: f32, h: f32) {
        if self.path.points + 5 <= MAX_POINTS && [x, y, w, h].iter().all(|n| n.is_finite()) {
            let shape = self.rectangle(x, y, w, h);
            self.path.parts.extend(shape.parts);
            self.path.points += 4;
            self.point(self.state.map(x, y), true);
        }
    }
    /// A rectangle with corner radii clockwise from the top left.
    pub fn round_rectangle(&mut self, x: f32, y: f32, w: f32, h: f32, radii: [f32; 4]) {
        let (x, w) = if w < 0. { (x + w, -w) } else { (x, w) };
        let (y, h) = if h < 0. { (y + h, -h) } else { (y, h) };
        let mut shrink = 1f32;
        for (i, side) in [w, h, w, h].into_iter().enumerate() {
            let sum = radii[i] + radii[(i + 1) % 4];
            if sum > side {
                shrink = shrink.min(side / sum);
            }
        }
        let quarter = core::f32::consts::FRAC_PI_2;
        let [a, b, c, d] = radii.map(|r| r * shrink);
        self.point(self.state.map(x + a, y), true);
        for (r, cx, cy, turn) in [
            (b, x + w - b, y + b, 3.),
            (c, x + w - c, y + h - c, 0.),
            (d, x + d, y + h - d, 1.),
            (a, x + a, y + a, 2.),
        ] {
            if r > 0. {
                self.arc((cx, cy), r, r, 0., turn * quarter, (turn + 1.) * quarter, false);
            } else {
                self.point(self.state.map(cx, cy), false);
            }
        }
        self.close();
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
        let count = (delta.abs() * rx.max(ry) * self.state.scale().max(0.1) * 0.6) as usize;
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
    /// A line to a circle touching both tangents, then along it.
    pub fn arc_to(&mut self, (x1, y1): Point, (x2, y2): Point, radius: f32) {
        let Some((x0, y0)) = self.current().and_then(|p| self.state.unmap(p.0, p.1)) else {
            self.point(self.state.map(x1, y1), true);
            return;
        };
        let (ax, ay, bx, by) = (x0 - x1, y0 - y1, x2 - x1, y2 - y1);
        let (la, lb) = (sqrt(ax * ax + ay * ay), sqrt(bx * bx + by * by));
        let cross = ax * by - ay * bx;
        if la == 0. || lb == 0. || radius <= 0. || cross.abs() < 1e-6 * la * lb {
            self.point(self.state.map(x1, y1), false);
            return;
        }
        let cosine = ((ax * bx + ay * by) / (la * lb)).clamp(-1., 1.);
        let distance = radius * sqrt((1. + cosine) / (1. - cosine));
        let (ax, ay, bx, by) = (ax / la, ay / la, bx / lb, by / lb);
        let (t0, t1) = ((x1 + ax * distance, y1 + ay * distance), (x1 + bx * distance, y1 + by * distance));
        let side = if cross > 0. { 1. } else { -1. };
        let center = (t0.0 - ay * radius * side, t0.1 + ax * radius * side);
        let angle = |p: Point| crate::style::atan2_degrees(p.1 - center.1, p.0 - center.0).to_radians();
        self.arc(center, radius, radius, 0., angle(t0), angle(t1), cross > 0.);
    }
    pub fn curve(&mut self, b: Point, c: Option<Point>, d: Point) {
        if self.current().is_none() {
            self.point(b, true);
        }
        let a = self.current().unwrap_or(b);
        let mix = |a: Point, b: Point, t: f32| ((1. - t) * a.0 + t * b.0, (1. - t) * a.1 + t * b.1);
        let span = |a: Point, b: Point| (a.0 - b.0).abs() + (a.1 - b.1).abs();
        let length = span(a, b) + c.map_or(span(b, d), |c| span(b, c) + span(c, d));
        let steps = (sqrt(length) * 1.5).clamp(8., 64.) as usize;
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let p = if let Some(c) = c {
                let bc = mix(b, c, t);
                mix(mix(mix(a, b, t), bc, t), mix(bc, mix(c, d, t), t), t)
            } else {
                mix(mix(a, b, t), mix(b, d, t), t)
            };
            self.point(p, false);
        }
    }
    pub fn clip(&mut self, path: &Path, even_odd: bool) {
        let bounds = path.bounds();
        let [l, t, r, b] = self.state.clip;
        let next = [l.max(bounds[0]), t.max(bounds[1]), r.min(bounds[2]), b.min(bounds[3])];
        if !path.is_pixel_box() && next[0] < next[2] && next[1] < next[3] {
            let mut mask = vec![0u8; self.width * self.height];
            let (old, width) = (self.state.mask.take(), self.width);
            path.cover(next, even_odd, |y, x, coverage| {
                for (i, c) in coverage.iter().enumerate() {
                    let at = y as usize * width + x as usize + i;
                    let kept = old.as_ref().map_or(1., |m| m[at] as f32 / 255.);
                    mask[at] = (c.min(1.) * kept * 255. + 0.5) as u8;
                }
            });
            self.state.mask = Some(Rc::new(mask));
        }
        self.state.clip = next;
    }
    pub fn clear(&mut self, path: &Path) {
        let (width, mask) = (self.width, self.state.mask.clone());
        let pixels = &mut self.pixels;
        path.cover(self.state.clip, false, |y, x, coverage| {
            for (i, c) in coverage.iter().enumerate() {
                let at = y as usize * width + x as usize + i;
                let c = c.min(1.) * mask.as_ref().map_or(1., |m| m[at] as f32 / 255.);
                pixels[at] = fade(pixels[at], 1. - c);
            }
        });
        self.dirty = true;
    }
    pub fn fill(&mut self, path: &Path, paint: &Paint, even_odd: bool) {
        let (width, state, blend) = (self.width, self.state.clone(), self.blend);
        let [l, t, r, b] = state.clip;
        let untouched = blend.unbounded().then(|| self.pixels.clone());
        let pixels = &mut self.pixels;
        path.cover(state.clip, even_odd, |y, x, coverage| {
            let base = y as usize * width + x as usize;
            if let (Paint::Solid(color), Blend::Over, None) = (paint, blend, &state.mask) {
                for (pixel, &c) in pixels[base..].iter_mut().zip(coverage) {
                    if c >= 0.998 {
                        *pixel = over(*pixel, *color);
                    } else if c > 0.002 {
                        *pixel = over(*pixel, fade(*color, c));
                    }
                }
                return;
            }
            for (i, &c) in coverage.iter().enumerate() {
                let at = base + i;
                let c = state.mask.as_ref().map_or(c, |m| c * m[at] as f32 / 255.);
                if c <= 0.002 {
                    continue;
                }
                let color = paint.at(&state, x + i as i32, y);
                pixels[at] = blend.mix(pixels[at], if c < 0.998 { fade(color, c) } else { color });
            }
        });
        if let Some(before) = untouched {
            // Outside of the shape the source is transparent.
            let mut covered = vec![false; width];
            let mut rows = vec![Vec::new(); (b - t).max(0) as usize];
            path.cover(state.clip, even_odd, |y, x, coverage| {
                rows[(y - t) as usize] = coverage.iter().enumerate().filter(|c| *c.1 > 0.002).map(|c| x as usize + c.0).collect();
            });
            for (row, columns) in rows.iter().enumerate() {
                covered.fill(false);
                columns.iter().for_each(|&x| covered[x] = true);
                for x in l as usize..r.max(l) as usize {
                    let at = (t as usize + row) * width + x;
                    if !covered[x] && state.mask.as_ref().is_none_or(|m| m[at] > 0) {
                        pixels[at] = blend.mix(before[at], 0);
                    }
                }
            }
        }
        self.dirty = true;
    }
    pub fn stroke(&mut self, path: &Path, paint: &Paint, pen: &Pen) {
        let outline = self.outline(path, pen);
        self.fill(&outline, paint, false);
    }
    /// The area a pen covers, as pieces of one orientation.
    pub fn outline(&self, path: &Path, pen: &Pen) -> Path {
        let scale = self.state.scale();
        let half = pen.width * scale / 2.;
        let mut out = Path::default();
        if !(half > 0. && half.is_finite()) {
            return out;
        }
        let dashes: Vec<f32> = pen.dashes.iter().map(|d| d * scale).collect();
        let dashed = dashes.iter().sum::<f32>() > 0.01 && dashes.iter().all(|d| *d >= 0.);
        for (points, closed) in &path.parts {
            let mut line: Vec<Point> = Vec::with_capacity(points.len() + 1);
            for &p in points.iter().chain(closed.then(|| &points[0])) {
                if line.last().is_none_or(|q| (q.0 - p.0).abs() + (q.1 - p.1).abs() > 0.01) {
                    line.push(p);
                }
            }
            // The rectangle and moveTo leave a point behind that draws nothing.
            if line.len() < 2 && points.len() < 2 && !closed {
                continue;
            }
            if dashed {
                for piece in dash(&line, &dashes, pen.offset * scale) {
                    out.trace(&piece, false, half, pen);
                }
            } else {
                out.trace(&line, *closed && line.len() > 2, half, pen);
            }
        }
        out
    }
}

/// Split a line into its visible dashes.
fn dash(line: &[Point], pattern: &[f32], offset: f32) -> Vec<Vec<Point>> {
    let total: f32 = pattern.iter().sum::<f32>() * if pattern.len() % 2 == 1 { 2. } else { 1. };
    let mut left = offset % total;
    if left < 0. {
        left += total;
    }
    let mut index = 0;
    while left >= pattern[index % pattern.len()] {
        left -= pattern[index % pattern.len()];
        index += 1;
    }
    let mut left = pattern[index % pattern.len()] - left;
    let mut out = Vec::new();
    let mut piece = if index % 2 == 0 { vec![line[0]] } else { Vec::new() };
    for pair in line.windows(2) {
        let (mut from, to) = (pair[0], pair[1]);
        loop {
            let (dx, dy) = (to.0 - from.0, to.1 - from.1);
            let length = sqrt(dx * dx + dy * dy);
            if length <= left || out.len() >= MAX_POINTS / 8 {
                left -= length;
                if index % 2 == 0 {
                    piece.push(to);
                }
                break;
            }
            let t = left / length;
            from = (from.0 + dx * t, from.1 + dy * t);
            if index % 2 == 0 {
                piece.push(from);
                out.push(core::mem::take(&mut piece));
            } else {
                piece = vec![from];
            }
            index += 1;
            left = pattern[index % pattern.len()];
            // Two zero lengths in a row must not stop the walk.
            left = left.max(1e-3);
        }
    }
    if piece.len() > 1 {
        out.push(piece);
    }
    out
}

impl Path {
    fn bounds(&self) -> [i32; 4] {
        let mut out = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
        for &(x, y) in self.parts.iter().filter(|p| p.0.len() > 2).flat_map(|p| &p.0) {
            let (l, t) = (floor(x), floor(y));
            out = [
                out[0].min(l),
                out[1].min(t),
                out[2].max(l + (x > l as f32) as i32),
                out[3].max(t + (y > t as f32) as i32),
            ];
        }
        if out[0] > out[2] { [0; 4] } else { out }
    }
    fn is_pixel_box(&self) -> bool {
        let mut shapes = self.parts.iter().filter(|p| p.0.len() > 1);
        let (Some((p, _)), None) = (shapes.next(), shapes.next()) else { return false };
        p.len() == 4
            && p.iter().all(|p| p.0 == floor(p.0) as f32 && p.1 == floor(p.1) as f32)
            && (0..4).all(|i| p[i].0 == p[(i + 1) % 4].0 || p[i].1 == p[(i + 1) % 4].1)
            && p[0].0 != p[2].0
            && p[0].1 != p[2].1
    }
    /// Whether the area contains a canvas position.
    pub fn contains(&self, x: f32, y: f32, even_odd: bool) -> bool {
        let mut winding = 0;
        for (points, _) in &self.parts {
            let mut from = points[points.len() - 1];
            for &to in points {
                if (from.1 <= y) != (to.1 <= y) && from.0 + (to.0 - from.0) * (y - from.1) / (to.1 - from.1) > x {
                    winding += if to.1 > from.1 { 1 } else { -1 };
                }
                from = to;
            }
        }
        if even_odd { winding % 2 != 0 } else { winding != 0 }
    }
    /// Report the covered share of the pixels, row by row. Those outside of
    /// a reported run are not covered.
    fn cover(&self, [l, t, r, b]: [i32; 4], even_odd: bool, mut row: impl FnMut(i32, i32, &[f32])) {
        let bounds = self.bounds();
        let (left, right) = (l.max(bounds[0]), r.min(bounds[2]));
        let (top, bottom) = (t.max(bounds[1]), b.min(bounds[3]));
        if left >= right || top >= bottom {
            return;
        }
        let mut edges: Vec<Edge> = Vec::new();
        for (points, _) in self.parts.iter().filter(|p| p.0.len() > 2) {
            let mut from = points[points.len() - 1];
            for &to in points {
                if from.1 != to.1 {
                    let (a, z, dir) = if from.1 < to.1 { (from, to, 1) } else { (to, from, -1) };
                    if z.1 > top as f32 && a.1 < bottom as f32 {
                        edges.push((a.1, z.1, a.0, (z.0 - a.0) / (z.1 - a.1), dir));
                    }
                }
                from = to;
            }
        }
        edges.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let mut coverage = vec![0f32; (right - left) as usize];
        // The part of the row that has values. A line across the whole canvas
        // touches a few pixels of each row.
        let mut used = (0, 0);
        let (mut active, mut next): (Vec<usize>, usize) = (Vec::new(), 0);
        let mut crossings: Vec<(f32, i32)> = Vec::new();
        for y in top..bottom {
            while next < edges.len() && edges[next].0 < (y + 1) as f32 {
                active.push(next);
                next += 1;
            }
            active.retain(|&i| edges[i].1 > y as f32);
            if active.is_empty() {
                continue;
            }
            // Upright edges through the whole row, as of bars and grid lines,
            // look the same on every line.
            let upright = active.iter().all(|&i| {
                let (a, z, _, slope, _) = edges[i];
                slope == 0. && a <= y as f32 && z >= (y + 1) as f32
            });
            let lines = if upright { 1 } else { ROWS };
            let weight = 1. / lines as f32;
            if active.len() > 48 {
                arrange(&mut active, &edges, y as f32 + 0.5 * weight);
            }
            coverage[used.0..used.1].fill(0.);
            used = (coverage.len(), 0);
            for sample in 0..lines {
                let sy = y as f32 + (sample as f32 + 0.5) * weight;
                crossings.clear();
                for &i in &active {
                    let (a, z, x, slope, dir) = edges[i];
                    if a <= sy && sy < z {
                        crossings.push((x + (sy - a) * slope, dir));
                    }
                }
                // They keep their order from one line to the next, mostly.
                for i in 1..crossings.len() {
                    let mut at = i;
                    while at > 0 && crossings[at].0 < crossings[at - 1].0 {
                        crossings.swap(at, at - 1);
                        at -= 1;
                    }
                }
                let mut winding = 0;
                for pair in crossings.windows(2) {
                    winding += pair[0].1;
                    if if even_odd { winding % 2 != 0 } else { winding != 0 } {
                        let (first, end) = span(&mut coverage, pair[0].0 - left as f32, pair[1].0 - left as f32, weight);
                        used = (used.0.min(first), used.1.max(end));
                    }
                }
            }
            if used.0 < used.1 {
                row(y, left + used.0 as i32, &coverage[used.0..used.1]);
            } else {
                used = (0, 0);
            }
        }
    }
    /// Add one convex piece, turned to the common orientation.
    fn piece(&mut self, mut points: Vec<Point>) {
        if self.points + points.len() > MAX_POINTS * 8 {
            return;
        }
        let mut area = 0.;
        for i in 0..points.len() {
            let (a, b) = (points[i], points[(i + 1) % points.len()]);
            area += a.0 * b.1 - b.0 * a.1;
        }
        if area < 0. {
            points.reverse();
        }
        self.points += points.len();
        self.parts.push((points, true));
    }
    fn disc(&mut self, (x, y): Point, radius: f32) {
        let count = (radius * 3.).clamp(8., 64.) as usize;
        let step = core::f32::consts::TAU / count as f32;
        self.piece((0..count).map(|i| {
            let t = i as f32 * step;
            (x + radius * cos_approx(t), y + radius * sin_approx(t))
        }).collect());
    }
    fn trace(&mut self, line: &[Point], closed: bool, half: f32, pen: &Pen) {
        if line.len() < 2 {
            match (pen.cap, line.first()) {
                ("round", Some(&p)) => self.disc(p, half),
                ("square", Some(&(x, y))) => self.piece(vec![(x - half, y - half), (x + half, y - half), (x + half, y + half), (x - half, y + half)]),
                _ => {}
            }
            return;
        }
        let direction = |i: usize| {
            let (a, b) = (line[i], line[i + 1]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let length = sqrt(dx * dx + dy * dy).max(1e-6);
            (dx / length * half, dy / length * half)
        };
        let last = line.len() - 2;
        for i in 0..=last {
            let (mut a, mut b, (dx, dy)) = (line[i], line[i + 1], direction(i));
            if !closed && pen.cap == "square" {
                if i == 0 { a = (a.0 - dx, a.1 - dy); }
                if i == last { b = (b.0 + dx, b.1 + dy); }
            }
            self.piece(vec![(a.0 - dy, a.1 + dx), (b.0 - dy, b.1 + dx), (b.0 + dy, b.1 - dx), (a.0 + dy, a.1 - dx)]);
            let next = if i < last { i + 1 } else if closed { 0 } else { continue };
            if half < 0.4 {
                continue;
            }
            let (p, (ex, ey)) = (line[i + 1], direction(next));
            if pen.join == "round" {
                self.disc(p, half);
                continue;
            }
            // The corner opens on the side away from the turn.
            let side = if dx * ey - dy * ex > 0. { -1. } else { 1. };
            let (u, v) = ((p.0 - dy * side, p.1 + dx * side), (p.0 - ey * side, p.1 + ex * side));
            let cosine = (dx * ex + dy * ey) / (half * half);
            let mut corner = vec![p, u];
            // Miter length over line width is 1 / cos(half the turn).
            let ratio = 2. / (1. + cosine).max(1e-6);
            if pen.join != "bevel" && ratio <= pen.miter * pen.miter {
                let (mx, my) = ((u.0 + v.0) / 2. - p.0, (u.1 + v.1) / 2. - p.1);
                corner.push((p.0 + mx * ratio, p.1 + my * ratio));
            }
            corner.push(v);
            self.piece(corner);
        }
        if !closed && pen.cap == "round" {
            self.disc(line[0], half);
            self.disc(line[line.len() - 1], half);
        }
    }
}

/// Top, bottom, x at the top, x per row, direction.
type Edge = (f32, f32, f32, f32, i32);

/// Order the edges of a row from left to right. Those that begin in it stand
/// behind all others, and a chart has hundreds of them, too many to move one
/// by one for each line.
#[inline(never)]
fn arrange(active: &mut [usize], edges: &[Edge], line: f32) {
    active.sort_by_cached_key(|&i| {
        let (a, z, x, slope, _) = edges[i];
        // Sixteenths of a pixel are close enough.
        ((x + (line.clamp(a, z) - a) * slope) * 16.) as i32
    });
}

fn floor(n: f32) -> i32 {
    let i = n as i32;
    i - (i as f32 > n) as i32
}

/// Add to the covered shares and return the range that changed.
fn span(coverage: &mut [f32], start: f32, end: f32, weight: f32) -> (usize, usize) {
    let (start, end) = (start.max(0.), end.min(coverage.len() as f32));
    if start >= end {
        return (usize::MAX, 0);
    }
    let (first, last) = (start as usize, end as usize);
    if first == last {
        coverage[first] += (end - start) * weight;
        return (first, first + 1);
    }
    coverage[first] += (first as f32 + 1. - start) * weight;
    coverage[first + 1..last].iter_mut().for_each(|c| *c += weight);
    if let Some(c) = coverage.get_mut(last) {
        *c += (end - last as f32) * weight;
    }
    (first, coverage.len().min(last + 1))
}

pub(super) fn fade(color: u32, share: f32) -> u32 {
    let alpha = ((color >> 24) as f32 * share.clamp(0., 1.) + 0.5) as u32;
    if alpha == 0 { 0 } else { color & 0xff_ffff | (alpha << 24) }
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

#[test]
fn runs_of_a_row_cover_what_whole_rows_do() {
    let mut seed = 7u32;
    let mut random = move |n: u32| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) % n
    };
    for round in 0..600 {
        let mut path = Path::default();
        let many = if round % 10 == 0 { 30 } else { 5 };
        for _ in 0..1 + random(4) {
            let points = (0..3 + random(many)).map(|_| (random(900) as f32 / 10. - 15., random(900) as f32 / 10. - 15.)).collect();
            path.parts.push((points, true));
        }
        if round % 4 == 1 {
            // Upright rectangles, alone or over each other and of both turns.
            path.parts.clear();
            for _ in 0..1 + random(4) {
                let mut at = || random(900) as f32 / 10. - 15.;
                let (l, t, r, b) = (at(), at(), at(), at());
                path.parts.push((vec![(l, t), (r, t), (r, b), (l, b)], true));
            }
        }
        let clip = [random(8) as i32, random(8) as i32, 40 + random(20) as i32, 40 + random(20) as i32];
        let mut shares = vec![0f32; 60 * 60];
        let mut last = -1;
        path.cover(clip, round % 2 == 0, |y, x, coverage| {
            assert!(y > last && x >= clip[0] && x as usize + coverage.len() <= clip[2] as usize);
            last = y;
            let at = y as usize * 60 + x as usize;
            shares[at..at + coverage.len()].copy_from_slice(coverage);
        });
        for (at, &share) in shares.iter().enumerate() {
            let (x, y) = ((at % 60) as i32, (at / 60) as i32);
            let inside = x >= clip[0] && x < clip[2] && y >= clip[1] && y < clip[3];
            // The exact share along the same lines of the pixel.
            let mut hits = 0;
            for row in 0..ROWS {
                for column in 0..64 {
                    let (px, py) = (x as f32 + (column as f32 + 0.5) / 64., y as f32 + (row as f32 + 0.5) / ROWS as f32);
                    hits += (inside && path.contains(px, py, round % 2 == 0)) as u32;
                }
            }
            let exact = hits as f32 / (64 * ROWS) as f32;
            assert!((share - exact).abs() < 0.04, "round {round} pixel {x},{y}: {share} {exact}");
        }
    }
}
