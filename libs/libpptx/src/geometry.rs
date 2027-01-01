// SPDX-License-Identifier: MIT
//! DrawingML free outlines. Each path has its own coordinate system.
use alloc::{rc::Rc, string::ToString, vec::Vec};
use libopc::{
    xml::{Reader, Tag, Writer},
    Error,
};
use libpdfwrite::Segment;
use libslides::{Outline, Piece, Place};

const MAX_PATHS: usize = 1024;
const MAX_COMMANDS: usize = 65536;
const LIMIT: i64 = 27273042316900;

pub fn read(r: &mut Reader, place: Option<&Place>) -> Result<Outline, Error> {
    let mut pieces = Vec::new();
    let mut remaining = MAX_COMMANDS;
    let mut paths = MAX_PATHS;
    r.children::<Error>(|r, t| {
        if t.key() == ("a", "pathLst") {
            r.children::<Error>(|r, t| {
                if t.key() == ("a", "path") {
                    paths = paths.checked_sub(1).ok_or(Error::TooLarge)?;
                    if let Some(piece) = piece(r, &t, place, &mut remaining)? {
                        pieces.push(piece);
                    }
                }
                Ok(())
            })?;
        }
        Ok(())
    })?;
    Ok(if pieces.is_empty() { Outline::default() } else { Outline::Free(Rc::new(pieces)) })
}

fn coordinate(v: &str, (w, h): (f64, f64)) -> Option<f64> {
    Some(match v {
        "l" | "t" => 0.,
        "r" | "w" => w,
        "b" | "h" => h,
        "hc" | "wd2" => w / 2.,
        "vc" | "hd2" => h / 2.,
        _ => v.parse::<i64>().ok()?.clamp(-LIMIT, LIMIT) as f64,
    })
}

fn piece(r: &mut Reader, t: &Tag, place: Option<&Place>, remaining: &mut usize) -> Result<Option<Piece>, Error> {
    let dim =
        |k, fallback: i64| t.attr("", k).and_then(|v| v.parse::<i64>().ok()).unwrap_or(fallback).clamp(1, LIMIT) as f64;
    let size = (dim("w", place.map_or(1, |p| p.area.w)), dim("h", place.map_or(1, |p| p.area.h)));
    let mut piece = Piece {
        size,
        path: Vec::new(),
        fill: t.attr("", "fill") != Some("none"),
        stroke: !matches!(t.attr("", "stroke"), Some("false" | "0")),
    };
    let mut start = [0.; 2];
    let mut current = start;
    let mut valid = true;
    r.children::<Error>(|r, command| {
        *remaining = remaining.checked_sub(1).ok_or(Error::TooLarge)?;
        let mut points = [[0.; 2]; 3];
        let mut count = 0;
        r.children::<Error>(|_, pt| {
            if pt.key() != ("a", "pt") {
                return Ok(());
            }
            let coord = |k| pt.attr("", k).and_then(|v| coordinate(v, size));
            match (points.get_mut(count), coord("x"), coord("y")) {
                (Some(p), Some(x), Some(y)) => {
                    *p = [x, y];
                    count += 1;
                }
                _ => valid = false,
            }
            Ok(())
        })?;
        if piece.path.is_empty() && command.key() != ("a", "moveTo") {
            valid = false;
        }
        let segment = match (command.key(), count) {
            (("a", "moveTo"), 1) => {
                start = points[0];
                Segment::Move(start)
            }
            (("a", "lnTo"), 1) => Segment::Line(points[0]),
            (("a", "cubicBezTo"), 3) => Segment::Curve(points),
            (("a", "quadBezTo"), 2) => {
                // A quadratic Bézier becomes an exact cubic by degree elevation.
                let [q, end, _] = points;
                let towards = |p: [f64; 2]| [(p[0] + 2. * q[0]) / 3., (p[1] + 2. * q[1]) / 3.];
                Segment::Curve([towards(current), towards(end), end])
            }
            (("a", "close"), 0) => Segment::Close,
            // Omitting one arc or guide would connect unrelated endpoints.
            _ => {
                valid = false;
                return Ok(());
            }
        };
        current = match segment {
            Segment::Move(p) | Segment::Line(p) => p,
            Segment::Curve(c) => c[2],
            Segment::Close => start,
        };
        piece.path.push(segment);
        Ok(())
    })?;
    Ok((valid && !piece.path.is_empty()).then_some(piece))
}

