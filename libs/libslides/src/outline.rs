// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Edges of shapes by their name in PPTX files, as paths in the box of the shape.

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::f64::consts::{PI, TAU};

use libpdfwrite::{Path, Segment};

use crate::shape::{Outline, Piece};

/// Control points of a quarter of a circle.
const ROUND: f64 = 0.552_284_75;

/// Names that [`pieces`] draws as they are meant.
pub const KNOWN: [&str; 37] = [
    "rect", "roundRect", "ellipse", "triangle", "rtTriangle", "diamond", "parallelogram", "trapezoid", "pentagon", "homePlate", "chevron",
    "hexagon", "octagon", "star4", "star5", "star6", "star8", "plus", "rightArrow", "leftArrow", "upArrow", "downArrow", "leftRightArrow",
    "upDownArrow", "heart", "donut", "wedgeRectCallout", "wedgeRoundRectCallout", "wedgeEllipseCallout", "round2SameRect", "snip1Rect",
    "cloud", "line", "straightConnector1", "bentConnector3", "curvedConnector3", "flowChartTerminator",
];

pub fn is_known(name: &str) -> bool {
    KNOWN.contains(&name)
}

/// What is filled and stroked, scaled to a box of `w` by `h`.
pub fn pieces(outline: &Outline, w: f64, h: f64) -> Vec<Piece> {
    match outline {
        Outline::Free(pieces) => pieces.iter().map(|piece| {
            let scale = |size: f64, whole: f64| if size > 0. { whole / size } else { 1. };
            let (x, y) = (scale(piece.size.0, w), scale(piece.size.1, h));
            Piece { size: (w, h), path: moved(&piece.path, [x, 0., 0., y, 0., 0.]), ..*piece }
        }).collect(),
        Outline::Named { name, values } => {
            let open = matches!(&**name, "line" | "straightConnector1" | "bentConnector3" | "curvedConnector3");
            alloc::vec![Piece { size: (w, h), path: named(name, values, w, h), fill: !open, stroke: true }]
        }
    }
}

pub fn moved(path: &[Segment], m: [f64; 6]) -> Path {
    let at = |p: [f64; 2]| [p[0] * m[0] + p[1] * m[2] + m[4], p[0] * m[1] + p[1] * m[3] + m[5]];
    path.iter().map(|s| match *s {
        Segment::Move(p) => Segment::Move(at(p)),
        Segment::Line(p) => Segment::Line(at(p)),
        Segment::Curve(c) => Segment::Curve(c.map(at)),
        Segment::Close => Segment::Close,
    }).collect()
}

pub fn polygon(points: &[[f64; 2]]) -> Path {
    let lines = points.iter().enumerate().map(|(n, p)| if n == 0 { Segment::Move(*p) } else { Segment::Line(*p) });
    lines.chain([Segment::Close]).collect()
}

pub fn rectangle(w: f64, h: f64) -> Path {
    polygon(&[[0., 0.], [w, 0.], [w, h], [0., h]])
}

/// Goes around clockwise from the right.
pub fn ellipse(x: f64, y: f64, rx: f64, ry: f64) -> Path {
    let (a, b) = (rx * ROUND, ry * ROUND);
    alloc::vec![
        Segment::Move([x + rx, y]),
        Segment::Curve([[x + rx, y + b], [x + a, y + ry], [x, y + ry]]),
        Segment::Curve([[x - a, y + ry], [x - rx, y + b], [x - rx, y]]),
        Segment::Curve([[x - rx, y - b], [x - a, y - ry], [x, y - ry]]),
        Segment::Curve([[x + a, y - ry], [x + rx, y - b], [x + rx, y]]),
        Segment::Close,
    ]
}

/// A rectangle with its own radius at each corner, from the upper left one clockwise.
pub fn rounded(w: f64, h: f64, radius: [f64; 4]) -> Path {
    let [a, b, c, d] = radius.map(|r| r.clamp(0., w.min(h) / 2.));
    let k = 1. - ROUND;
    alloc::vec![
        Segment::Move([a, 0.]), Segment::Line([w - b, 0.]), Segment::Curve([[w - b * k, 0.], [w, b * k], [w, b]]),
        Segment::Line([w, h - c]), Segment::Curve([[w, h - c * k], [w - c * k, h], [w - c, h]]),
        Segment::Line([d, h]), Segment::Curve([[d * k, h], [0., h - d * k], [0., h - d]]),
        Segment::Line([0., a]), Segment::Curve([[0., a * k], [a * k, 0.], [a, 0.]]),
        Segment::Close,
    ]
}

