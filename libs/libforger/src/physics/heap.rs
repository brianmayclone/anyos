//! Sand and gravel do not stand upright. What was poured or built of them
//! slides until no side is steeper than one block per block.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use super::{step, Cell, SIDES};
use crate::world::World;

/// Cells looked at per step, and how many may wait for it.
const PER_STEP: usize = 6;
const WAITING: usize = 512;

/// Material that slides. Wet concrete is stiff enough to stay on its boards.
pub use crate::relief::pours as slides;

/// The side a block in `cell` goes down, if it cannot stay. `turn` picks among
/// several, so that heaps grow round.
pub fn way(world: &World, [x, y, z]: Cell, id: crate::block::Id, turn: usize) -> Option<Cell> {
    let drop = if slides(id) { 2 } else { 3 };
    (0..4).map(|i| SIDES[2 + (i + turn) % 4]).find(|side| (0..drop).all(|down| world.can_place(x + side[0], y - down, z + side[2])))
}

/// Cells where something changed, to look at in the next steps.
#[derive(Default)]
pub struct Heaps {
    open: VecDeque<Cell>,
}

impl Heaps {
    /// Something came or went here. What lies around it may lose its hold.
    pub fn stir(&mut self, cell: Cell) {
        for side in SIDES.iter().chain([&[0; 3]]) {
            let next = step(cell, *side);
            if self.open.len() < WAITING && !self.open.contains(&next) {
                self.open.push_back(next);
            }
        }
    }

    /// The next grains that slip, each with the side it goes to. The land as it
    /// was made stays, its slopes are smooth.
    pub fn slipping(&mut self, world: &World, room: usize) -> Vec<(Cell, crate::block::Id, Cell)> {
        let mut out: Vec<(Cell, crate::block::Id, Cell)> = Vec::new();
        for _ in 0..PER_STEP {
            if out.len() >= room {
                break;
            }
            let Some([x, mut y, z]) = self.open.pop_front() else { break };
            if !slides(world.get_block(x, y, z)) {
                continue;
            }
            // A column goes from the top.
            while slides(world.get_block(x, y + 1, z)) {
                y += 1;
            }
            let id = world.get_block(x, y, z);
            // Something that rests on it holds it down.
            if !world.modifications.contains_key(&(x, y, z)) || !world.can_place(x, y + 1, z) {
                continue;
            }
            if out.iter().any(|(c, ..)| *c == [x, y, z]) {
                continue;
            }
            if let Some(side) = way(world, [x, y, z], id, (x * 3 + y + z * 7).rem_euclid(4) as usize) {
                out.push(([x, y, z], id, side));
            }
        }
        out
    }
}
