//! Patterns: a small drawing that repeats like tiles.
use crate::draw::{around, at, inverse, join, matrix, Artist, Look};
use crate::object::Value;
use crate::{rect, Command, Path, Segment};

/// Tiles for one shape.
const TILES: i64 = 4096;
/// Commands and parts of paths that all tiles of one shape may have.
const COMMANDS: usize = 400_000;

impl<'a> Artist<'a> {
    pub fn tiles(&mut self, look: &Look<'a>, pattern: &'a Value, path: &Path, even_odd: bool) {
        let file = self.file;
        let own = matrix(file, file.entry(pattern, "Matrix"));
        let (Some(back), Some(within)) = (inverse(look.ctm), inverse(own)) else { return };
        let (Some(bounds), Some((code, None))) = (rect(file, file.entry(pattern, "BBox")), file.unpack(pattern)) else { return };
        let step = |key: &str, other: f64| file.entry(pattern, key).number().map(f64::abs).filter(|s| *s > 1e-3).unwrap_or(other);
        let (dx, dy) = (step("XStep", bounds[2] - bounds[0]), step("YStep", bounds[3] - bounds[1]));
        // Where the shape lies among the tiles.
        let to_tiles = join(look.ctm, within);
        let mut area = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        let mut widen = |p: [f64; 2]| {
            let p = at(to_tiles, p);
            area = [area[0].min(p[0]), area[1].min(p[1]), area[2].max(p[0]), area[3].max(p[1])];
        };
        for s in path {
            match s {
                Segment::Move(p) | Segment::Line(p) => widen(*p),
                Segment::Curve(all) => all.iter().for_each(|p| widen(*p)),
                Segment::Close => {}
            }
        }
        let down = |v: f64| v as i64 - (v < 0.) as i64;
        let (x0, x1) = (down((area[0] - bounds[2]) / dx), down((area[2] - bounds[0]) / dx));
        let (y0, y1) = (down((area[1] - bounds[3]) / dy), down((area[3] - bounds[1]) / dy));
        if self.steps < 1000 || x1 < x0 || y1 < y0 {
            return;
        }
        // Drawn once, then repeated.
        let before = core::mem::take(&mut self.out);
        let reading = core::mem::replace(&mut self.reading, false);
        self.out.push(Command::FillColour(look.ink));
        self.out.push(Command::StrokeColour(look.ink));
        self.perform(&code, file.entry(pattern, "Resources"), 12);
        let tile = core::mem::replace(&mut self.out, before);
        self.reading = reading;
        let count = (x1 - x0).saturating_add(1).saturating_mul((y1 - y0).saturating_add(1));
        let all = weight(&tile).saturating_mul(count.min(TILES + 1) as usize);
        if count > TILES || all > COMMANDS.min(self.parts) {
            // Too fine to be seen, or too much: one even tone instead.
            self.drawing.lacks.insert(if count > TILES { crate::Lack::Gradient } else { crate::Lack::Limit });
            let ink = tile.iter().rev().find_map(|c| if let Command::FillColour(c) = c { Some(*c) } else { None }).unwrap_or(look.ink);
            self.out.extend([Command::Save, Command::FillColour(ink.map(|v| (v + 1.) / 2.)), Command::Fill { path: path.clone(), even_odd }, Command::Restore]);
            return;
        }
        self.parts -= all;
        self.out.extend([Command::Save, Command::Clip { path: path.clone(), even_odd }, Command::Transform(join(own, back))]);
        for y in y0..=y1 {
            for x in x0..=x1 {
                self.out.push(Command::Save);
                self.out.push(Command::Transform([1., 0., 0., 1., x as f64 * dx, y as f64 * dy]));
                self.out.push(Command::Clip { path: around(bounds), even_odd: false });
                self.out.extend(tile.iter().cloned());
                self.out.push(Command::Restore);
            }
        }
        self.out.push(Command::Restore);
    }
}

/// How much memory commands take, about in parts of paths. Pictures are shared.
fn weight(all: &[Command]) -> usize {
    all.iter().map(|c| 2 + match c {
        Command::Fill { path, .. } | Command::FillStroke { path, .. } | Command::Clip { path, .. } | Command::Stroke(path) => path.len(),
        Command::Mask(Some(mask)) => weight(&mask.commands),
        Command::Linear { colours, .. } | Command::Radial { colours, .. } => colours.len(),
        _ => 0,
    }).fold(0, usize::saturating_add)
}
