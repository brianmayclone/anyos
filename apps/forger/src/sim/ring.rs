//! Tokamaks in the world: finds the ring of vessels around a heart and all
//! that belongs to it, lets the rules of `tokamak.rs` run and hands the power
//! to the turbines. Stills take heavy water out of rivers and lakes.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::turbines::{self, Given};
use crate::block;
use crate::circuit::live;
use crate::math::*;
use crate::physics::bodies::Bodies;
use crate::physics::{step, Cell, SIDES};
use crate::tokamak::{Build, Event, Ring, Wish, Yield};
pub use crate::tokamak::{COILS, TUBE};
use crate::world::World;

/// Blocks around the heart in which the other parts stand.
pub const ROOM: i32 = 8;
/// For the full cold and the full flow of water.
pub const COOLERS: u8 = 4;
pub const PUMPS: u8 = 8;
/// Kilowatts of one heater.
pub const HEATER: f32 = 250.0;
const TURBINE: f32 = 800.0;
/// Share of the tank in one flask, and of the wall one ingot mends.
const FLASK: f32 = 0.125;
const MENDS: f32 = 0.1;
/// Seconds a still needs for a flask, and how many may lie beside it.
const DRIPS: f32 = 45.0;
const LIE: usize = 4;

/// What stands there, and how much of it has power.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Parts {
    pub vessels: u8,
    pub coils: u8,
    pub coolers: [u8; 2],
    pub heaters: [u8; 2],
    pub pumps: [u8; 2],
    pub turbines: u8,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Unit {
    pub ring: Ring,
    pub wish: Wish,
    pub parts: Parts,
    pub out: Yield,
    /// Counts what has happened, and what it was at last.
    pub news: (u8, Option<Event>),
}

impl Unit {
    pub fn new(ring: Ring, wish: Wish) -> Self {
        Unit { ring, wish, parts: Parts::default(), out: Yield::default(), news: (0, None) }
    }

    pub fn build(&self) -> Build {
        let part = |has: u8, all: usize| has as f32 / all as f32;
        let p = &self.parts;
        Build {
            vessel: part(p.vessels, TUBE.len()),
            coils: part(p.coils, COILS),
            cooling: part(p.coolers[1], COOLERS as usize),
            heaters: p.heaters[1] as f32 * HEATER,
            flow: part(p.pumps[1], PUMPS as usize),
            turbines: p.turbines as f32 * TURBINE,
        }
    }

    /// How bright the gas shines, from 0 to 1.
    pub fn glow(&self) -> f32 {
        (self.ring.heat / 80.0).min(1.0) * (self.ring.gas * 1.6).min(1.0)
    }
}

#[derive(Default)]
pub struct Rings {
    pub units: BTreeMap<Cell, Unit>,
    pub given: Given,
    /// Turbines, heaters and working coolers found at the last look.
    found: BTreeMap<Cell, [Vec<Cell>; 3]>,
    drips: BTreeMap<Cell, f32>,
    wait: f32,
}

impl Rings {
    /// The heart a panel belongs to.
    pub fn of(&self, panel: Cell) -> Option<Cell> {
        let far = |c: &Cell| (0..3).map(|i| (c[i] - panel[i]).pow(2)).sum::<i32>();
        self.units.keys().copied().filter(|c| (0..3).all(|i| (c[i] - panel[i]).abs() <= ROOM + 4)).min_by_key(far)
    }

    /// Coolers that work for a heart.
    pub fn coolers(&self, heart: &Cell) -> &[Cell] {
        self.found.get(heart).map_or(&[], |f| &f[2])
    }

    pub fn ask(&mut self, heart: Cell, wish: Wish) {
        if let Some(u) = self.units.get_mut(&heart) {
            u.wish = Wish { field: wish.field.clamp(0.0, 1.0), gas: wish.gas.clamp(0.0, 1.0), heating: wish.heating.clamp(0.0, 1.0) };
        }
    }

    /// Fill in heavy water or mend the wall with iron. False if there is no
    /// need for it.
    pub fn load(&mut self, world: &World, at: Cell, hand: block::Id) -> bool {
        if block::item(world.get_block(at[0], at[1], at[2])) != block::HEART {
            return false;
        }
        let ring = &mut self.units.entry(at).or_insert_with(|| Unit::new(Ring::new(), Wish::default())).ring;
        match hand {
            block::DROPS if ring.fuel <= 1.0 - FLASK + 0.01 => ring.fuel = (ring.fuel + FLASK).min(1.0),
            block::IRON if ring.wear > 0.0 => ring.wear = (ring.wear - MENDS).max(0.0),
            _ => return false,
        }
        true
    }

