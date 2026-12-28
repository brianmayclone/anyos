//! How high the mountains in the north and in the south stand above a place.
//! The sun rises in the one and sets in the other direction.

use alloc::collections::BTreeMap;
use core::cell::RefCell;

use super::World;
use crate::math::sqrt;

/// Blocks between the points whose height is asked for. The land costs time
/// to compute, so every point is kept.
pub const GRID: i32 = 16;
/// Steps of the grid to where the land is looked at. What is nearer casts its
/// shadow by itself.
const LOOKS: [i32; 10] = [1, 2, 3, 4, 6, 9, 12, 16, 22, 29];
/// More points than this are not kept.
const MOST: usize = 40_000;

#[derive(Default)]
pub struct Skyline(RefCell<BTreeMap<(i32, i32), i16>>);

impl World {
    fn known_height(&self, x: i32, z: i32) -> f32 {
        let mut known = self.skyline.0.borrow_mut();
        if known.len() > MOST {
            known.clear();
        }
        *known.entry((x, z)).or_insert_with(|| self.height(x * GRID, z * GRID) as i16) as f32
    }

    /// Height of the horizon in the north and in the south as a sine, at a
    /// point of the grid.
    pub fn horizons(&self, x: i32, z: i32) -> [f32; 2] {
        let own = self.known_height(x, z);
        [-1, 1].map(|way| {
            LOOKS.iter().fold(0.0, |high: f32, &d| {
                let up = self.known_height(x, z + way * d) - own;
                high.max(up / sqrt(up * up + ((d * GRID) * (d * GRID)) as f32))
            })
        })
    }
}
