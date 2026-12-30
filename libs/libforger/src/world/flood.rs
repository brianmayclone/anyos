//! The level of rivers and lakes. Rain and melting snow raise it, dry summers
//! lower it. High water runs over low banks and gets flatter on its way.
//! Walls and dams keep it out. Nothing of it changes a block.

use alloc::vec::Vec;

use super::{World, SEA_LEVEL};
use crate::block;
use crate::math::{cell, V3};
use crate::relief::Column;

/// Blocks high water runs over land.
pub const REACH: i32 = 8;
const NEVER: f32 = 99.0;

/// Columns around a place and how far the water has come to each of them.
pub struct Sheet {
    from: [i32; 2],
    wide: [i32; 2],
    far: Vec<f32>,
}

impl Sheet {
    /// `wide` columns from `from` on. Those at the rim may be too dry.
    pub fn new(world: &World, from: [i32; 2], wide: [i32; 2]) -> Self {
        let mut far = Vec::with_capacity((wide[0] * wide[1]) as usize);
        let mut runs = Vec::with_capacity(far.capacity());
        for (z, x) in (0..wide[1]).flat_map(|z| (0..wide[0]).map(move |x| (from[1] + z, from[0] + x))) {
            let (below, here) = (world.get_block(x, SEA_LEVEL, z), world.get_block(x, SEA_LEVEL + 1, z));
            let free = !block::is_solid(here);
            let water = below == block::WATER && free;
            // A bank gets wet, but nothing runs over it.
            let bank = !free && matches!(Column::of(world, x, z), Column::Open(y) | Column::Held(y) | Column::Railed(y) | Column::Rooted(y) if y == SEA_LEVEL + 1);
            far.push(if water { 0.0 } else { NEVER });
            runs.push(if free && (water || block::is_solid(below)) { 2 } else { bank as u8 });
        }
        let mut sheet = Self { from, wide, far };
        if sheet.far.contains(&0.0) {
            sheet.spread(&runs);
        }
        sheet
    }

    fn spread(&mut self, runs: &[u8]) {
        let [w, h] = self.wide;
        for turn in 0..12 {
            let mut changed = false;
            for i in 0..w * h {
                let i = if turn % 2 == 0 { i } else { w * h - 1 - i };
                let (x, z) = (i % w, i / w);
                if runs[i as usize] == 0 || self.far[i as usize] == 0.0 {
                    continue;
                }
                let open = |dx: i32, dz: i32| {
                    let (x, z) = (x + dx, z + dz);
                    ((0..w).contains(&x) && (0..h).contains(&z) && runs[(z * w + x) as usize] == 2).then(|| self.far[(z * w + x) as usize])
                };
                let mut best = NEVER;
                for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    best = best.min(open(dx, dz).unwrap_or(NEVER) + 1.0);
                }
                for (dx, dz) in [(1, 1), (-1, 1), (1, -1), (-1, -1)] {
                    // Not through the gap between two corners.
                    if open(dx, 0).is_some() && open(0, dz).is_some() {
                        best = best.min(open(dx, dz).unwrap_or(NEVER) + 1.414);
                    }
                }
                if best + 0.001 < self.far[i as usize] {
                    self.far[i as usize] = best;
                    changed = true;
                }
            }
            if !changed {
                return;
            }
        }
    }

    fn at(&self, x: i32, z: i32) -> f32 {
        let (x, z) = (x - self.from[0], z - self.from[1]);
        if (0..self.wide[0]).contains(&x) && (0..self.wide[1]).contains(&z) { self.far[(z * self.wide[0] + x) as usize] } else { NEVER }
    }

    /// 0 at the four corners of a column (x + 2 z) where the full rise arrives,
    /// 1 where nothing is left of it. `None` for a dry column.
    pub fn corners(&self, x: i32, z: i32) -> Option<[f32; 4]> {
        if self.at(x, z) >= REACH as f32 {
            return None;
        }
        Some(core::array::from_fn(|i| {
            let (x, z) = (x + i as i32 % 2, z + i as i32 / 2);
            let far = [(-1, -1), (0, -1), (-1, 0), (0, 0)].iter().fold(NEVER, |far, d| far.min(self.at(x + d.0, z + d.1)));
            (far / REACH as f32).min(1.0)
        }))
    }

    /// Whether this column is water anyway.
    pub fn river(&self, x: i32, z: i32) -> bool {
        self.at(x, z) == 0.0
    }
}

impl World {
    /// Something changed at the level of the banks: high water may find
    /// another way in the chunks around.
    pub(super) fn reroute(&mut self, x: i32, z: i32) {
        self.reach(x, z, REACH);
    }

    /// Top of the water in this cell of a river, a lake or a basin.
    pub fn water_top(&self, x: i32, y: i32, z: i32) -> Option<f32> {
        if let Some(&v) = self.rain.stored.get(&[x, y, z]) {
            if v > 0.0 && self.known(x, z) {
                return Some(y as f32 + v);
            }
        }
        let water = |y| self.get_block(x, y, z) == block::WATER && !self.rain.stored.contains_key(&[x, y, z]);
        let level = || (SEA_LEVEL + 1) as f32 + self.rise + self.swell(x as f32 + 0.5, z as f32 + 0.5);
        if water(y) {
            return Some(if y == SEA_LEVEL && !water(y + 1) { level() } else { (y + 1) as f32 });
        }
        // High water and waves reach into the cells above.
        let above = (SEA_LEVEL + 1..=SEA_LEVEL + 2).contains(&y) && water(SEA_LEVEL) && (SEA_LEVEL + 1..=y).all(|y| !self.is_solid(x, y, z));
        above.then(level).filter(|level| *level > y as f32)
    }

    /// Whether a point is below water, high water on land counts too.
    pub fn is_under(&self, pos: V3) -> bool {
        let [x, y, z] = cell(pos);
        if let Some(top) = self.water_top(x, y, z) {
            return pos[1] < top;
        }
        if y != SEA_LEVEL + 1 || self.rise < 0.03 || self.is_solid(x, y, z) {
            return false;
        }
        let sheet = Sheet::new(self, [x - REACH, z - REACH], [REACH * 2 + 1; 2]);
        let Some([a, b, c, d]) = sheet.corners(x, z) else { return false };
        let (u, v) = (pos[0] - x as f32, pos[2] - z as f32);
        let dry = (a + (b - a) * u) * (1.0 - v) + (c + (d - c) * u) * v;
        pos[1] < (SEA_LEVEL + 1) as f32 + self.rise * (1.0 - dry)
    }
}
