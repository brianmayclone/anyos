//! Nuclear plants: finds what is built around every core, lets the rules of
//! `reactor.rs` run, and hands the power to the turbines. Nothing has to be
//! joined by pipes, but everything has to stand close to the core.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::block;
use crate::circuit::live;
use crate::math::*;
use crate::physics::{step, Cell, SIDES};
use crate::reactor::{Alarm, Core, Plant, Yield};
use crate::world::World;

/// Blocks around the core in which its parts stand.
pub const ROOM: i32 = 5;
/// Pumps for the full flow, and the heat one turbine takes.
pub const PUMPS: u8 = 4;
const TURBINE: f32 = 800.0;
/// Share of a full core in one rod of fuel.
const ROD: f32 = 0.25;
/// Seconds the rods need for their whole way.
const TRAVEL: f32 = 8.0;
/// Directions in which the hull is looked for, and how far.
const LOOKS: usize = 62;
const FAR: usize = 18;
/// What a hull of anything but concrete is worth.
const ROCK: f32 = 0.7;

/// One core with what belongs to it.
#[derive(Clone, PartialEq, Debug)]
pub struct Unit {
    pub core: Core,
    pub plant: Plant,
    pub out: Yield,
    /// Where the rods are to go.
    pub wish: f32,
    /// Pumps in the water, and how many of them have power.
    pub pumps: [u8; 2],
    pub turbines: u8,
}