/// Corners on an ellipse, the first one at the top.
fn regular(count: usize, w: f64, h: f64, inner: Option<f64>) -> Path {
    let all = if inner.is_some() { count * 2 } else { count };
    let points: Vec<[f64; 2]> = (0..all).map(|n| {
        let turn = TAU * n as f64 / all as f64;
        let far = if n % 2 == 1 { inner.unwrap_or(1.) } else { 1. };
        [w / 2. * (1. + libm::sin(turn) * far), h / 2. * (1. - libm::cos(turn) * far)]
    }).collect();
    polygon(&points)
}

/// Makes the corners fill the box, which an odd number of them does not do by itself.
fn filling(path: Path, w: f64, h: f64) -> Path {
    let Some([l, t, r, b]) = bounds(&path).filter(|b| b[2] > b[0] && b[3] > b[1]) else { return path };
    let (x, y) = (w / (r - l), h / (b - t));
    moved(&path, [x, 0., 0., y, -l * x, -t * y])
}

/// Left, top, right and bottom of all points.
pub fn bounds(path: &[Segment]) -> Option<[f64; 4]> {
    let mut edges: Option<[f64; 4]> = None;
    let mut add = |p: &[f64; 2]| {
        let e = edges.get_or_insert([p[0], p[1], p[0], p[1]]);
        *e = [e[0].min(p[0]), e[1].min(p[1]), e[2].max(p[0]), e[3].max(p[1])];
    };
    for segment in path {
        match segment {
            Segment::Move(p) | Segment::Line(p) => add(p),
            Segment::Curve(c) => c.iter().for_each(&mut add),
            Segment::Close => {}
        }
    }
    edges
}

/// An arrow to the right in a box of `l` by `t`. `both` has a second tip.
fn arrow(l: f64, t: f64, shaft: f64, head: f64, both: bool) -> Vec<[f64; 2]> {
    let (upper, lower) = (t / 2. * (1. - shaft), t / 2. * (1. + shaft));
    let mut points = alloc::vec![[l - head, upper], [l - head, 0.], [l, t / 2.], [l - head, t], [l - head, lower]];
    if both {
        points.extend([[head, lower], [head, t], [0., t / 2.], [head, 0.], [head, upper]]);
    } else {
        points.extend([[0., lower], [0., upper]]);
    }
    points
}

