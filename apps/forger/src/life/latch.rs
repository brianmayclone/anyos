//! Doors and gates on the way of a helper: it opens them, walks through and
//! shuts them again, so that no animal runs away and no night walker gets in.

use alloc::vec::Vec;

use super::{Creature, Deed, Person, Species};
use crate::block;
use crate::math::*;
use crate::physics::Cell;
use crate::world::World;

/// From so far away a hand reaches the handle.
const REACH: f32 = 1.7;
/// It is shut behind the back once nobody stands closer than this.
const CLEAR: f32 = 1.05;
/// What a door costs on a way, so that open ground is taken if it is near.
pub const PRICE: u32 = 25;

/// Whether this is the lower end of a door or a gate.
fn is_one(world: &World, [x, y, z]: Cell) -> Option<block::Set> {
    block::set(world.get_block(x, y, z)).filter(|s| matches!(s.item, block::DOOR | block::PADDOCK) && !s.second)
}

/// Whether a hand can open this cell. Both halves of a door count.
pub fn shut(world: &World, [x, y, z]: Cell) -> bool {
    block::set(world.get_block(x, y, z)).is_some_and(|s| matches!(s.item, block::DOOR | block::PADDOCK) && !s.open)
}

/// Whether somebody knows how to open a door.
pub fn has_hands(species: Species) -> bool {
    species == Species::Helper
}

fn far(pos: V3, [x, y, z]: Cell) -> f32 {
    let gap = [x as f32 + 0.5 - pos[0], z as f32 + 0.5 - pos[2]];
    if (pos[1] - y as f32).abs() > 2.0 { f32::MAX } else { sqrt(gap[0] * gap[0] + gap[1] * gap[1]) }
}

/// Open what is shut on the next steps, and shut what was opened before.
pub(super) fn tend(c: &mut Creature, world: &World, people: &[Person], others: super::mind::Others, deeds: &mut Vec<Deed>) {
    if !has_hands(c.species) {
        return;
    }
    if let Some(at) = c.mind.opened {
        let ahead = c.mind.way.iter().rev().take(2).any(|cell| *cell == at);
        let free = !people.iter().map(|p| p.pos).chain(others.iter().filter(|o| o.0 != c.id).map(|o| o.2)).any(|pos| far(pos, at) < CLEAR);
        if !is_one(world, at).is_some_and(|s| s.open) {
            // Somebody else has shut it, or it is gone.
            c.mind.opened = None;
        } else if !ahead && far(c.pos, at) > CLEAR && free {
            deeds.push(Deed::Latch(at, false));
            c.mind.opened = None;
        }
        return;
    }
    let next = c.mind.way.iter().rev().take(2).copied().find(|at| is_one(world, *at).is_some() && shut(world, *at));
    if let Some(at) = next.filter(|at| far(c.pos, *at) < REACH) {
        deeds.push(Deed::Latch(at, true));
        c.mind.opened = Some(at);
    }
}
