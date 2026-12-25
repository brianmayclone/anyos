//! Basic shapes, https://www.w3.org/TR/css-shapes-1/#basic-shape-functions
use alloc::{format, string::String, sync::Arc, vec::Vec};

use super::{ClipLength, ClipPathVal};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeRadius {
    Length(ClipLength),
    ClosestSide,
    FarthestSide,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BasicShape {
    Circle { radius: ShapeRadius, at: [ClipLength; 2] },
    Ellipse { radii: [ShapeRadius; 2], at: [ClipLength; 2] },
    Polygon { even_odd: bool, points: Arc<[[ClipLength; 2]]> },
}

/// A shape in pixels from the corner of its reference box.
#[derive(Clone, Debug, PartialEq)]
pub enum Outline {
    Ellipse { center: [f32; 2], radii: [f32; 2] },
    Polygon { even_odd: bool, points: Vec<[f32; 2]> },
}

impl ShapeRadius {
    /// `center` lies within `size` on one axis, `basis` is what 100% means.
    fn resolve(self, center: i32, size: i32, basis: i32) -> i32 {
        let (near, far) = (center.abs().min((size - center).abs()), center.abs().max((size - center).abs()));
        match self {
            Self::Length(length) => length.resolve(basis).max(0),
            Self::ClosestSide => near,
            Self::FarthestSide => far,
        }
    }

    fn text(self) -> String {
        match self {
            Self::Length(length) => length_text(length),
            Self::ClosestSide => "closest-side".into(),
            Self::FarthestSide => "farthest-side".into(),
        }
    }
}

impl ClipPathVal {
    pub(crate) fn text(&self) -> String {
        match self {
            Self::None => "none".into(),
            Self::Shape(shape) => shape.text(),
            Self::Inset { edges, radius } => {
                let mut edges: Vec<_> = edges.iter().map(|&edge| length_text(edge)).collect();
                // The fewest values that say the same.
                if edges[3] == edges[1] {
                    edges.pop();
                    if edges[2] == edges[0] {
                        edges.pop();
                        if edges[1] == edges[0] {
                            edges.pop();
                        }
                    }
                }
                let round = if *radius == ClipLength::Px(0) { String::new() } else { format!(" round {}", length_text(*radius)) };
                format!("inset({}{round})", edges.join(" "))
            }
        }
    }
}

impl BasicShape {
    pub(crate) fn outline(&self, width: i32, height: i32) -> Outline {
        let place = |[x, y]: [ClipLength; 2]| [x.resolve(width), y.resolve(height)];
        match self {
            Self::Circle { radius, at } => {
                let [x, y] = place(*at);
                let (w, h) = (i64::from(width), i64::from(height));
                let basis = ((w * w + h * h) / 2).isqrt() as i32;
                let (across, down) = (radius.resolve(x, width, basis), radius.resolve(y, height, basis));
                let radius = if *radius == ShapeRadius::FarthestSide { across.max(down) } else { across.min(down) };
                Outline::Ellipse { center: [x as f32, y as f32], radii: [radius as f32; 2] }
            }
            Self::Ellipse { radii, at } => {
                let [x, y] = place(*at);
                let radii = [radii[0].resolve(x, width, width) as f32, radii[1].resolve(y, height, height) as f32];
                Outline::Ellipse { center: [x as f32, y as f32], radii }
            }
            Self::Polygon { even_odd, points } => Outline::Polygon {
                even_odd: *even_odd,
                points: points.iter().map(|&point| place(point).map(|value| value as f32)).collect(),
            },
        }
    }

    pub(crate) fn text(&self) -> String {
        let pair = |[x, y]: [ClipLength; 2]| format!("{} {}", length_text(x), length_text(y));
        match self {
            Self::Circle { radius: ShapeRadius::ClosestSide, at } => format!("circle(at {})", pair(*at)),
            Self::Circle { radius, at } => format!("circle({} at {})", radius.text(), pair(*at)),
            Self::Ellipse { radii, at } => format!("ellipse({} {} at {})", radii[0].text(), radii[1].text(), pair(*at)),
            Self::Polygon { even_odd, points } => {
                let points: Vec<_> = points.iter().map(|&point| pair(point)).collect();
                format!("polygon({}{})", if *even_odd { "evenodd, " } else { "" }, points.join(", "))
            }
        }
    }
}

pub(crate) fn length_text(length: ClipLength) -> String {
    let percent = |value: i32| {
        let text = format!("{}.{:02}", value.abs() / 100, value.abs() % 100);
        format!("{}{}%", if value < 0 { "-" } else { "" }, text.trim_end_matches('0').trim_end_matches('.'))
    };
    match length {
        ClipLength::Px(px) => format!("{px}px"),
        ClipLength::Percent(value) => percent(value),
        ClipLength::Sum(px, value) => format!("calc({} {} {}px)", percent(value), if px < 0 { '-' } else { '+' }, px.abs()),
    }
}

impl Outline {
    /// The smallest rectangle of whole pixels around it.
    pub(crate) fn bounds(&self) -> (i32, i32, i32, i32) {
        let ([mut left, mut top], [mut right, mut bottom]) = match self {
            Self::Ellipse { center: [x, y], radii: [rx, ry] } => ([x - rx, y - ry], [x + rx, y + ry]),
            Self::Polygon { points, .. } => {
                let Some(&first) = points.first() else { return (0, 0, 0, 0) };
                (first, first)
            }
        };
        if let Self::Polygon { points, .. } = self {
            for [x, y] in points {
                (left, right, top, bottom) = (left.min(*x), right.max(*x), top.min(*y), bottom.max(*y));
            }
        }
        // Everything is made of whole pixels or halves of them.
        let (x, y) = (left as i32 - (left < 0.0) as i32, top as i32 - (top < 0.0) as i32);
        (x, y, right as i32 + (right > 0.0) as i32 - x, bottom as i32 + (bottom > 0.0) as i32 - y)
    }

    pub(crate) fn contains(&self, x: f32, y: f32) -> bool {
        match self {
            Self::Ellipse { center, radii } => {
                let (dx, dy) = (x - center[0], y - center[1]);
                let (a, b) = (radii[0] * radii[0], radii[1] * radii[1]);
                dx * dx * b + dy * dy * a < a * b
            }
            Self::Polygon { even_odd, points } => {
                let mut winding = 0;
                for (at, &[x1, y1]) in points.iter().enumerate() {
                    let [x0, y0] = points[if at == 0 { points.len() - 1 } else { at - 1 }];
                    if (y0 <= y) != (y1 <= y) && x < x0 + (y - y0) * (x1 - x0) / (y1 - y0) {
                        winding += if y0 <= y { 1 } else { -1 };
                    }
                }
                if *even_odd { winding % 2 != 0 } else { winding != 0 }
            }
        }
    }

    /// How much of the pixel at these coordinates is inside, in sixteenths.
    pub(crate) fn coverage(&self, x: f32, y: f32) -> u32 {
        const AT: [f32; 4] = [0.125, 0.375, 0.625, 0.875];
        AT.iter().map(|dy| AT.iter().filter(|&dx| self.contains(x + dx, y + dy)).count() as u32).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_find_their_place_in_the_box() {
        let half = ClipLength::Percent(5000);
        let circle = BasicShape::Circle { radius: ShapeRadius::ClosestSide, at: [half, half] };
        let outline = circle.outline(100, 40);
        assert_eq!(outline, Outline::Ellipse { center: [50.0, 20.0], radii: [20.0; 2] });
        assert_eq!([(50.0, 1.0), (31.0, 20.0), (31.0, 2.0)].map(|(x, y)| outline.contains(x, y)), [true, true, false]);
        assert_eq!((outline.coverage(50.0, 20.0), outline.coverage(0.0, 0.0)), (16, 0));
        let px = |x, y| [ClipLength::Px(x), ClipLength::Px(y)];
        let star = |even_odd| BasicShape::Polygon {
            even_odd, points: [px(50, 0), px(80, 100), px(0, 38), px(100, 38), px(20, 100)].into(),
        }.outline(100, 100);
        assert!(star(false).contains(50.0, 50.0) && !star(true).contains(50.0, 50.0));
        assert!(star(true).contains(50.0, 20.0) && !star(false).contains(5.0, 90.0));
        assert_eq!(star(false).bounds(), (0, 0, 101, 101));
    }
}
