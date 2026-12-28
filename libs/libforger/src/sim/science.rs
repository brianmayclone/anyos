//! What people have found out together, and what they do on the way: their
//! deeds are counted here, for the desk in `research.rs`. Glowing stone is
//! hidden in the rock of every world and shows itself beside a mine.

use alloc::collections::{BTreeMap, BTreeSet};

use crate::block;
use crate::lab::{Stuff, REACTIONS};
use crate::land::{dice, unit};
use crate::life::Person;
use crate::math::*;
use crate::physics::{step, Cell, SIDES};
use crate::reactor::Alarm;
use crate::research::{Deed, Research, DEEDS};
use crate::world::World;

/// Seconds of one hour of the world.
pub const HOUR: f32 = 50.0;
/// Glowing stone lies no higher than this.
const DEEP: i32 = 24;
/// Edge of a lump of it, and one of how many lumps of rock it is.
const LUMP: i32 = 4;
const RARE: u32 = 400;
/// How far a counter finds it through the rock.
pub const SENSES: f32 = 9.0;

#[derive(Default, Clone)]
pub struct Science {
    pub research: Research,
    /// One bit for every substance somebody has made.
    pub made: u32,
    pub visited: BTreeSet<Cell>,
    /// Parts of a deed that do not count yet.
    rest: [f32; DEEDS],
}

fn rich(seed: u32, lump: Cell) -> bool {
    lump[1] >= 0 && lump[1] * LUMP < DEEP && dice(seed ^ (lump[1] as u32).wrapping_mul(0x9E37), lump[0], lump[2], 77) % RARE == 0
}

/// Whether this cell of untouched rock holds glowing stone.
pub fn glows(seed: u32, at: Cell) -> bool {
    rich(seed, at.map(|v| v.div_euclid(LUMP))) && unit(dice(seed ^ at[1] as u32, at[0], at[2], 78)) < 0.6
}

/// How strongly hidden stone is felt, from 0 to 1.
pub fn sense(world: &World, pos: V3) -> f32 {
    let here = cell(pos).map(|v| v.div_euclid(LUMP));
    let around = || -3..=3;
    let mut best = 0.0f32;
    for (x, z) in around().flat_map(|x| around().map(move |z| (x, z))) {
        for y in around() {
            let lump = step(here, [x, y, z]);
            if rich(world.seed, lump) {
                let middle = lump.map(|v| (v * LUMP + LUMP / 2) as f32);
                best = best.max(1.0 - length(sub(middle, pos)) / SENSES);
            }
        }
    }
    best
}

/// Rock beside a cell that was dug shows what it is.
pub fn reveal(world: &mut World, at: Cell) {
    if at[1] > DEEP {
        return;
    }
    for side in SIDES {
        let [x, y, z] = step(at, side);
        if matches!(world.get_block(x, y, z), block::STONE | block::LIMESTONE) && !world.modifications.contains_key(&(x, y, z)) && glows(world.seed, [x, y, z]) {
            world.set_block(x, y, z, block::PITCH);
        }
    }
}

impl Science {
    /// Count a part of a deed, whole ones go into the book.
    fn count(&mut self, deed: Deed, part: f32) {
        let rest = &mut self.rest[deed as usize];
        *rest += part;
        let whole = *rest as u32;
        *rest -= whole as f32;
        self.research.add(deed, whole);
    }

    /// Somebody has taken this out of a flask. Only what reacted counts, and
    /// what comes from spiders is no way around the minerals.
    pub fn took(&mut self, goods: &[(block::Id, u16)]) {
        for (id, _) in goods {
            let made = Stuff::of(*id).filter(|s| !matches!(s, Stuff::Chitin | Stuff::Gel) && REACTIONS.iter().any(|r| r.gives.iter().any(|g| g.0 == *s)));
            self.made |= made.map_or(0, |s| 1 << s as u32);
        }
        self.research.reach(Deed::Substances, self.made.count_ones());
    }

    /// `steam` is the speed of the engines somebody drives.
    pub fn step(&mut self, world: &World, people: &[Person], steam: f32, reactors: &super::plant::Reactors, supplied: f32, dt: f32) {
        self.count(Deed::SteamWay, steam * dt / 1000.0);
        if !world.lamps.is_empty() {
            self.count(Deed::PowerHours, dt / HOUR);
        }
        if reactors.units.values().any(|u| u.core.flux > 0.2 && u.out.power > 100.0 && u.core.alarm() == Alarm::Quiet) {
            self.count(Deed::QuietMinutes, dt / 60.0);
        }
        self.count(Deed::Supplied, supplied / 1000.0 * dt / HOUR);
        for p in people {
            let [x, y, z] = cell(p.pos);
            self.research.reach(Deed::Depth, (world.height(x, z) - y).max(0) as u32);
            if let Some(site) = world.village(x, z).filter(|s| s.reach(x, z) > 0.9) {
                if self.visited.insert(site.pos) {
                    self.research.reach(Deed::Villages, self.visited.len() as u32);
                }
            }
        }
    }
}

/// Lanterns of villages change to electric light and go dark with the line.
#[derive(Default)]
pub struct Streets {
    /// What the lanterns of a village show.
    lit: BTreeMap<Cell, bool>,
    wait: f32,
}

impl Streets {
    /// Hand the villages what their connections get. Returns kilowatts.
    pub fn step(&mut self, world: &mut World, served: &BTreeMap<Cell, f32>, dt: f32) -> f32 {
        self.wait -= dt;
        if self.wait <= 0.0 {
            self.wait = 1.0;
            let mut towns: BTreeMap<Cell, f32> = BTreeMap::new();
            for (at, share) in served {
                if let Some((site, _)) = crate::circuit::town(world, *at) {
                    let best = towns.entry(site).or_insert(0.0);
                    *best = best.max(*share);
                }
            }
            for site in self.lit.keys() {
                towns.entry(*site).or_insert(0.0);
            }
            world.towns = towns;
            for (site, share) in world.towns.clone() {
                let on = share >= crate::world::ENOUGH;
                let known = [-26, 26].into_iter().all(|dx| [-26, 26].into_iter().all(|dz| world.is_loaded(site[0] + dx, site[2] + dz)));
                if known && self.lit.get(&site).copied().unwrap_or(false) != on {
                    self.lit.insert(site, on);
                    switch(world, site, on);
                }
            }
        }
        world.towns.iter().filter_map(|(site, share)| crate::circuit::town(world, *site).map(|t| t.1 * share)).sum()
    }
}

fn switch(world: &mut World, [x, y, z]: Cell, on: bool) {
    for (dx, dz) in (-26..=26).flat_map(|dx| (-26..=26).map(move |dz| (dx, dz))) {
        for up in 1..=5 {
            let at = [x + dx, y + up, z + dz];
            let id = world.get_block(at[0], at[1], at[2]);
            let goes = if on { matches!(id, block::TORCH | block::TORCH_OUT | block::LAMP) } else { id == block::LAMP_ON };
            if goes && crate::circuit::lantern(world, at) {
                world.set_block(at[0], at[1], at[2], if on { block::LAMP_ON } else { block::LAMP });
            }
        }
    }
}
