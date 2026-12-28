//! Keep one contiguous draw per pass. Deep cave surfaces are ordered by
//! height so each frame can cheaply skip the invisible prefix of a VBO.
use super::{Vec, FLOATS_PER_VERTEX};

#[derive(Default)]
pub struct Ranges(Vec<Batch>);

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Terrain,
    Grass,
    Glass,
    Water,
}

struct Batch {
    min: [f32; 3],
    max: [f32; 3],
    first: u32,
    end: u32,
    kind: Kind,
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

impl Ranges {
    pub(super) fn append(&mut self, out: &mut Vec<f32>, src: &mut Vec<f32>, kind: Kind) {
        if src.is_empty() {
            return;
        }
        let mut min = [f32::MAX; 3];
        let mut max = [f32::MIN; 3];
        for v in src.chunks_exact(FLOATS_PER_VERTEX) {
            for i in 0..3 {
                min[i] = min[i].min(v[i]);
                max[i] = max[i].max(v[i]);
            }
        }
        let first = (out.len() / FLOATS_PER_VERTEX) as u32;
        out.append(src);
        let end = (out.len() / FLOATS_PER_VERTEX) as u32;
        self.0.push(Batch {
            min,
            max,
            first,
            end,
            kind,
        });
    }

    /// Everything of a kind, as first and number.
    pub fn all(&self, kind: Kind) -> (u32, u32) {
        let mut own = self.0.iter().filter(|b| b.kind == kind);
        let Some(first) = own.next() else { return (0, 0) };
        (first.first, own.last().unwrap_or(first).end - first.first)
    }

    /// How high the water in view stands.
    pub fn water_level(&self, m: &[f32; 16]) -> Option<f32> {
        self.0.iter().filter(|b| b.kind == Kind::Water && in_view(m, b.min, b.max)).map(|b| b.max[1]).reduce(f32::max)
    }

    /// Return the smallest single range covering all visible batches.
    /// Grass trails the opaque terrain and water is always drawn separately.
    pub fn draw(&self, m: &[f32; 16], pass: Kind, grass: bool) -> (u32, u32) {
        let mut first = None;
        let mut end = 0;
        for batch in &self.0 {
            let own = if batch.kind == Kind::Grass { Kind::Terrain } else { batch.kind };
            if own != pass || (batch.kind == Kind::Grass && !grass) {
                continue;
            }
            if in_view(m, batch.min, batch.max) {
                first.get_or_insert(batch.first);
                end = batch.end;
            }
        }
        let first = first.unwrap_or(0);
        (first, end - first)
    }
}