fn named(name: &str, values: &[(Rc<str>, i32)], w: f64, h: f64) -> Path {
    let short = w.min(h);
    // A value of the file as a part of one.
    let value = |key: &str, usual: i32| values.iter().find(|v| &*v.0 == key).map_or(usual, |v| v.1) as f64 / 100_000.;
    // Shapes with one value call it "adj", a few readers "adj1".
    let first = |usual: i32| value(if values.iter().any(|v| &*v.0 == "adj") { "adj" } else { "adj1" }, usual);
    match name {
        "roundRect" => rounded(w, h, [first(16_667).clamp(0., 0.5) * short; 4]),
        "flowChartTerminator" => rounded(w, h, [short / 2.; 4]),
        "round2SameRect" => {
            let (upper, lower) = (value("adj1", 16_667) * short, value("adj2", 0) * short);
            rounded(w, h, [upper, upper, lower, lower])
        }
        "snip1Rect" => {
            let cut = first(16_667).clamp(0., 0.5) * short;
            polygon(&[[0., 0.], [w - cut, 0.], [w, cut], [w, h], [0., h]])
        }
        "ellipse" => ellipse(w / 2., h / 2., w / 2., h / 2.),
        "donut" => {
            let ring = (first(25_000).clamp(0., 0.5) * short).min(short / 2.);
            let mut path = ellipse(w / 2., h / 2., w / 2., h / 2.);
            // The hole goes the other way round.
            path.extend(moved(&ellipse(0., 0., w / 2. - ring, h / 2. - ring), [-1., 0., 0., 1., w / 2., h / 2.]));
            path
        }
        "triangle" => polygon(&[[w * first(50_000).clamp(0., 1.), 0.], [w, h], [0., h]]),
        "rtTriangle" => polygon(&[[0., 0.], [w, h], [0., h]]),
        "diamond" => polygon(&[[w / 2., 0.], [w, h / 2.], [w / 2., h], [0., h / 2.]]),
        "parallelogram" => {
            let lean = (first(25_000) * short).clamp(0., w);
            polygon(&[[lean, 0.], [w, 0.], [w - lean, h], [0., h]])
        }
        "trapezoid" => {
            let lean = (first(25_000) * short).clamp(0., w / 2.);
            polygon(&[[lean, 0.], [w - lean, 0.], [w, h], [0., h]])
        }
        "homePlate" => {
            let tip = (first(50_000) * short).clamp(0., w);
            polygon(&[[0., 0.], [w - tip, 0.], [w, h / 2.], [w - tip, h], [0., h]])
        }
        "chevron" => {
            let tip = (first(50_000) * short).clamp(0., w);
            polygon(&[[0., 0.], [w - tip, 0.], [w, h / 2.], [w - tip, h], [0., h], [tip, h / 2.]])
        }
        "hexagon" => {
            let tip = (first(25_000) * short).clamp(0., w / 2.);
            polygon(&[[tip, 0.], [w - tip, 0.], [w, h / 2.], [w - tip, h], [tip, h], [0., h / 2.]])
        }
        "octagon" => {
            let cut = first(29_289).clamp(0., 0.5) * short;
            polygon(&[[cut, 0.], [w - cut, 0.], [w, cut], [w, h - cut], [w - cut, h], [cut, h], [0., h - cut], [0., cut]])
        }
        "pentagon" => filling(regular(5, w, h, None), w, h),
        "star4" => regular(4, w, h, Some(first(12_500).clamp(0., 0.5) * 2.)),
        "star5" => filling(regular(5, w, h, Some(first(19_098).clamp(0., 0.5) * 2.)), w, h),
        "star6" => filling(regular(6, w, h, Some(first(28_868).clamp(0., 0.5) * 2.)), w, h),
        "star8" => regular(8, w, h, Some(first(37_500).clamp(0., 0.5) * 2.)),
        "plus" => {
            let cut = first(25_000).clamp(0., 0.5) * short;
            polygon(&[
                [cut, 0.], [w - cut, 0.], [w - cut, cut], [w, cut], [w, h - cut], [w - cut, h - cut],
                [w - cut, h], [cut, h], [cut, h - cut], [0., h - cut], [0., cut], [cut, cut],
            ])
        }
        "rightArrow" | "leftArrow" | "upArrow" | "downArrow" | "leftRightArrow" | "upDownArrow" => {
            let upright = matches!(name, "upArrow" | "downArrow" | "upDownArrow");
            let both = matches!(name, "leftRightArrow" | "upDownArrow");
            let (l, t) = if upright { (h, w) } else { (w, h) };
            let head = (value("adj2", 50_000) * short).clamp(0., if both { l / 2. } else { l });
            let points: Vec<[f64; 2]> = arrow(l, t, value("adj1", 50_000).clamp(0., 1.), head, both).into_iter().map(|[x, y]| match name {
                "leftArrow" => [l - x, y],
                "upArrow" | "upDownArrow" => [y, l - x],
                "downArrow" => [y, x],
                _ => [x, y],
            }).collect();
            polygon(&points)
        }
        "heart" => alloc::vec![
            Segment::Move([w / 2., h * 0.28]),
            Segment::Curve([[w * 0.62, -h * 0.09], [w * 1.05, -h * 0.05], [w, h * 0.36]]),
            Segment::Curve([[w * 0.96, h * 0.62], [w * 0.68, h * 0.8], [w / 2., h]]),
            Segment::Curve([[w * 0.32, h * 0.8], [w * 0.04, h * 0.62], [0., h * 0.36]]),
            Segment::Curve([[-w * 0.05, -h * 0.05], [w * 0.38, -h * 0.09], [w / 2., h * 0.28]]),
            Segment::Close,
        ],
        "cloud" => cloud(w, h),
        "wedgeRectCallout" | "wedgeRoundRectCallout" | "wedgeEllipseCallout" => {
            let tip = [w / 2. + value("adj1", -20_833) * w, h / 2. + value("adj2", 62_500) * h];
            match name {
                "wedgeRectCallout" => bubble(tip, w, h, 0.),
                "wedgeRoundRectCallout" => bubble(tip, w, h, value("adj3", 16_667).clamp(0., 0.5) * short),
                _ => round_bubble(tip, w, h),
            }
        }
        "line" | "straightConnector1" => alloc::vec![Segment::Move([0., 0.]), Segment::Line([w, h])],
        "bentConnector3" => {
            let x = w * value("adj1", 50_000);
            alloc::vec![Segment::Move([0., 0.]), Segment::Line([x, 0.]), Segment::Line([x, h]), Segment::Line([w, h])]
        }
        "curvedConnector3" => {
            let x = w * value("adj1", 50_000);
            alloc::vec![
                Segment::Move([0., 0.]),
                Segment::Curve([[x / 2., 0.], [x, h / 4.], [x, h / 2.]]),
                Segment::Curve([[x, h * 0.75], [(x + w) / 2., h], [w, h]]),
            ]
        }
        _ => rectangle(w, h),
    }
}

