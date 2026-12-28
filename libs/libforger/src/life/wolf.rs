//! Wolves: they hunt in a pack what is weaker than they are, keep away from
//! people, and fear fire and light. Whoever carries meat is followed.

use alloc::vec::Vec;

use super::errand::Errand;
use super::mind::{go, graze, nearest, Others};
use super::{lit, wild, Creature, Deed, Life, Person, Species, Wish};
use crate::block;
use crate::math::*;
use crate::physics::Cell;
use crate::world::World;

/// So many come together.
pub const PACK: usize = 3;
/// From here on they run from people, and from a torch in a hand.
const SHY: f32 = 5.5;
pub const TORCH: f32 = 9.0;
const RUNS: f32 = 6.0;
/// How far they see prey, and smell meat on the ground or in a hand.
const SEES: f32 = 34.0;
const SMELLS: f32 = 24.0;
const FOLLOWS: f32 = 45.0;
/// They stay so far behind whoever carries meat.
const BEHIND: f32 = 8.0;
const BITE: f32 = 8.0;
/// Seconds without hunger after a bite, and after a meal.
const TASTE: f32 = 70.0;
const FULL: f32 = 280.0;
/// Those of the story follow on for more.
const AGAIN: f32 = 14.0;
/// How close meat has to lie to be eaten.
pub const EATS: f32 = 1.6;

/// What wolves go for, and what runs from them.
pub fn is_prey(species: Species) -> bool {
    species.is_animal() && !matches!(species, Species::Wolf | Species::Boar | Species::Spider)
}

fn hungry(c: &Creature) -> bool {
    c.farm.full < FULL * 0.3
}

