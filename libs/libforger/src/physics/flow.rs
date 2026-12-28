//! Water runs into free cells below sea level, a few at a time.

use alloc::collections::VecDeque;

use super::{step, Cell, SIDES};
use crate::block;
use crate::world::{World, SEA_LEVEL};

/// Cells filled per step of the simulation. A trench fills visibly.
const PER_STEP: usize = 2;

#[derive(Default)]
pub struct Flow {
    open: VecDeque<Cell>,
}

impl Flow {
    /// Look at a cell that has just become empty.
    pub fn wake(&mut self, cell: Cell) {
        self.open.push_back(cell);
    }

    pub fn step(&mut self, world: &mut World) {
        let mut filled = 0;
        for _ in 0..self.open.len().min(64) {
            let Some(cell) = self.open.pop_front() else { return };
            let [x, y, z] = cell;
            // Unknown land beyond the loaded chunks stays as it is.
            if !(1..=SEA_LEVEL).contains(&y) || !world.can_place(x, y, z) || world.get_block(x, y, z) != block::AIR {
                continue;
            }
            // Water comes from the side or from above, never from below.
            let fed = SIDES[1..].iter().any(|&side| {
                let [x, y, z] = step(cell, side);
                world.get_block(x, y, z) == block::WATER && !world.rain.stored.contains_key(&[x, y, z])
            });
            if !fed {
                continue;
            }
            world.set_block(x, y, z, block::WATER);
            for side in [0, 2, 3, 4, 5] {
                self.open.push_back(step(cell, SIDES[side]));
            }
            filled += 1;
            if filled == PER_STEP {
                return;
            }
        }
    }
}
