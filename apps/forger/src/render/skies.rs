//! Light of the sky below ground, for everything that moves there.

use alloc::collections::BTreeMap;

use crate::math::{floor, V3};
use crate::mesh::shelter::GLOWS;
use crate::mesh::skylight::Sky;
use crate::mesh::FLOATS_PER_VERTEX;

const LIGHT: usize = 5;
/// Corners whose light is remembered, a power of two.
const KNOWN: usize = 256;

/// Where the light of a corner is remembered.
fn place(at: V3) -> usize {
    let mixed = at.iter().fold(0u32, |sum, v| (sum ^ v.to_bits()).wrapping_mul(0x9E37_79B1).rotate_left(13));
    (mixed >> 7) as usize % KNOWN
}

/// Chunks with places darker than open land.
#[derive(Default)]
pub struct Skies {
    chunks: BTreeMap<(i32, i32), Sky>,
}

impl Skies {
    pub fn take(&mut self, key: (i32, i32), sky: Option<Sky>) {
        match sky {
            Some(sky) => drop(self.chunks.insert(key, sky)),
            None => drop(self.chunks.remove(&key)),
        }
    }

    /// Share of the light of the sky at a place in the air.
    pub fn at(&self, p: V3) -> f32 {
        self.chunks.get(&(floor(p[0]).div_euclid(16), floor(p[2]).div_euclid(16))).map_or(1.0, |sky| sky.at(p, [0.0; 3]))
    }

    pub fn cover(&self, vertices: &mut [f32]) {
        if self.chunks.is_empty() {
            return;
        }
        // Points beside each other are mostly in the same chunk.
        let mut last = ((i32::MAX, 0), None);
        // A corner belongs to up to six triangles that follow closely.
        let mut known = [([f32::NAN; 3], 0.0f32); KNOWN];
        for v in vertices.chunks_exact_mut(FLOATS_PER_VERTEX) {
            if v[LIGHT] >= GLOWS {
                continue;
            }
            let at = [v[0], v[1], v[2]];
            let slot = &mut known[place(at)];
            if slot.0 == at {
                v[LIGHT] *= slot.1;
                continue;
            }
            let key = (floor(v[0]).div_euclid(16), floor(v[2]).div_euclid(16));
            if last.0 != key {
                last = (key, self.chunks.get(&key));
            }
            let share = last.1.map_or(1.0, |sky: &Sky| sky.at(at, [0.0; 3]));
            *slot = (at, share);
            v[LIGHT] *= share;
        }
    }
}