/// A box whose edge goes out to the one who speaks.
fn bubble(tip: [f64; 2], w: f64, h: f64, radius: f64) -> Path {
    let (dx, dy) = (tip[0] / w.max(1e-6) - 0.5, tip[1] / h.max(1e-6) - 0.5);
    let mut path = rounded(w, h, [radius; 4]);
    if dx.abs().max(dy.abs()) <= 0.5 {
        return path;
    }
    // The side that the tip is on, and the two places there, clockwise.
    let near = |d: f64| if d < 0. { (1. / 6., 5. / 12.) } else { (7. / 12., 5. / 6.) };
    let (line, from, to) = if dy.abs() >= dx.abs() {
        let (a, b) = near(dx);
        if dy < 0. { (1, [w * a, 0.], [w * b, 0.]) } else { (5, [w * b, h], [w * a, h]) }
    } else {
        let (a, b) = near(dy);
        if dx > 0. { (3, [w, h * a], [w, h * b]) } else { (7, [0., h * b], [0., h * a]) }
    };
    path.splice(line..line, [Segment::Line(from), Segment::Line(tip), Segment::Line(to)]);
    path
}

/// The same with an ellipse.
fn round_bubble(tip: [f64; 2], w: f64, h: f64) -> Path {
    let (x, y) = ((tip[0] - w / 2.) / (w / 2.).max(1e-6), (tip[1] - h / 2.) / (h / 2.).max(1e-6));
    if x * x + y * y <= 1. {
        return ellipse(w / 2., h / 2., w / 2., h / 2.);
    }
    const GAP: f64 = 0.19;
    const PARTS: usize = 6;
    let (start, step) = (libm::atan2(y, x) + GAP, (TAU - 2. * GAP) / PARTS as f64);
    let at = |turn: f64| [w / 2. * (1. + libm::cos(turn)), h / 2. * (1. + libm::sin(turn))];
    let along = |turn: f64, by: f64| [at(turn)[0] - w / 2. * libm::sin(turn) * by, at(turn)[1] + h / 2. * libm::cos(turn) * by];
    let reach = 4. / 3. * libm::tan(step / 4.);
    let mut path = alloc::vec![Segment::Move(tip), Segment::Line(at(start))];
    for n in 0..PARTS {
        let (a, b) = (start + step * n as f64, start + step * (n + 1) as f64);
        path.push(Segment::Curve([along(a, reach), along(b, -reach), at(b)]));
    }
    path.push(Segment::Close);
    path
}

/// Arcs side by side around an ellipse.
fn cloud(w: f64, h: f64) -> Path {
    const BOWS: usize = 9;
    let at = |n: usize| {
        let turn = TAU * n as f64 / BOWS as f64 - PI / 2.;
        [0.5 + 0.38 * libm::cos(turn), 0.5 + 0.36 * libm::sin(turn)]
    };
    let mut path = alloc::vec![Segment::Move(at(0))];
    for n in 0..BOWS {
        let (a, b) = (at(n), at(n + 1));
        let away = |p: [f64; 2]| [p[0] + (p[0] - 0.5) * 0.62, p[1] + (p[1] - 0.5) * 0.62];
        path.push(Segment::Curve([away(a), away(b), b]));
    }
    path.push(Segment::Close);
    filling(path, w, h)
}
