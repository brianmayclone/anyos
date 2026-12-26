//! Light of the sky below ground, for everything that moves there.

use alloc::collections::BTreeMap;

use crate::math::{floor, V3};
use crate::mesh::skylight::Sky;
use crate::mesh::FLOATS_PER_VERTEX;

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
        for v in vertices.chunks_exact_mut(FLOATS_PER_VERTEX) {
            let key = (floor(v[0]).div_euclid(16), floor(v[2]).div_euclid(16));
            if last.0 != key {
                last = (key, self.chunks.get(&key));
            }
            if let Some(sky) = last.1 {
                sky.cover(v);
            }
        }
    }
}
