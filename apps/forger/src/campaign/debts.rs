//! Salt without a stamp: at night it goes to a back door in a village that
//! is guarded. Whoever is seen by a guard loses the load.

use super::Campaign;
use super::stage::{line, place, nearby, Stage};
use alloc::vec::Vec;

use crate::land::Lines;
use crate::block;
use crate::life::errand::Errand;
use crate::life::{ground, path, Species};
use crate::math::*;
use crate::physics::Cell;
use crate::clock;
use crate::sim::middle;
use crate::story::tasks::Need;
use crate::world::World;

/// The village at whose edge the door is, and what one load is.
pub const STOP: i32 = 5;
pub const LOAD: u16 = 10;
/// Blocks from the well to the door, and from the door to where guards turn.
const EDGE: i32 = 17;
const BEAT: i32 = 9;
const NAMES: [u8; 2] = [9, 12];
/// From here on the guards are in the land.
const AWAKE: f32 = 60.0;
const DOOR: f32 = 2.5;
/// Seconds it takes to unload, and until the door opens again.
const UNLOADS: f32 = 1.2;
const RESTS: f32 = 40.0;
/// Time to get away after having been seen, before the guards are back.
const GRACE: f32 = 12.0;

#[derive(Default)]
pub struct Debts {
    /// Where the salt goes, as soon as the land around it is there.
    pub door: Option<Cell>,
    /// Loads since the story looked.
    pub runs: u16,
    unload: f32,
    rest: f32,
    /// The guards went off with somebody's salt.
    seen: bool,
    told: bool,
}

/// Where guards walk: along the door and across the way to it.
fn beats(world: &World, [x, y, z]: Cell) -> Vec<(Cell, Cell)> {
    let at = |a: i32, b: i32| ground(world, x + a, z + b).filter(|h| (h - y).abs() <= 4).map(|h| [x + a, h, z + b]);
    let ways = [((-BEAT, 3), (BEAT, 3)), ((3, -BEAT), (3, BEAT)), ((-BEAT, -3), (BEAT, -3)), ((-3, -BEAT), (-3, BEAT))];
    let walks = |(a, b): &(Cell, Cell)| path::find(world, *a, *b, 1, 2).last().is_some_and(|end| (0..3).all(|i| (end[i] - b[i]).abs() <= 1));
    ways.into_iter().filter_map(|(a, b)| Some((at(a.0, a.1)?, at(b.0, b.1)?))).filter(walks).take(NAMES.len()).collect()
}

/// A free spot at the edge of the village that somebody can walk to.
fn door(world: &World, [wx, wy, wz]: Cell) -> Option<Cell> {
    let around = [(EDGE, 0), (-EDGE, 0), (0, EDGE), (0, -EDGE), (EDGE, 9), (-EDGE, 9), (9, EDGE), (9, -EDGE), (EDGE, -9), (-EDGE, -9), (-9, EDGE), (-9, -EDGE)];
    let spots = || around.into_iter().filter_map(|(a, b)| {
        let (x, z) = (wx + a, wz + b);
        let y = ground(world, x, z).filter(|y| world.is_loaded(x, z) && (y - wy).abs() <= 6)?;
        Some([x, y, z])
    });
    // Where the land leaves no room for all guards, fewer have to do.
    (0..=NAMES.len()).rev().find_map(|n| spots().find(|at| beats(world, *at).len() >= n))
}

impl Debts {
    /// Nobody opens now.
    pub fn shut(&self) -> bool {
        self.rest > 0.0
    }
}

/// Where players are looked for.
pub fn places(c: &Campaign, lines: &Lines) -> Vec<[i32; 2]> {
    c.debts.door.or_else(|| lines.village(STOP)).map(|p| [p[0], p[2]]).into_iter().collect()
}

pub fn tick(s: &mut Stage, dt: f32) {
    let at = place(s);
    let dark = crate::rest::dark(clock::hour(crate::outside::uptime()));
    let sim = &mut *s.sim;
    let (world, life) = (&sim.world, &mut sim.life);
    let Some(c) = &mut s.campaign else { return };
    let d = &mut c.debts;
    let guards = |e: Option<Errand>| matches!(e, Some(Errand::Paces(..) | Errand::Halts));
    if !dark || !c.story.open().any(|t| t.needs.iter().any(|n| matches!(n, Need::Smuggle(_)))) {
        life.creatures.retain(|m| !guards(m.mind.errand));
        (d.unload, d.told) = (0.0, false);
        return;
    }
    if d.door.is_none() {
        let Some(well) = world.lines.village(STOP) else { return };
        if length(sub(middle(well), at)) < AWAKE && world.is_loaded(well[0], well[2]) {
            d.door = door(world, well);
            crate::outside::note(format_args!("forger: debts door {:?}", d.door));
        }
    }
    let Some(spot) = d.door else { return };
    let far = length(sub(middle(spot), at));
    d.rest = (d.rest - dt).max(0.0);
    if far > AWAKE {
        d.told = false;
        return;
    }
    let caught = life.creatures.iter().any(|m| m.mind.errand == Some(Errand::Halts));
    if caught {
        // They go on with their round.
        life.creatures.retain(|m| !guards(m.mind.errand));
    }
    let there = life.creatures.iter().filter(|m| guards(m.mind.errand)).count();
    if there == 0 && world.is_loaded(spot[0], spot[2]) && !caught && d.rest <= RESTS - GRACE && (far > 9.0 || d.seen) {
        d.seen = false;
        for ((a, b), name) in beats(world, spot).into_iter().zip(NAMES) {
            let new = life.add(Species::Villager, [a[0] as f32 + 0.5, a[1] as f32, a[2] as f32 + 0.5]);
            new.master = name as u32;
            new.mind.errand = Some(Errand::Paces(a, b));
        }
    }
    let has = s.inventory.count(block::SALT) >= LOAD;
    let mut words = None;
    if caught {
        (d.unload, d.rest, d.seen) = (0.0, RESTS, true);
        words = Some(if has {
            s.inventory.trade((block::SALT, LOAD), (block::AIR, 0));
            line("Halt! The guards have seen you and keep the salt.")
        } else {
            line("Halt! The guards have seen you, but you carry nothing.")
        });
    } else if far < DOOR && has && d.rest <= 0.0 {
        d.unload += dt;
        if d.unload >= UNLOADS && s.inventory.trade((block::SALT, LOAD), (block::AIR, 0)) {
            (d.unload, d.rest) = (0.0, RESTS);
            d.runs += 1;
            words = Some(line("The door opens a crack, and the salt is gone. Nobody has seen you."));
        }
    } else {
        d.unload = 0.0;
        if !d.told && far < 34.0 {
            d.told = true;
            words = Some(line("Guards with lanterns. Stay out of their sight, behind walls and at their backs."));
        }
    }
    if let Some(words) = words {
        nearby(s, words);
    }
}