    /// Everything that has just happened comes out.
    pub fn step(&mut self, world: &mut World, bodies: &mut Bodies, dt: f32) -> Vec<(Cell, Event)> {
        self.wait -= dt;
        let look = self.wait <= 0.0;
        if look {
            self.wait = 1.0;
            self.distil(world, bodies);
        }
        let mut news = Vec::new();
        if world.rings.is_empty() && self.units.is_empty() {
            return news;
        }
        let (units, found) = (&mut self.units, &mut self.found);
        units.retain(|c, _| world.rings.contains(c));
        found.retain(|c, _| world.rings.contains(c));
        for &cell in world.rings.iter().filter(|_| look) {
            units.entry(cell).or_insert_with(|| Unit::new(Ring::new(), Wish::default()));
        }
        for (&cell, u) in units.iter_mut() {
            // Far away it goes on as somebody left it.
            let near = [-ROOM, ROOM].into_iter().all(|x| [-ROOM, ROOM].into_iter().all(|z| world.is_loaded(cell[0] + x, cell[2] + z)));
            if look && near {
                let (parts, places) = survey(world, cell);
                u.parts = parts;
                found.insert(cell, places);
            }
            let build = u.build();
            u.out = u.ring.step(&mut u.wish, &build, dt);
            if let Some(event) = u.out.event {
                u.news = (u.news.0.wrapping_add(1), Some(event));
                news.push((cell, event));
            }
            let shines = if u.glow() > 0.1 { block::HEART_ON } else { block::HEART };
            if look && crate::circuit::at(world, cell) != shines {
                world.set_block(cell[0], cell[1], cell[2], shines);
            }
        }
        if look {
            self.given.clear();
            let mut draws = BTreeMap::new();
            for (cell, [turbines, heaters, _]) in &self.found {
                let u = &self.units[cell];
                turbines::share(&mut self.given, turbines, u.out.power);
                draws.extend(heaters.iter().map(|h| (*h, HEATER * u.wish.heating)));
            }
            for h in draws.keys().chain(world.draws.keys()) {
                if draws.get(h) != world.draws.get(h) {
                    world.sparks.push(*h);
                }
            }
            world.draws = draws;
        }
        news
    }

    /// Stills with power beside water fill their flasks.
    fn distil(&mut self, world: &World, bodies: &mut Bodies) {
        self.drips.retain(|c, _| world.stills.contains(c));
        for &cell in &world.stills {
            if !runs(world, cell) || !wet(world, cell) {
                continue;
            }
            let time = self.drips.entry(cell).or_insert(0.0);
            *time += 1.0;
            let out = add(super::middle(cell), [0.0, 0.8, 0.0]);
            if *time >= DRIPS && bodies.lying().filter(|(id, p)| *id == block::DROPS && length(sub(*p, out)) < 3.0).count() < LIE {
                *time = 0.0;
                bodies.drop_item(block::DROPS, out);
            }
        }
    }
}

fn wet(world: &World, at: Cell) -> bool {
    SIDES.iter().map(|s| step(at, *s)).any(|[x, y, z]| world.get_block(x, y, z) == block::WATER)
}

/// Whether a part has power from a cable beside it.
pub fn runs(world: &World, at: Cell) -> bool {
    SIDES.iter().any(|s| live(world, step(at, *s), at))
}

/// Look at everything around a heart. The places of turbines, heaters and
/// working coolers come out too.
fn survey(world: &World, heart: Cell) -> (Parts, [Vec<Cell>; 3]) {
    let get = |[x, y, z]: Cell| world.get_block(x, y, z);
    let mut p = Parts::default();
    for (i, (x, z)) in TUBE.into_iter().enumerate() {
        p.vessels += (get(step(heart, [x, 0, z])) == block::VESSEL) as u8;
        p.coils += (i % 2 == 0 && get(step(heart, [x, 1, z])) == block::COIL) as u8;
    }
    let (mut turbines, mut heaters, mut coolers) = (Vec::new(), Vec::new(), Vec::new());
    let span = -ROOM..=ROOM;
    for y in span.clone() {
        for (x, z) in span.clone().flat_map(|x| span.clone().map(move |z| (x, z))) {
            let at = step(heart, [x, y, z]);
            let count = match get(at) {
                block::TURBINE => {
                    turbines.push(at);
                    continue;
                }
                block::HEATER => {
                    heaters.push(at);
                    &mut p.heaters
                }
                block::COOLER => {
                    if runs(world, at) {
                        coolers.push(at);
                    }
                    &mut p.coolers
                }
                block::PUMP if wet(world, at) => &mut p.pumps,
                _ => continue,
            };
            count[0] = count[0].saturating_add(1);
            count[1] = count[1].saturating_add(runs(world, at) as u8);
        }
    }
    p.turbines = turbines.len().min(255) as u8;
    (p, [turbines, heaters, coolers])
}
