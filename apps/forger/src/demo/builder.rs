//! Builds a plan block by block with the rules players have: wet concrete
//! needs a form below it, and water only comes by a ditch from a lake, no
//! higher than its surface. For the long scene and for the checks.

use alloc::collections::{BTreeMap, VecDeque};
use alloc::vec::Vec;

use crate::block::{self, Id};
use crate::physics::{step, Cell};
use crate::sim::Sim;
use crate::world::{World, SEA_LEVEL};

/// Seconds until concrete carries, with some to spare for the cold.
const SETS: f32 = 160.0;

/// What is to stand where, and how the water comes to it.
pub struct Plan {
    pub want: BTreeMap<Cell, Id>,
    /// Cells between the lake and the first basin, opened at the end.
    pub ditch: Vec<Cell>,
}

impl Plan {
    /// Read the blocks somebody sets around the middle of a site.
    pub fn read(at: Cell, ditch: impl Iterator<Item = Cell>, keep: impl Fn(Cell) -> bool, build: impl Fn(&mut World, Cell)) -> Self {
        let mut paper = World::new(1);
        build(&mut paper, at);
        let want = paper.modifications.iter().map(|(&(x, y, z), &id)| ([x, y, z], block::item(id))).filter(|(c, _)| keep([c[0] - at[0], c[1] - at[1], c[2] - at[2]])).collect();
        Plan { want, ditch: ditch.map(|c| step(at, c)).collect() }
    }

    /// Look for the nearest shore around a place where a plan fits: water at
    /// `lake`, land without hills everywhere else.
    pub fn shore(world: &World, [x0, z0]: [i32; 2], y: i32, lake: Cell, plan: impl Fn(Cell) -> Plan) -> Option<Plan> {
        let base = plan([0, y, 0]);
        let floor: Vec<[i32; 2]> = base.want.keys().filter(|c| c[1] == y).map(|c| [c[0], c[2]]).collect();
        let ring = |r: i32| (-r..=r).flat_map(move |a| [[a, -r], [a, r], [-r, a], [r, a]]);
        // Flat ones are better than the nearest one.
        let spots = |far: i32, hills: i32| (0..far).flat_map(ring).map(move |[a, b]| ([x0 + a * 4, z0 + b * 4], hills));
        let ([x, z], _) = spots(60, 2).chain(spots(150, 9)).find(|&([x, z], hills)| {
            let land = |x: i32, z: i32| (y.max(SEA_LEVEL - 2)..=SEA_LEVEL + hills).contains(&world.height(x, z));
            world.height(x, z) >= SEA_LEVEL
                && world.height(x + lake[0], z + lake[2]) < y + lake[1]
                && floor.iter().step_by(37).chain(&floor).all(|c| land(x + c[0], z + c[1]))
        })?;
        Some(plan([x, y, z]))
    }
}

/// What a site is, in the order it is worked on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    Clear,
    Walls,
    Pit,
    Build,
    Set,
    Strip,
    Flood,
    Close,
    Check,
    Done,
}

pub struct Builder {
    pub plan: Plan,
    pub stage: Stage,
    queue: VecDeque<(Cell, Option<Id>)>,
    forms: Vec<Cell>,
    wait: f32,
    rounds: u32,
    /// Everything that was put down.
    pub used: BTreeMap<Id, u16>,
}

impl Builder {
    pub fn new(plan: Plan) -> Self {
        let mut b = Self { plan, stage: Stage::Clear, queue: VecDeque::new(), forms: Vec::new(), wait: 0.0, rounds: 0, used: BTreeMap::new() };
        b.fill(Stage::Clear, None);
        b
    }

    /// Cells of the plan that do not look as they should.
    pub fn wrong(&self, world: &World) -> Vec<(Cell, Id, Id)> {
        let now = |c: &Cell| block::item(world.get_block(c[0], c[1], c[2]));
        self.plan.want.iter().map(|(c, id)| (*c, *id, now(c))).filter(|(_, id, is)| id != is).collect()
    }

    fn solid(&self, c: Cell) -> bool {
        self.plan.want.get(&c).is_some_and(|id| !matches!(*id, block::AIR | block::WATER))
    }

