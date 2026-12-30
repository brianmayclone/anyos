//! The free surface in excavations, independent of the static water mesh.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use crate::{block, math, world::World};
use super::{push_vertex, DEEP};

type Cell = [i32; 3];

#[derive(Default)]
pub struct Sheet {
    pub vertices: Vec<f32>,
    levels: BTreeMap<Cell, Level>,
    last: u32,
}

struct Level {
    shown: f32,
    below: f32,
    present: bool,
}

impl Sheet {
    /// Coordinates may recur in another world, their old levels must not.
    pub fn clear(&mut self) {
        self.levels.clear();
        self.vertices.clear();
        self.last = 0;
    }

    pub fn update(&mut self, world: &World, now: u32) {
        self.vertices.clear();
        let elapsed = now.wrapping_sub(self.last) as f32;
        self.last = now;
        // The simulation visits holes in turn. Ease each change over the
        // following pictures, starting loaded cells at their saved height.
        let blend = elapsed / (150.0 + elapsed);
        for (cell @ [x, y, z], amount) in world.rain.visible() {
            if !matches!(world.seen(x, y, z), block::AIR | block::WATER) {
                continue;
            }
            let level = self.levels.entry(cell).or_insert(Level { shown: amount, below: 0.0, present: true });
            level.shown += (amount - level.shown) * blend;
            level.below = (1..DEEP).take_while(|d| world.seen(x, y - d, z) == block::WATER).count() as f32;
            level.present = true;
        }
        self.levels.retain(|_, level| core::mem::take(&mut level.present));

        let phase = (now % 2400) as f32 * (core::f32::consts::TAU / 2400.0);
        for &[x, y, z] in self.levels.keys() {
            let above = world.seen(x, y + 1, z);
            if above == block::WATER || self.levels.contains_key(&[x, y + 1, z]) {
                continue;
            }
            let corners: [_; 4] = core::array::from_fn(|i| {
                let a = x + (i % 2) as i32;
                let b = z + (i / 2) as i32;
                self.corner([a, y, b], phase)
            });
            // Same winding and depth units as a lake. Basin flag 2 keeps
            // river floods and sea waves out of even a low-lying hole.
            for i in [0, 3, 1, 0, 2, 3] {
                let (p, depth) = corners[i];
                push_vertex(&mut self.vertices, p, (0.0, 2.0), depth, [0.0, 1.0, 0.0], 1.0);
            }
        }
    }

    /// Always sum neighbours in the same order on both sides of a seam.
    /// A travelling ripple dies away at the bottom and at the brim.
    fn corner(&self, [x, y, z]: Cell, phase: f32) -> ([f32; 3], f32) {
        let mut sum = 0.0;
        let mut below = 0.0;
        let mut count = 0;
        for [a, b] in [[x, z], [x - 1, z], [x, z - 1], [x - 1, z - 1]] {
            if let Some(level) = self.levels.get(&[a, y, b]) {
                sum += level.shown;
                below += level.below;
                count += 1;
            }
        }
        let h = sum / count as f32;
        let wave = math::sin_cos((x % 32) as f32 * (core::f32::consts::TAU / 8.0)
            + (z % 32) as f32 * (core::f32::consts::TAU / 16.0) - phase).0;
        let height = h + wave * 0.05 * h * (1.0 - h);
        let depth = (below / count as f32 + height) / DEEP as f32;
        ([x as f32, y as f32 + height, z as f32], depth)
    }
}
