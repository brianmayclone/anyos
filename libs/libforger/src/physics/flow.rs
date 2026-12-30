//! Water runs into free cells below sea level, a few at a time. Rivers never
//! run dry, but a lake in a cave has only the water that is in it.

use alloc::collections::{BTreeSet, VecDeque};

use super::{step, Cell, SIDES};
use crate::block;
use crate::land::karst;
use crate::world::{World, SEA_LEVEL};

/// Cells filled per step of the simulation. A trench fills visibly.
const PER_STEP: usize = 2;
/// Cells of a lake that are looked at for its highest one.
const POOL: usize = 2600;

fn is_water(world: &World, [x, y, z]: Cell) -> bool {
    world.get_block(x, y, z) == block::WATER && !world.rain.stored.contains_key(&[x, y, z])
}

/// The cell of a lake below ground that empties first when water runs to a
/// lower place. `Err` if rivers feed it, `None` if it lies no higher.
fn drains(world: &World, from: Cell, to: Cell) -> Result<Option<Cell>, ()> {
    let open = |[x, y, z]: Cell| y > world.natural(x, z);
    let (mut seen, mut next) = (BTreeSet::from([from]), VecDeque::from([from]));
    let mut highest = from;
    while let Some(cell) = next.pop_front() {
        if open(cell) {
            return Err(());
        }
        if cell[1] > highest[1] {
            highest = cell;
        }
        for side in SIDES {
            let beside = step(cell, side);
            if is_water(world, beside) && seen.insert(beside) {
                next.push_back(beside);
            }
        }
        // Waters this large never run dry either.
        if seen.len() > POOL {
            return Err(());
        }
    }
    Ok(Some(highest).filter(|c| c[1] > to[1]))
}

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
            let fed = SIDES[1..].iter().map(|&side| step(cell, side)).find(|c| is_water(world, *c));
            let Some(source) = fed else { continue };
            if world.land >= karst::SINCE {
                match drains(world, source, cell) {
                    Ok(None) => continue,
                    Ok(Some([x, y, z])) => world.set_block(x, y, z, block::AIR),
                    Err(()) => {}
                }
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