/// The place somebody with a torch or too close drives them from.
fn scare(c: &Creature, people: &[Person]) -> Option<V3> {
    let far = |p: &Person| length(sub(p.pos, c.pos));
    people.iter().find(|p| far(p) < if p.hand == block::TORCH { TORCH } else { SHY }).map(|p| p.pos)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn prowl(c: &mut Creature, world: &World, people: &[Person], others: Others, litter: &[(block::Id, V3)], dark: bool, random: &mut Random, deeds: &mut Vec<Deed>, fights: &mut Vec<(u32, f32, V3)>, dt: f32) -> Wish {
    c.farm.lying = false;
    c.wary.flees -= dt;
    let hit = c.hurt < dt * 1.5;
    if hit {
        // Somebody who strikes from close by is bitten back.
        if let Some((who, _)) = nearest(people, c.pos, |p| p.mortal).filter(|n| n.1 < 1.9 && c.mind.strike <= 0.0) {
            c.mind.strike = 1.5;
            deeds.push(Deed::Strike { person: who.id, damage: BITE, from: c.pos, by: c.species });
        }
    }
    let from = scare(c, people).or_else(|| hit.then(|| nearest(people, c.pos, |_| true).map(|n| n.0.pos)).flatten());
    if let Some(from) = from {
        if c.wary.flees <= 0.0 {
            c.mind.way.clear();
        }
        (c.wary.flees, c.wary.from) = (RUNS, from);
    }
    if c.wary.flees > 0.0 {
        return wild::away(c, world, dt);
    }
    if hungry(c) {
        let near = |pos: V3| length(sub(pos, c.pos));
        let bait = litter.iter().filter(|l| l.0 == block::MEAT).map(|l| (l.1, near(l.1))).filter(|b| b.1 < SMELLS).min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((pos, far)) = bait {
            if far < EATS * 0.7 {
                c.mind.way.clear();
                return Wish { look: Some(sub(pos, c.pos)), ..Wish::default() };
            }
            return go(c, world, cell(add(pos, [0.0, 0.2, 0.0])), 0, 1.0, dt);
        }
        if let Some((who, far)) = nearest(people, c.pos, |p| p.hand == block::MEAT).filter(|n| n.1 < FOLLOWS) {
            if far > BEHIND + 1.5 {
                return go(c, world, cell(add(who.pos, [0.0, 0.2, 0.0])), 2, if far > BEHIND * 2.0 { 1.5 } else { 0.8 }, dt);
            }
            c.mind.way.clear();
            return Wish { look: Some(sub(who.pos, c.pos)), ..Wish::default() };
        }
        if let Some(wish) = hunt(c, world, others, dark, fights, dt) {
            return wish;
        }
    }
    // The one that has been there the longest leads.
    let leads = others.iter().filter(|o| o.1 == Species::Wolf && length(sub(o.2, c.pos)) < 60.0).min_by_key(|o| o.0);
    if let Some(&(_, _, pos)) = leads.filter(|o| o.0 != c.id && length(sub(o.2, c.pos)) > 7.0) {
        return go(c, world, cell(add(pos, [0.0, 0.2, 0.0])), 2, 0.8, dt);
    }
    // By day they sleep, like others do at night.
    graze(c, world, &[], &[], !dark, random, deeds, dt)
}

/// Choose the closest prey outside of any light, and run it down.
fn hunt(c: &mut Creature, world: &World, others: Others, dark: bool, fights: &mut Vec<(u32, f32, V3)>, dt: f32) -> Option<Wish> {
    if !dark {
        return None;
    }
    if c.mind.work <= 0.0 {
        c.mind.work = 0.8 + (c.id % 5) as f32 * 0.07;
        let mut near: Vec<_> = others.iter().filter(|o| is_prey(o.1)).map(|o| (o.0, o.2, length(sub(o.2, c.pos)))).filter(|p| p.2 < SEES).collect();
        near.sort_by(|a, b| a.2.total_cmp(&b.2));
        // What stands in the light is safe from them.
        c.mind.prey = near.into_iter().take(6).find(|p| !lit(world, cell(add(p.1, [0.0, 0.5, 0.0])))).map(|p| p.0);
    }
    let prey = c.mind.prey?;
    let Some(&(_, _, pos)) = others.iter().find(|o| o.0 == prey) else {
        c.mind.prey = None;
        return None;
    };
    let to = sub(pos, c.pos);
    let far = length(to);
    if far < 1.7 {
        if c.mind.strike <= 0.0 {
            c.mind.strike = 1.2;
            c.farm.full = (c.farm.full.max(0.0) + TASTE * 0.35).min(FULL);
            fights.push((prey, BITE, c.pos));
        }
        return Some(Wish { look: Some(to), ..Wish::default() });
    }
    // First they creep up, then they run.
    let pace = if far > 15.0 { 0.75 } else { 1.7 };
    if far < 3.0 && to[1].abs() < 0.6 {
        return Some(Wish { go: scale(normalize([to[0], 0.0, to[2]]), pace), jump: false, look: Some(to) });
    }
    Some(go(c, world, cell(add(pos, [0.0, 0.2, 0.0])), 1, pace, dt))
}

/// The wolf an animal runs from.
pub(super) fn threat(c: &Creature, others: Others) -> Option<V3> {
    if !is_prey(c.species) {
        return None;
    }
    others.iter().filter(|o| o.1 == Species::Wolf).map(|o| o.2).find(|p| length(sub(*p, c.pos)) < 9.0)
}

/// Ground of the cold: they come down from there at night.
pub(super) fn cold(world: &World, [x, y, z]: Cell, winter: bool) -> bool {
    winter || world.get_block(x, y - 1, z) == block::SNOW
}

impl Life {
    /// Wolves of a pack around a place, all of them hungry.
    pub fn pack(&mut self, world: &World, at: Cell, count: usize, errand: Option<Errand>) -> usize {
        let spots = [(0, 0), (2, 1), (-2, 1), (1, -2), (-1, 3), (3, -1), (-3, -2)];
        let mut there = 0;
        for (dx, dz) in spots {
            let (x, z) = (at[0] + dx, at[2] + dz);
            let Some(y) = super::ground(world, x, z).filter(|y| (y - at[1]).abs() < 6 && there < count) else { continue };
            let c = self.add(Species::Wolf, [x as f32 + 0.5, y as f32, z as f32 + 0.5]);
            c.mind.errand = errand;
            there += 1;
        }
        there
    }

    /// Hungry wolves with their mouth at some meat, and what one of them does
    /// with it.
    pub fn at_meat(&self) -> Vec<(u32, V3)> {
        let meat = || self.litter.iter().filter(|l| l.0 == block::MEAT);
        let wolves = self.creatures.iter().filter(|c| c.species == Species::Wolf && !c.is_down() && c.wary.flees <= 0.0 && hungry(c));
        wolves.filter(|c| meat().any(|m| length(sub(m.1, c.pos)) < EATS)).map(|c| (c.id, c.pos)).collect()
    }

    pub fn fed(&mut self, id: u32) {
        if let Some(c) = self.creatures.iter_mut().find(|c| c.id == id) {
            // Some seconds of chewing.
            c.mind.rest = 3.0;
            c.farm.full = if c.mind.errand.is_some() { FULL * 0.3 + AGAIN } else { FULL };
        }
    }
}
