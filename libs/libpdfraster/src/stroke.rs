//! Lines with a width, as a set of simple shapes that are filled together.
use crate::fill::{flatten, Lines};
use alloc::vec::Vec;
use libpdf::draw::at;
use libpdf::{root, turn, Segment};

/// Dashes of one path.
const DASHES: usize = 100_000; // of one page

#[derive(Clone)]
pub struct Pen {
    pub width: f64,
    pub cap: u8,
    pub join: u8,
    pub miter: f64,
    pub phase: f64,
    pub dashes: Vec<f64>,
}

type Point = [f64; 2];

struct Shapes<'a> {
    m: [f64; 6],
    half: f64,
    /// Points of a quarter circle.
    round: usize,
    lines: &'a mut Lines,
}
impl Shapes<'_> {
    /// All shapes turn the same way, so that they add up where they overlap.
    fn shape(&mut self, points: &[Point]) {
        let n = points.len();
        let area: f64 = (0..n).map(|i| {
            let (a, b) = (points[i], points[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        }).sum();
        for i in 0..n {
            let (a, b) = (at(self.m, points[i]), at(self.m, points[(i + 1) % n]));
            if area >= 0. { self.lines.line(a, b) } else { self.lines.line(b, a) }
        }
    }
    fn circle(&mut self, c: Point) {
        let count = self.round * 4;
        let points: Vec<Point> = (0..count).map(|i| {
            let (s, k) = turn(360. * i as f64 / count as f64);
            [c[0] + k * self.half, c[1] + s * self.half]
        }).collect();
        self.shape(&points);
    }
}

fn direction(a: Point, b: Point) -> Option<Point> {
    let (x, y) = (b[0] - a[0], b[1] - a[1]);
    let length = root(x * x + y * y);
    (length > 1e-9).then(|| [x / length, y / length])
}

pub fn outline(path: &[Segment], pen: &Pen, m: [f64; 6], lines: &mut Lines) {
    let scale = root((m[0] * m[3] - m[1] * m[2]).abs()).max(1e-6);
    // The thinnest line is one pixel wide.
    let half = pen.width.max(1. / scale) / 2.;
    let round = (crate::ceil(root(half * scale) * 1.5) as usize).clamp(2, 24);
    let mut shapes = Shapes { m, half, round, lines };
    let mut part: Vec<Point> = Vec::new();
    let mut end = |part: &mut Vec<Point>, closed: bool| {
        if !part.is_empty() {
            dash(part, closed, pen, &mut shapes);
            part.clear();
        }
    };
    let mut first = [0.; 2];
    for s in path {
        match s {
            Segment::Move(p) => {
                end(&mut part, false);
                first = *p;
                part.push(*p);
            }
            Segment::Line(p) => part.push(*p),
            Segment::Curve(c) => {
                let from = part.last().copied().unwrap_or(first);
                flatten(from, *c, scale, |p| part.push(p));
            }
            Segment::Close => {
                end(&mut part, true);
                part.push(first);
            }
        }
    }
    // After `Close` a single point is left, which is no line.
    if part.len() > 1 || !matches!(path.last(), Some(Segment::Close)) {
        end(&mut part, false);
    }
}

fn dash(points: &[Point], closed: bool, pen: &Pen, shapes: &mut Shapes) {
    let total: f64 = pen.dashes.iter().sum();
    // Dashes that nobody can tell apart are one line.
    let scale = libpdf::root((shapes.m[0] * shapes.m[3] - shapes.m[1] * shapes.m[2]).abs());
    if pen.dashes.is_empty() || !(total * scale > 0.1) {
        return solid(points, closed, pen, shapes);
    }
    let mut points = points.to_vec();
    if closed {
        points.push(points[0]);
    }
    let count = pen.dashes.len();
    let whole = total * if count % 2 == 1 { 2. } else { 1. };
    let mut left = pen.phase - whole * (pen.phase / whole) as i64 as f64;
    if left < 0. {
        left += whole;
    }
    let mut i = 0;
    while left >= pen.dashes[i % count] && i < 2 * count {
        left -= pen.dashes[i % count];
        i += 1;
    }
    let mut rest = pen.dashes[i % count] - left;
    let mut piece = Vec::from([points[0]]);
    for pair in points.windows(2) {
        let (mut a, b) = (pair[0], pair[1]);
        let Some(d) = direction(a, b) else { continue };
        let mut length = (b[0] - a[0]) * d[0] + (b[1] - a[1]) * d[1];
        while length > rest && shapes.lines.dashes < DASHES {
            a = [a[0] + d[0] * rest, a[1] + d[1] * rest];
            length -= rest;
            piece.push(a);
            if i % 2 == 0 {
                solid(&piece, false, pen, shapes);
            }
            shapes.lines.dashes += 1;
            piece.clear();
            piece.push(a);
            i += 1;
            rest = pen.dashes[i % count];
        }
        rest -= length;
        piece.push(b);
    }
    if i % 2 == 0 && piece.len() > 1 {
        solid(&piece, false, pen, shapes);
    }
}

fn solid(points: &[Point], closed: bool, pen: &Pen, shapes: &mut Shapes) {
    let mut p: Vec<Point> = Vec::with_capacity(points.len());
    for &point in points {
        if p.last().is_none_or(|l| direction(*l, point).is_some()) {
            p.push(point);
        }
    }
    if closed && p.len() > 1 && direction(p[p.len() - 1], p[0]).is_none() {
        p.pop();
    }
    let h = shapes.half;
    if p.len() < 2 {
        // A dot, seen only with ends that stand out.
        let [x, y] = p[0];
        match pen.cap {
            1 => shapes.circle(p[0]),
            2 => shapes.shape(&[[x - h, y - h], [x + h, y - h], [x + h, y + h], [x - h, y + h]]),
            _ => {}
        }
        return;
    }
    let count = p.len();
    let sides = if closed { count } else { count - 1 };
    let along: Vec<Point> = (0..sides).filter_map(|i| direction(p[i], p[(i + 1) % count])).collect();
    if along.len() != sides {
        return;
    }
    for (i, d) in along.iter().enumerate() {
        let (mut a, mut b) = (p[i], p[(i + 1) % count]);
        if pen.cap == 2 && !closed {
            if i == 0 {
                a = [a[0] - d[0] * h, a[1] - d[1] * h];
            }
            if i + 1 == sides {
                b = [b[0] + d[0] * h, b[1] + d[1] * h];
            }
        }
        let (nx, ny) = (-d[1] * h, d[0] * h);
        shapes.shape(&[[a[0] + nx, a[1] + ny], [a[0] - nx, a[1] - ny], [b[0] - nx, b[1] - ny], [b[0] + nx, b[1] + ny]]);
    }
    if pen.cap == 1 && !closed {
        shapes.circle(p[0]);
        shapes.circle(p[count - 1]);
    }
    for i in if closed { 0..count } else { 1..count - 1 } {
        let (before, after, c) = (along[(i + sides - 1) % sides], along[i % sides], p[i]);
        let cross = before[0] * after[1] - before[1] * after[0];
        let dot = before[0] * after[0] + before[1] * after[1];
        if cross.abs() < 1e-6 && dot > 0. {
            continue;
        }
        if pen.join == 1 && dot < 0.95 {
            shapes.circle(c);
            continue;
        }
        // The outer side of the bend.
        let side = if cross > 0. { -h } else { h };
        let a = [c[0] - before[1] * side, c[1] + before[0] * side];
        let b = [c[0] - after[1] * side, c[1] + after[0] * side];
        // 1 / sin(half the angle between the lines), squared.
        let sharp = 2. / (1. + dot).max(1e-9);
        if pen.join != 2 && sharp <= pen.miter * pen.miter {
            let (x, y) = (a[0] + b[0] - 2. * c[0], a[1] + b[1] - 2. * c[1]);
            let length = root(x * x + y * y).max(1e-9);
            let far = h * root(sharp) / length;
            shapes.shape(&[c, a, [c[0] + x * far, c[1] + y * far], b]);
        } else {
            shapes.shape(&[c, a, b]);
        }
    }
}