fn integer(n: f64) -> i64 {
    ((n + if n < 0. { -0.5 } else { 0.5 }) as i64).clamp(-LIMIT, LIMIT)
}

pub fn valid(pieces: &[Piece]) -> bool {
    !pieces.is_empty() && pieces.iter().all(|p| matches!(p.path.first(), Some(Segment::Move(_))))
}

pub fn write(w: &mut Writer, pieces: &[Piece]) {
    w.start("a:custGeom");
    w.empty("a:avLst", &[]);
    w.empty("a:gdLst", &[]);
    w.empty("a:ahLst", &[]);
    w.empty("a:cxnLst", &[]);
    w.empty("a:rect", &[("l", "l"), ("t", "t"), ("r", "r"), ("b", "b")]);
    w.start("a:pathLst");
    for piece in pieces {
        w.start("a:path");
        let (width, height) = piece.size;
        // Preserve fractional coordinates on paths whose units are points or fractions.
        let fractional = |p: &[f64; 2]| p.iter().any(|&v| v != integer(v) as f64);
        let small_fractional = width.max(height) < 10000.
            && (fractional(&[width, height])
                || piece.path.iter().any(|s| match s {
                    Segment::Move(p) | Segment::Line(p) => fractional(p),
                    Segment::Curve(c) => c.iter().any(fractional),
                    Segment::Close => false,
                }));
        let scale = if small_fractional { 100000. } else { 1. };
        w.attr("w", &integer(width * scale).max(1).to_string());
        w.attr("h", &integer(height * scale).max(1).to_string());
        if !piece.fill {
            w.attr("fill", "none");
        }
        if !piece.stroke {
            w.attr("stroke", "0");
        }
        for segment in &piece.path {
            let (tag, points): (&str, &[[f64; 2]]) = match segment {
                Segment::Move(p) => ("a:moveTo", core::slice::from_ref(p)),
                Segment::Line(p) => ("a:lnTo", core::slice::from_ref(p)),
                Segment::Curve(c) => ("a:cubicBezTo", c),
                Segment::Close => ("a:close", &[]),
            };
            w.start(tag);
            for &[x, y] in points {
                w.empty("a:pt", &[("x", &integer(x * scale).to_string()), ("y", &integer(y * scale).to_string())]);
            }
            w.end();
        }
        w.end();
    }
    w.end();
    w.end();
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parse(bytes: &[u8]) -> Outline {
        let mut r = Reader::new(core::str::from_utf8(bytes).unwrap(), crate::package::NAMES);
        r.root().unwrap();
        assert_eq!(r.root().unwrap().key(), ("a", "custGeom"));
        read(&mut r, None).unwrap()
    }
    #[test]
    fn quadratic_cubic_and_independent_styles() {
        let mut w = crate::package::root("p:spPr");
        w.raw(
            r#"<a:custGeom><a:pathLst>
          <a:path w="12000" h="12000" stroke="0"><a:moveTo><a:pt x="0" y="0"/></a:moveTo>
            <a:quadBezTo><a:pt x="hc" y="b"/><a:pt x="r" y="0"/></a:quadBezTo><a:close/></a:path>
          <a:path w="24000" h="12000" fill="none"><a:moveTo><a:pt x="-50" y="100"/></a:moveTo>
            <a:lnTo><a:pt x="r" y="b"/></a:lnTo></a:path>
          </a:pathLst></a:custGeom>"#,
        );
        let outline = parse(&w.finish());
        let Outline::Free(pieces) = &outline else { panic!() };
        assert_eq!(pieces.len(), 2);
        assert!(pieces[0].fill && !pieces[0].stroke && pieces[1].stroke && !pieces[1].fill);
        assert_eq!(pieces[0].path[1], Segment::Curve([[4000., 8000.], [8000., 8000.], [12000., 0.]]));
        let mut w = crate::package::root("p:spPr");
        write(&mut w, pieces);
        assert_eq!(parse(&w.finish()), outline);
    }
}
