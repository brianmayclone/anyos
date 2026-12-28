//! A helper brings what its master likes to dig for.

use alloc::vec::Vec;

use super::learn::skill::Skill;
use super::learn::taste::{self, Taste};
use super::learn::{Apprentice, Word};
use super::mind::{follow, go, hand_over};
use super::{Creature, Deed, Person, Wish};
use crate::block;
use crate::math::*;
use crate::physics::{step, Cell, SIDES};
use crate::world::World;

const WIDE: i32 = 20;
/// Seconds until a cell that cannot be reached is given up.
const PATIENCE: f32 = 14.0;
/// Houses of a village are nobody's quarry.
const VILLAGE: i32 = 34;

/// Whether somebody could have built this.
fn built(world: &World, at: Cell, id: block::Id) -> bool {
    let [x, y, z] = at;
    if world.village(x, z).is_some_and(|s| (s.pos[0] - x).abs() < VILLAGE && (s.pos[2] - z).abs() < VILLAGE) {
        return true;
    }
    if !world.modifications.contains_key(&(x, y, z)) {
        return false;
    }
    // Fallen logs lie there alone, those of a house touch something.
    id != block::WOOD_LOG
        || SIDES.iter().filter(|s| s[1] >= 0).any(|s| {
            let [x, y, z] = step(at, *s);
            let next = world.get_block(x, y, z);
            block::is_solid(next) && !matches!(next, block::WOOD_LOG | block::LEAVES | block::NEEDLES)
        })
}

/// The best thing in reach from the ground, near the master.
fn find(world: &World, around: Cell, from: V3, taste: &Taste, vain: &[Cell]) -> Option<Cell> {
    let mut best: Option<(f32, Cell)> = None;
    for (dx, dz) in (-WIDE..=WIDE).flat_map(|x| (-WIDE..=WIDE).map(move |z| (x, z))) {
        let (x, z) = (around[0] + dx, around[2] + dz);
        let top = world.top(x, z);
        for y in (top - 9).max(1)..=top {
            let id = world.get_block(x, y, z);
            if !taste::is_raw(id) {
                continue;
            }
            let liked = taste.of(id);
            let at = [x, y, z];
            if liked <= 0.0 || id == block::WOOD_LOG && world.get_block(x, y - 1, z) == block::WOOD_LOG {
                continue;
            }
            let far = (length(sub(crate::physics::centre(at), from)) + 4.0) / liked;
            let open = || SIDES.iter().any(|s| {
                let [x, y, z] = step(at, *s);
                s[1] >= 0 && world.get_block(x, y, z) == block::AIR
            });
            if best.is_none_or(|(old, _)| far < old) && !vain.contains(&at) && open() && !built(world, at, id) {
                best = Some((far, at));
            }
        }
    }
    best.map(|(_, at)| at)
}

/// Dig near the master, pick up what falls, bring it, start again.
pub(super) fn gather(c: &mut Creature, world: &World, who: Person, litter: &[(block::Id, V3)], known: &mut Apprentice, deeds: &mut Vec<Deed>, dt: f32) -> Wish {
    if c.load.is_some_and(|(_, count)| count >= taste::FULL) {
        hand_over(c, who, deeds);
        return follow(c, world, who, 2.5, dt);
    }
    // First what lies around already.
    let fits = |id: block::Id| known.taste.of(id) > 0.0 && c.load.is_none_or(|l| l.0 == id);
    let thing = litter
        .iter()
        .filter(|(id, _)| fits(*id))
        .map(|(_, pos)| (*pos, length(sub(*pos, c.pos))))
        .filter(|(_, far)| *far < 9.0)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    c.mind.since += dt;
    if let Some((pos, _)) = thing.filter(|_| c.mind.since < PATIENCE) {
        return go(c, world, cell(add(pos, [0.0, 0.2, 0.0])), 0, 0.9, dt);
    }
    let still = |&[x, y, z]: &Cell| known.taste.of(world.get_block(x, y, z)) > 0.0;
    if c.mind.target.filter(still).is_none() {
        c.mind.target = None;
        if c.mind.work > 0.0 {
            // Falling logs roll to a rest.
            return Wish::default();
        }
        // Another kind than the load goes to the master first.
        c.mind.work = 1.5;
        c.mind.since = 0.0;
        c.mind.target = find(world, cell(who.pos), c.pos, &known.taste, &c.mind.vain);
        let Some([x, y, z]) = c.mind.target else {
            hand_over(c, who, deeds);
            return follow(c, world, who, 3.0, dt);
        };
        if c.load.is_some_and(|l| l.0 != block::item(world.get_block(x, y, z))) {
            c.mind.bring = true;
        }
    }
    if c.mind.bring {
        hand_over(c, who, deeds);
        c.mind.bring = c.load.is_some();
        return follow(c, world, who, 2.5, dt);
    }
    let Some(at) = c.mind.target else { return Wish::default() };
    if c.mind.since > PATIENCE {
        if c.mind.vain.len() > 11 {
            c.mind.vain.remove(0);
        }
        c.mind.vain.push(at);
        c.mind.target = None;
        return Wish::default();
    }
    let to = sub([at[0] as f32 + 0.5, at[1] as f32, at[2] as f32 + 0.5], c.pos);
    if length([to[0], 0.0, to[2]]) < 1.9 && to[1].abs() < 2.5 {
        c.mind.way.clear();
        if c.mind.work < -1.6 / known.skills.pace(Skill::Gathering) {
            let tree = world.get_block(at[0], at[1], at[2]) == block::WOOD_LOG;
            c.mind.work = if tree { 4.0 } else { 0.8 };
            c.mind.since = 0.0;
            c.mind.target = None;
            deeds.push(Deed::Break(at));
            if let Some(level) = known.skills.practise(Skill::Gathering) {
                deeds.push(Deed::Say(who.id, Word::Better(Skill::Gathering, level)));
            }
        }
        return Wish { look: Some(to), ..Wish::default() };
    }
    c.mind.work = c.mind.work.max(0.0);
    go(c, world, at, 1, 0.9, dt)
}
