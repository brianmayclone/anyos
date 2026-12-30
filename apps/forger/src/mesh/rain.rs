//! The free surface in excavations, independent of the static water mesh.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use crate::{block, math, world::World};
use super::{push_vertex, DEEP};

type Cell = [i32; 3];
const SETTLE_MS: u32 = 1800;

#[derive(Default)]
pub struct Sheet {
    pub vertices: Vec<f32>,
    next: Vec<f32>,
    levels: BTreeMap<Cell, Level>,
    last: u32,
    revision: Option<u64>,
    moving: bool,
}

struct Level {
    shown: f32,
    target: f32,
    changed_at: u32,
    ripple: f32,
    below: f32,
    present: bool,
}

impl Sheet {
    /// Coordinates may recur in another world, their old levels must not.
    pub fn clear(&mut self) {
        self.levels.clear();
        self.vertices.clear();
        self.next.clear();
        self.revision = None;
        self.moving = false;
        self.last = 0;
    }

    /// True only when the renderer needs a new buffer or vertex count.
    pub fn update(&mut self, world: &World, now: u32) -> bool {
        let revision = world.rain.revision();
        if self.revision == Some(revision) && (!self.moving || now == self.last) {
            return false;
        }
        self.revision = Some(revision);
        self.next.clear();
        // After a long rest the first change is new, not seconds old.
        let elapsed = now.wrapping_sub(self.last).min(150) as f32;
        self.last = now;
        self.moving = false;
        // The simulation visits holes in turn. Ease each change over the
        // following pictures, starting loaded cells at their saved height.
        let blend = elapsed / (150.0 + elapsed);
        for (cell @ [x, y, z], amount) in world.rain.visible() {
            if !matches!(world.seen(x, y, z), block::AIR | block::WATER) {
                continue;
            }
            let level = self.levels.entry(cell).or_insert(Level {
                shown: amount, target: amount, changed_at: now, ripple: 1.0, below: 0.0, present: true,
            });
            if level.target != amount {
                level.target = amount;
                level.changed_at = now;
                level.ripple = 1.0;
            }
            if level.ripple > 0.0 {
                level.shown += (amount - level.shown) * blend;
                let age = now.wrapping_sub(level.changed_at).min(SETTLE_MS);
                if age == SETTLE_MS || (amount - level.shown).abs() < 0.0001 {
                    level.shown = amount;
                }
                let remaining = 1.0 - age as f32 / SETTLE_MS as f32;
                level.ripple = if level.shown == 1.0 && amount == 1.0 {
                    0.0
                } else {
                    remaining * remaining
                };
                self.moving |= level.ripple > 0.0;
            }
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
                push_vertex(&mut self.next, p, (0.0, 2.0), depth, [0.0, 1.0, 0.0], 1.0);
            }
        }
        if self.next == self.vertices {
            return false;
        }
        core::mem::swap(&mut self.vertices, &mut self.next);
        true
    }

    /// Always sum neighbours in the same order on both sides of a seam.
    /// A travelling ripple dies away at the bottom and at the brim.
    fn corner(&self, [x, y, z]: Cell, phase: f32) -> ([f32; 3], f32) {
        let mut sum = 0.0;
        let mut below = 0.0;
        let mut ripple = 0.0_f32;
        let mut count = 0;
        for [a, b] in [[x, z], [x - 1, z], [x, z - 1], [x - 1, z - 1]] {
            if let Some(level) = self.levels.get(&[a, y, b]) {
                sum += level.shown;
                below += level.below;
                ripple = ripple.max(level.ripple);
                count += 1;
            }
        }
        let h = sum / count as f32;
        let wave = math::sin_cos((x % 32) as f32 * (core::f32::consts::TAU / 8.0)
            + (z % 32) as f32 * (core::f32::consts::TAU / 16.0) - phase).0;
        let height = h + ripple * wave * 0.05 * h * (1.0 - h);
        let depth = (below / count as f32 + height) / DEEP as f32;
        ([x as f32, y as f32 + height, z as f32], depth)
    }
}