impl Unit {
    pub fn new(core: Core) -> Self {
        let plant = Plant { flow: 0.0, turbines: 0.0, hull: 0.0, guard: false };
        Unit { wish: core.rods, core, plant, out: Yield::default(), pumps: [0; 2], turbines: 0 }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sign {
    /// The rods fell by themselves.
    Stopped(Cell),
    /// Something has got worse.
    Warns(Cell, Alarm),
    Melts(Cell),
}

#[derive(Default)]
pub struct Reactors {
    pub units: BTreeMap<Cell, Unit>,
    wait: f32,
}

impl Reactors {
    /// The core a panel belongs to.
    pub fn of(&self, panel: Cell) -> Option<Cell> {
        let far = |c: &Cell| (0..3).map(|i| (c[i] - panel[i]).pow(2)).sum::<i32>();
        self.units.keys().copied().filter(|c| (0..3).all(|i| (c[i] - panel[i]).abs() <= ROOM * 2)).min_by_key(far)
    }

    /// Tell the rods of a core where to go, 1 is all the way in.
    pub fn rods(&mut self, core: Cell, wish: f32) {
        if let Some(u) = self.units.get_mut(&core) {
            u.wish = wish.clamp(0.0, 1.0);
        }
    }

    /// Put a rod of fuel in. False if there is no room for it.
    pub fn load(&mut self, world: &World, at: Cell) -> bool {
        if !matches!(world.get_block(at[0], at[1], at[2]), block::CORE | block::CORE_ON) {
            return false;
        }
        let core = &mut self.units.entry(at).or_insert_with(empty).core;
        let fits = core.fuel <= 1.0 - ROD + 0.01 && core.damage < 1.0;
        if fits {
            core.fuel = (core.fuel + ROD).min(1.0);
        }
        fits
    }

    /// Radiation at a place, 1 is deadly within a minute.
    pub fn rays(&self, pos: V3) -> f32 {
        self.units.iter().map(|(c, u)| {
            let far = length(sub(pos, super::middle(*c))) / 4.0;
            if far > 15.0 { 0.0 } else { u.out.rays / (1.0 + far * far) }
        }).sum()
    }

    pub fn step(&mut self, world: &mut World, dt: f32) -> Vec<Sign> {
        let mut signs = Vec::new();
        if world.cores.is_empty() && self.units.is_empty() {
            return signs;
        }
        self.units.retain(|c, _| world.cores.contains(c));
        self.wait -= dt;
        let look = self.wait <= 0.0;
        if look {
            self.wait = 1.0;
            for &cell in &world.cores {
                let molten = crate::circuit::at(world, cell) == block::MELT;
                self.units.entry(cell).or_insert_with(|| if molten { Unit::new(Core { damage: 1.0, ..empty().core }) } else { empty() });
            }
        }
        let mut now = BTreeMap::new();
        for (&cell, u) in &mut self.units {
            let mut turbines = Vec::new();
            if look {
                // Far away it goes on as somebody left it.
                if world.is_loaded(cell[0], cell[2]) && world.is_loaded(cell[0] - ROOM, cell[2] - ROOM) && world.is_loaded(cell[0] + ROOM, cell[2] + ROOM) {
                    turbines = survey(world, cell, u);
                } else {
                    turbines.extend(world.power.keys().copied().filter(|t| within(cell, *t)));
                }
            }
            let before = u.core.alarm();
            u.core.rods += (u.wish - u.core.rods).clamp(-dt / TRAVEL, dt / TRAVEL);
            u.out = u.core.step(&u.plant, dt);
            if u.out.stopped {
                u.wish = 1.0;
                signs.push(Sign::Stopped(cell));
            }
            let after = u.core.alarm();
            if after as u8 > before as u8 {
                signs.push(if after == Alarm::Molten { Sign::Melts(cell) } else { Sign::Warns(cell, after) });
            }
            if look {
                let each = u.out.power / turbines.len().max(1) as f32;
                for t in turbines {
                    *now.entry(t).or_insert(0.0) += each;
                }
                let id = crate::circuit::at(world, cell);
                let glows = if u.core.damage >= 1.0 { block::MELT } else if u.core.flux > 0.02 { block::CORE_ON } else { block::CORE };
                if id != glows {
                    world.set_block(cell[0], cell[1], cell[2], glows);
                }
            }
        }
        if look {
            // Lines look again when that changes something for them.
            for t in now.keys().chain(world.power.keys()).copied().collect::<Vec<_>>() {
                let (old, new) = (world.power.get(&t).copied().unwrap_or(0.0), now.get(&t).copied().unwrap_or(0.0));
                if (old - new).abs() > (old.max(new) * 0.04).max(0.5) {
                    world.sparks.push(t);
                } else if let Some(n) = now.get_mut(&t) {
                    *n = old;
                }
            }
            world.power = now;
        }
        signs
    }
}

fn empty() -> Unit {
    Unit::new(Core { fuel: 0.0, ..Core::fresh() })
}

fn within(core: Cell, at: Cell) -> bool {
    (0..3).all(|i| (core[i] - at[i]).abs() <= ROOM)
}

/// Look at everything around a core. Its turbines come out.
fn survey(world: &World, core: Cell, u: &mut Unit) -> Vec<Cell> {
    let (mut pumps, mut run, mut guard, mut turbines) = (0u8, 0u8, false, Vec::new());
    let span = -ROOM..=ROOM;
    for y in span.clone() {
        for (x, z) in span.clone().flat_map(|x| span.clone().map(move |z| (x, z))) {
            let at = step(core, [x, y, z]);
            match world.get_block(at[0], at[1], at[2]) {
                block::TURBINE => turbines.push(at),
                block::GUARD => guard = true,
                block::PUMP => {
                    let next = |s: &Cell| step(at, *s);
                    if SIDES.iter().map(next).any(|[x, y, z]| world.get_block(x, y, z) == block::WATER) {
                        pumps = pumps.saturating_add(1);
                        run = run.saturating_add(SIDES.iter().any(|s| live(world, next(s), at)) as u8);
                    }
                }
                _ => {}
            }
        }
    }
    u.pumps = [pumps, run];
    u.turbines = turbines.len().min(255) as u8;
    u.plant = Plant { flow: (run as f32 / PUMPS as f32).min(1.0), turbines: turbines.len() as f32 * TURBINE, hull: hull(world, core), guard };
    turbines
}

/// Whether somebody at `eye` sees a core, through water and glass too.
pub fn seen_from(world: &World, core: Cell, eye: V3) -> bool {
    let from = super::middle(core);
    let way = sub(eye, from);
    let steps = (length(way) / 0.2) as i32 + 1;
    (0..steps).map(|i| cell(add(from, scale(way, i as f32 / steps as f32)))).filter(|c| *c != core).all(|[x, y, z]| {
        let id = world.get_block(x, y, z);
        !block::is_solid(id) || block::is_transparent(id) || block::is_shaped(id)
    })
}

/// How much of the core cannot be seen from outside.
fn hull(world: &World, core: Cell) -> f32 {
    let from = super::middle(core);
    let closed = |i: usize| {
        // Even all around, along a spiral.
        let up = 1.0 - (i as f32 + 0.5) * 2.0 / LOOKS as f32;
        let (s, c) = sin_cos(i as f32 * 2.399_963);
        let round = sqrt(1.0 - up * up);
        let way = scale([c * round, up, s * round], 0.6);
        for k in 2..FAR {
            let [x, y, z] = cell(add(from, scale(way, k as f32)));
            match world.get_block(x, y, z) {
                block::CONCRETE => return 1.0,
                id if block::is_solid(id) && !block::is_shaped(id) && !block::is_transparent(id) => return ROCK,
                _ => {}
            }
        }
        0.0
    };
    (0..LOOKS).map(closed).sum::<f32>() / LOOKS as f32
}