    fn fill(&mut self, stage: Stage, world: Option<&World>) {
        self.stage = stage;
        self.wait = 0.0;
        let low = |c: &Cell| c[1] <= SEA_LEVEL;
        let mut cells: Vec<(Cell, Id)> = self.plan.want.iter().map(|(c, id)| (*c, *id)).collect();
        cells.sort_by_key(|(c, _)| (c[1], c[0], c[2]));
        let sides = [[1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1]];
        let put = |c: &(Cell, Id)| (c.0, Some(c.1));
        self.queue = match stage {
            Stage::Clear => cells.iter().rev().filter(|c| !low(&c.0)).map(|c| (c.0, None)).collect(),
            Stage::Walls => cells.iter().filter(|c| low(&c.0) && self.solid(c.0) && sides.iter().any(|s| !self.plan.want.contains_key(&step(c.0, *s)))).map(put).collect(),
            Stage::Pit => cells.iter().rev().filter(|c| low(&c.0) && !self.solid(c.0)).map(|c| (c.0, None)).collect(),
            // A cable carries nothing: below concrete it comes after the form.
            Stage::Build => cells.iter().filter(|c| self.solid(c.0) && !(block::is_slim(c.1) && self.plan.want.get(&step(c.0, [0, 1, 0])) == Some(&block::CONCRETE))).map(put).collect(),
            Stage::Strip => core::mem::take(&mut self.forms).into_iter().rev().map(|c| (c, None)).collect(),
            // From the basin to the lake.
            Stage::Flood => self.plan.ditch.iter().map(|c| (*c, None)).collect(),
            Stage::Close => self.plan.ditch.iter().filter(|c| self.solid(**c)).map(|c| (*c, self.plan.want.get(c).copied())).collect(),
            Stage::Check => world.map(|w| self.wrong(w).iter().filter(|c| c.1 != block::WATER || c.2 != block::AIR).map(|c| (c.0, self.solid(c.0).then_some(c.1))).collect()).unwrap_or_default(),
            Stage::Set | Stage::Done => VecDeque::new(),
        };
    }

    /// Do up to `most` things. `take` hands out a block, or not.
    pub fn work(&mut self, sim: &mut Sim, by: [f32; 3], most: usize, take: &mut dyn FnMut(Id) -> bool, dt: f32) {
        if self.queue.is_empty() {
            return self.next(sim, dt);
        }
        // Nobody builds on where something still comes down.
        if self.stage == Stage::Check && sim.bodies.moving() {
            return;
        }
        let mut left = most;
        while left > 0 {
            let Some((at, id)) = self.queue.pop_front() else { return };
            if id.is_none() && matches!(sim.world.get_block(at[0], at[1], at[2]), block::AIR | block::WATER) {
                continue;
            }
            left -= 1;
            let done = match id {
                None => {
                    sim.dig_as(1, at, by);
                    true
                }
                Some(id) => self.put(sim, at, id, by, take),
            };
            if !done {
                self.queue.push_front((at, id));
                return;
            }
        }
    }

    /// False if there is nothing to build with.
    fn put(&mut self, sim: &mut Sim, at: Cell, id: Id, by: [f32; 3], take: &mut dyn FnMut(Id) -> bool) -> bool {
        let is = block::item(sim.world.get_block(at[0], at[1], at[2]));
        if is == id || id == block::CONCRETE && is == block::CONCRETE_WET {
            return true;
        }
        let real = if id == block::CONCRETE { block::CONCRETE_WET } else { id };
        if !take(real) {
            return false;
        }
        if !matches!(is, block::AIR | block::WATER) {
            sim.dig_as(1, at, by);
        }
        if real == block::CONCRETE_WET {
            let mut form = Vec::new();
            let mut below = step(at, [0, -1, 0]);
            while !sim.world.is_solid(below[0], below[1], below[2]) && form.len() < 12 {
                form.push(below);
                below[1] -= 1;
            }
            for c in form.into_iter().rev() {
                if take(block::WOOD_PLANKS) && sim.put_as(1, c, block::WOOD_PLANKS, by, [0.0, 0.0, 1.0]) {
                    *self.used.entry(block::WOOD_PLANKS).or_default() += 1;
                    self.forms.push(c);
                }
            }
        }
        if sim.put_as(1, at, real, by, [0.0, 0.0, 1.0]) {
            *self.used.entry(real).or_default() += 1;
        }
        true
    }

    /// Coal for all generators, when everything is ready.
    pub fn stoke(&self, sim: &mut Sim, take: &mut dyn FnMut(Id) -> bool) {
        for at in self.plan.want.iter().filter(|w| *w.1 == block::GENERATOR).map(|w| *w.0) {
            while take(block::COAL_ORE) && sim.stoke(at, 1) == 1 {}
        }
    }

    fn next(&mut self, sim: &mut Sim, dt: f32) {
        self.wait += dt;
        let wet = || self.plan.want.iter().filter(|w| *w.1 == block::WATER).all(|(c, _)| sim.world.get_block(c[0], c[1], c[2]) == block::WATER);
        let next = match self.stage {
            Stage::Clear => Stage::Walls,
            Stage::Walls => Stage::Pit,
            Stage::Pit => Stage::Build,
            Stage::Build => Stage::Set,
            Stage::Set if self.wait > SETS || !sim.world.casts.iter().any(|c| self.plan.want.contains_key(c)) => Stage::Strip,
            Stage::Strip => Stage::Flood,
            Stage::Flood if self.wait > 60.0 || wet() => Stage::Close,
            Stage::Close => Stage::Check,
            Stage::Check if self.wait > SETS || !sim.world.casts.iter().any(|c| self.plan.want.contains_key(c)) => {
                self.rounds += 1;
                // Earth may have slid into the basin.
                let wrong = self.wrong(&sim.world);
                if wrong.is_empty() || self.rounds > 8 {
                    Stage::Done
                } else if self.rounds % 2 == 0 && wrong.iter().any(|c| c.1 == block::WATER) {
                    Stage::Flood
                } else {
                    Stage::Check
                }
            }
            _ => return,
        };
        self.fill(next, Some(&sim.world));
    }
}
