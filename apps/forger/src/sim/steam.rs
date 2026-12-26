//! Coal power stations: finds the chimney, the water and the turbines of
//! every boiler, and lets the rules of `firebox.rs` run. Coal comes from the
//! hand, or from a belt that ends at the boiler or passes it.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::firebox::{Around, Firebox, BUNKER};
use super::plant::ROOM;
use super::turbines::{self, Given};
use crate::block;
use crate::circuit::live;
use crate::math::*;
use crate::physics::bodies::{Bodies, Kind};
use crate::physics::{step, Cell, SIDES};
use crate::world::World;

/// Blocks of a chimney for all the air a fire can use, and the highest one.
pub const HIGH: u8 = 12;
const TALLEST: i32 = 48;
/// Heat one turbine takes.
const TURBINE: f32 = 800.0;
/// How close to the middle of a boiler a belt has to bring the coal.
const REACH: f32 = 1.15;

/// The way of the smoke.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Flue {
    pub high: u8,
    /// Something lies on top of it.
    pub shut: bool,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Unit {
    pub fire: Firebox,
    pub around: Around,
    pub flue: Flue,
    /// Electricity in kilowatts.
    pub power: f32,
}

impl Unit {
    pub fn new(fire: Firebox) -> Self {
        Self { fire, ..Self::default() }
    }
}

#[derive(Default)]
pub struct Boilers {
    pub units: BTreeMap<Cell, Unit>,
    pub given: Given,
    /// Pieces of coal belts have brought since the story looked.
    pub fed: u16,
    wait: f32,
}

impl Boilers {
    /// Put coal in. Returns how many pieces fit.
    pub fn stoke(&mut self, at: Cell, pieces: u16) -> u16 {
        let fire = &mut self.units.entry(at).or_default().fire;
        let fits = pieces.min((BUNKER - fire.coal).max(0.0) as u16);
        fire.coal += fits as f32;
        fits
    }

    pub fn light(&mut self, at: Cell) -> bool {
        self.units.get_mut(&at).is_some_and(|u| u.fire.light())
    }

    /// Go on. Returns the boilers that have run dry.
    pub fn step(&mut self, world: &mut World, bodies: &mut Bodies, dt: f32) -> Vec<Cell> {
        let mut dry = Vec::new();
        if world.boilers.is_empty() && self.units.is_empty() {
            return dry;
        }
        self.units.retain(|at, u| {
            let stays = world.boilers.contains(at);
            if !stays {
                (0..u.fire.coal as usize).for_each(|_| bodies.drop_item(block::COAL_ORE, super::middle(*at)));
            }
            stays
        });
        self.wait -= dt;
        let look = self.wait <= 0.0;
        if look {
            self.wait = 1.0;
            world.boilers.iter().for_each(|at| {
                self.units.entry(*at).or_default();
            });
            self.survey(world);
        }
        for (&at, u) in &mut self.units {
            if u.fire.coal <= BUNKER - 1.0 && belted(world, at) {
                let n = swallow(bodies, at, (BUNKER - u.fire.coal) as usize);
                u.fire.coal += n as f32;
                self.fed = self.fed.saturating_add(n);
            }
            let (power, melts) = u.fire.step(&u.around, dt);
            u.power = power;
            if melts {
                dry.push(at);
            }
            let id = if u.fire.fire > 0.02 { block::BOILER_ON } else { block::BOILER };
            if look && crate::circuit::at(world, at) != id {
                world.set_block(at[0], at[1], at[2], id);
            }
        }
        dry
    }

    /// Look around every boiler. Boilers in reach of one turbine share it.
    fn survey(&mut self, world: &World) {
        let mut near: BTreeMap<Cell, Vec<Cell>> = BTreeMap::new();
        for (&at, u) in &mut self.units {
            // Far away it goes on as somebody left it.
            let known = [-ROOM, ROOM].iter().all(|a| [-ROOM, ROOM].iter().all(|b| world.is_loaded(at[0] + a, at[2] + b)));
            if !known {
                let within = |t: &Cell| (0..3).all(|i| (at[i] - t[i]).abs() <= ROOM);
                near.insert(at, self.given.keys().copied().filter(within).collect());
                continue;
            }
            u.flue = flue(world, at);
            u.around.draught = if u.flue.shut { 0.0 } else { u.flue.high as f32 / HIGH as f32 };
            let (turbines, water) = parts(world, at);
            u.around.water = water;
            near.insert(at, turbines);
        }
        let mut users: BTreeMap<Cell, f32> = BTreeMap::new();
        near.values().flatten().for_each(|t| *users.entry(*t).or_insert(0.0) += 1.0);
        self.given.clear();
        for (at, turbines) in &near {
            let Some(u) = self.units.get_mut(at) else { continue };
            u.around.turbines = turbines.iter().map(|t| TURBINE / users[t]).sum();
            turbines::share(&mut self.given, turbines, u.power);
        }
    }
}

/// The hollow above a boiler: open cells with walls on all four sides.
pub fn flue(world: &World, at: Cell) -> Flue {
    let wall = |[x, y, z]: Cell| {
        let id = world.get_block(x, y, z);
        block::is_solid(id) && !block::is_shaped(id) && !block::is_leaves(id)
    };
    let hollow = |h: i32| {
        let c = step(at, [0, h, 0]);
        world.get_block(c[0], c[1], c[2]) == block::AIR && crate::circuit::AHEAD.iter().all(|s| wall(step(c, *s)))
    };
    let high = (1..=TALLEST).take_while(|h| hollow(*h)).count();
    Flue { high: high as u8, shut: wall(step(at, [0, high as i32 + 1, 0])) }
}

/// Turbines around a boiler, and whether it gets water: from a pump in the
/// water that has power, or from a fountain that flows.
fn parts(world: &World, at: Cell) -> (Vec<Cell>, bool) {
    let (mut turbines, mut water) = (Vec::new(), false);
    let span = || -ROOM..=ROOM;
    for (x, y, z) in span().flat_map(|x| span().flat_map(move |y| span().map(move |z| (x, y, z)))) {
        let c = step(at, [x, y, z]);
        match world.get_block(c[0], c[1], c[2]) {
            block::TURBINE => turbines.push(c),
            block::TAP => water |= world.running.contains_key(&c),
            block::PUMP => {
                let sides = || SIDES.iter().map(|s| step(c, *s));
                water |= sides().any(|[x, y, z]| world.get_block(x, y, z) == block::WATER) && sides().any(|s| live(world, s, c));
            }
            _ => {}
        }
    }
    (turbines, water)
}

/// Whether a belt that runs is beside a boiler.
fn belted(world: &World, at: Cell) -> bool {
    SIDES.iter().any(|s| {
        let [x, y, z] = step(at, *s);
        // Coal lies on top of a belt, so the one a step lower counts too.
        [y, y - 1].iter().any(|&y| world.running.contains_key(&[x, y, z]) && block::item(world.get_block(x, y, z)) == block::BELT)
    })
}

/// Coal that has come close goes in.
fn swallow(bodies: &mut Bodies, at: Cell, most: usize) -> u16 {
    let middle = super::middle(at);
    let mut n = 0;
    bodies.cubes.retain(|c| {
        let way = sub(c.pos, middle);
        let close = c.kind == Kind::Item && c.id == block::COAL_ORE && c.age > 0.3 && way[0].abs() < REACH && way[2].abs() < REACH && (-0.7..1.0).contains(&way[1]);
        let goes = close && n < most;
        n += goes as usize;
        !goes
    });
    n as u16
}
