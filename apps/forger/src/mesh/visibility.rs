//! Keep one contiguous draw per pass. Deep cave surfaces are ordered by
//! height so each frame can cheaply skip the invisible prefix of a VBO.
use super::{Vec, FLOATS_PER_VERTEX};
use crate::world::SEA_LEVEL;

#[derive(Default)]
pub struct Ranges(Vec<Batch>);

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Terrain,
    Grass,
    Sprays,
    Tips,
    /// Crowns of trees far away, and in one piece for those at the horizon.
    Crowns,
    Hulls,
    Glass,
    Water,
}

struct Batch {
    min: [f32; 3],
    max: [f32; 3],
    first: u32,
    end: u32,
    kind: Kind,
    basin: Option<f32>,
}

/// Whether a box can be in the picture. For each clip plane, test the corner
/// farthest into its positive half-space. Reject only if every corner lies
/// outside the same plane.
pub fn in_view(m: &[f32; 16], min: [f32; 3], max: [f32; 3]) -> bool {
    for row in 0..3 {
        for sign in [-1.0, 1.0] {
            let mut d = m[15] + sign * m[12 + row];
            for i in 0..3 {
                let k = m[i * 4 + 3] + sign * m[i * 4 + row];
                d += k * if k > 0.0 { max[i] } else { min[i] };
            }
            if d < -0.001 {
                return false;
            }
        }
    }
    true
}

impl Batch {
    fn visible(&self, m: &[f32; 16], rise: f32) -> bool {
        let (mut min, mut max) = (self.min, self.max);
        if self.kind == Kind::Water && self.basin.is_none() {
            // The flood plain moves only part of the way.
            min[1] += rise.min(0.0);
            max[1] += rise.max(0.0);
        }
        in_view(m, min, max)
    }
}

impl Ranges {
    pub fn append(&mut self, out: &mut Vec<f32>, src: &mut Vec<f32>, kind: Kind) {
        if src.is_empty() {
            return;
        }
        let mut first = (out.len() / FLOATS_PER_VERTEX) as u32;
        // VS_WATER uses 2 for a fixed basin. The river and its flood
        // plain belong together even where the bank slopes.
        let basin_at = |v: &[f32]| (kind == Kind::Water && v[4] > 1.0).then_some(v[1]);
        let mut vertices = src.chunks_exact(FLOATS_PER_VERTEX).peekable();
        while let Some(v) = vertices.next() {
            let basin = basin_at(v);
            let mut min = [v[0], v[1], v[2]];
            let mut max = min;
            let mut end = first + 1;
            while let Some(v) = vertices.next_if(|v| basin_at(v) == basin) {
                for i in 0..3 {
                    min[i] = min[i].min(v[i]);
                    max[i] = max[i].max(v[i]);
                }
                end += 1;
            }
            self.0.push(Batch { min, max, first, end, kind, basin });
            first = end;
        }
        out.append(src);
    }

    /// Everything of a kind, as first and number.
    pub fn all(&self, kind: Kind) -> (u32, u32) {
        let mut own = self.0.iter().filter(|b| b.kind == kind);
        let Some(first) = own.next() else { return (0, 0) };
        (first.first, own.last().unwrap_or(first).end - first.first)
    }

    /// Highest visible surface that can reflect land from this viewpoint.
    pub fn water_level(&self, m: &[f32; 16], rise: f32, eye_y: f32) -> Option<f32> {
        self.0.iter().filter(|b| b.kind == Kind::Water).filter_map(|b| {
            let level = b.basin.unwrap_or((SEA_LEVEL + 1) as f32 + rise);
            (eye_y > level + 0.1 && b.visible(m, rise)).then_some(level)
        }).reduce(f32::max)
    }

    /// Return the smallest single range covering all visible batches.
    /// Grass trails the opaque terrain and water is always drawn separately.
    pub fn draw(&self, m: &[f32; 16], pass: Kind, detail: bool, rise: f32) -> (u32, u32) {
        let mut first = None;
        let mut end = 0;
        for batch in &self.0 {
            let own = match batch.kind {
                Kind::Grass if detail => Kind::Terrain,
                Kind::Tips if detail => Kind::Sprays,
                kind => kind,
            };
            if own != pass {
                continue;
            }
            if batch.visible(m, rise) {
                first.get_or_insert(batch.first);
                end = batch.end;
            }
        }
        let first = first.unwrap_or(0);
        (first, end - first)
    }
}
