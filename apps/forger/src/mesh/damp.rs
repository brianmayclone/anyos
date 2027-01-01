//! Waves keep the land beside water wet and dark, see `FS_TERRAIN`. A pit that
//! is just as deep but has no water near it stays dry.

use alloc::vec::Vec;

use super::{World, FLOATS_PER_VERTEX};
use crate::block;
use crate::math::floor;
use crate::world::SEA_LEVEL;

/// The mark of a dry vertex in place of its translucency, too small for
/// anything else that reads it.
pub const DRY: f32 = -0.004;
/// The shaders darken what lies below this.
const WAVES: f32 = 65.65;
/// Below this much light nothing is darkened, nor is anything next to it.
const DARK: f32 = 0.3;
/// Water is felt so many blocks away. Chunks look no farther than their
/// neighbours.
const NEAR: i32 = 4;
const WIDE: i32 = 16 + 2 * NEAR;

/// Water farther below the level of the sea washes nothing that is seen.
const DEEP: i32 = 8;

/// The highest water of every column in and around a chunk, up to the level of
/// the sea. 0 where there is none.
pub struct Waters {
    tops: Vec<i32>,
    any: bool,
    corner: [i32; 2],
    /// How dry every corner of the cells in the chunk is, one layer for each
    /// height the water may reach.
    corners: Vec<f32>,
}

/// Corners of cells along the side of a chunk.
const SIDE: i32 = 17;

impl Waters {
    pub fn new(world: &World, cx: i32, cz: i32) -> Self {
        let corner = [cx * 16 - NEAR, cz * 16 - NEAR];
        let top = |i: i32| {
            let (x, z) = (corner[0] + i % WIDE, corner[1] + i / WIDE);
            (SEA_LEVEL - DEEP..=SEA_LEVEL).rev().find(|&y| world.seen(x, y, z) == block::WATER).unwrap_or(0)
        };
        let tops: Vec<i32> = (0..WIDE * WIDE).map(top).collect();
        let any = tops.iter().any(|t| *t > 0);
        let corners = if any { (0..=DEEP).flat_map(|level| layer(&tops, SEA_LEVEL - DEEP + level)).collect() } else { Vec::new() };
        Self { any, tops, corner, corners }
    }

    /// The same as `dry` at a corner of a cell of this chunk.
    fn at(&self, x: i32, y: i32, z: i32) -> f32 {
        let (x, z) = (x - self.corner[0] - NEAR, z - self.corner[1] - NEAR);
        let level = (y - 1 - SEA_LEVEL + DEEP).clamp(0, DEEP);
        self.corners[((level * SIDE + z) * SIDE + x) as usize]
    }

    /// 0 right beside water that reaches up to this height, 1 far from any.
    fn dry(&self, [x, y, z]: [f32; 3]) -> f32 {
        if !self.any || y >= (SEA_LEVEL + 2) as f32 {
            return 1.0;
        }
        let (px, pz) = (x - self.corner[0] as f32, z - self.corner[1] as f32);
        let inside = |p: f32| p == floor(p) as f32 && (NEAR..NEAR + SIDE).contains(&floor(p));
        if inside(px) && inside(pz) {
            return self.at(floor(x), floor(y), floor(z));
        }
        let reach = (floor(y) - 1).max(SEA_LEVEL - DEEP);
        let around = |p: f32| (floor(p) - NEAR).max(0)..(floor(p) + NEAR).min(WIDE);
        let mut best = FAR;
        for row in around(pz) {
            for column in around(px) {
                if self.tops[(row * WIDE + column) as usize] >= reach {
                    let (a, b) = (gap(px, column), gap(pz, row));
                    best = best.min(a * a + b * b);
                }
            }
        }
        share(best)
    }

    /// Whether the land turns from wet to dry within this cell. Its faces must
    /// not become one with others then, or the change would end at a hard line.
    pub fn uneven(&self, [x, y, z]: [i32; 3]) -> bool {
        if !self.any || y > SEA_LEVEL {
            return false;
        }
        let at = |i: i32| self.at(x + i % 2, y + i / 4, z + i / 2 % 2);
        let first = at(0);
        first > 0.0 && first < 1.0 || (1..8).any(|i| at(i) != first)
    }

    /// Mark what lies as low as the sea but far from water.
    pub fn mark(&self, part: &mut [f32]) {
        // Only plain faces. The land itself keeps its materials in this place.
        for v in part.chunks_exact_mut(FLOATS_PER_VERTEX).filter(|v| v[1] < WAVES && v[9] == 0.0 && v[5] > DARK) {
            v[9] = DRY * self.dry([v[0], v[1], v[2]]);
        }
    }
}

/// The square of a distance at which no water is felt any more.
const FAR: f32 = (NEAR * NEAR) as f32;

/// From a place to the closest point of a cell, along one axis.
fn gap(p: f32, cell: i32) -> f32 {
    (cell as f32 - p).max(p - cell as f32 - 1.0).max(0.0)
}

fn share(square: f32) -> f32 {
    ((crate::math::sqrt(square) - 1.0) / (NEAR as f32 - 2.0)).clamp(0.0, 1.0)
}

/// The corners for water that reaches at least so high, first along each row
/// of cells and then across the rows.
fn layer(tops: &[i32], reach: i32) -> impl Iterator<Item = f32> {
    let mut rows = [[FAR; SIDE as usize]; WIDE as usize];
    for (i, _) in tops.iter().enumerate().filter(|(_, top)| **top >= reach) {
        let (column, row) = (i as i32 % WIDE, i as i32 / WIDE);
        for x in (column - 2 * NEAR + 1).max(0)..(column + 1).min(SIDE) {
            let a = gap((x + NEAR) as f32, column);
            let best = &mut rows[row as usize][x as usize];
            *best = best.min(a * a);
        }
    }
    (0..SIDE * SIDE).map(move |i| {
        let (x, z) = ((i % SIDE) as usize, i / SIDE + NEAR);
        let across = (z - NEAR..z + NEAR).map(|row| {
            let b = gap(z as f32, row);
            rows[row as usize][x] + b * b
        });
        share(across.fold(FAR, f32::min))
    })
}
