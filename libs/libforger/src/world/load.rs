//! Snow on trees: from where it slides, where its water drips, and how far a
//! blow at the trunk is felt.

use alloc::vec::Vec;

use super::World;
use crate::block;

/// Boughs reach so far from their trunk.
const REACH: i32 = 3;
/// The tallest tree.
const TALL: i32 = 40;

impl World {
    /// The highest leaves of a column, if nothing but the sky is above them.
    pub fn laden(&self, x: i32, z: i32) -> Option<i32> {
        let y = self.top(x, z);
        block::is_leaves(self.get_block(x, y, z)).then_some(y)
    }

    /// The lowest leaves of such a column with air below them.
    pub fn drips(&self, x: i32, z: i32) -> Option<i32> {
        let top = self.laden(x, z)?;
        let leaves = |y: &i32| block::is_leaves(self.get_block(x, *y, z));
        let low = ((top - TALL).max(1)..=top).find(leaves)?;
        (self.get_block(x, low - 1, z) == block::AIR).then_some(low)
    }

    /// The columns whose snow comes down when somebody strikes the trunk of a
    /// tree here. None for a beam or a bare trunk.
    pub fn shaken(&self, [x, y, z]: [i32; 3]) -> Vec<[i32; 2]> {
        let log = |y: i32| self.get_block(x, y, z) == block::WOOD_LOG;
        if !log(y) {
            return Vec::new();
        }
        let tip = (y..y + TALL).take_while(|&y| log(y)).last().unwrap_or(y);
        let crown = |[x, z]: &[i32; 2]| self.laden(*x, *z).is_some_and(|top| top >= y && top <= tip + 4);
        let around = (-REACH..=REACH).flat_map(|dx| (-REACH..=REACH).map(move |dz| [x + dx, z + dz]));
        let found: Vec<_> = around.filter(crown).collect();
        // A single leaf beside a beam is no tree.
        if found.len() >= 5 { found } else { Vec::new() }
    }
}
