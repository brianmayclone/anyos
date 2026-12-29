//! Volcanoes wake up again and again. When it is time follows from the
//! season, so nothing of it has to be saved: the crater looks at the clock
//! and at its own lava, and does what is missing.

use alloc::vec::Vec;

use super::{middle, step, Cell, Effect, Sim};
use crate::block::{self, AIR, BASALT, LAVA, WATER};
use crate::fire::fuel;
use crate::land::dice;
use crate::land::volcano::{Volcano, RIM, WIDE};
use crate::life::Person;
use crate::math::*;
use crate::physics::bodies::Kind;
use crate::physics::lava::{self, Lava};
use crate::weather::SEASON;
use crate::world::World;

/// Seconds a volcano rumbles, spits and calms down.
pub const RUMBLES: f32 = 35.0;
pub const SPITS: f32 = 130.0;
pub const CALMS: f32 = 75.0;
const WHOLE: f32 = RUMBLES + SPITS + CALMS;
/// Seconds from one eruption to the next, more or less. A year has a whole
/// number of them.
const TURN: f32 = 1200.0;
/// Seconds until the crater is full.
const FILLS: f32 = 38.0;
/// Seconds between two looks at the craters, and cells changed in each.
const BEAT: f32 = 0.25;
const CELLS: usize = 48;
/// Blocks from which smoke is seen, and within which lava moves.
pub const SEEN: f32 = 700.0;
const NEAR: f32 = 230.0;
/// Seconds between two looks at who gets burnt, and what lava does each time.
const SCORCH: f32 = 0.5;
const BURNS: f32 = 13.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    Rumbles,
    Erupts,
    Calms,
}

/// A volcano that is awake.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Awake {
    pub of: Volcano,
    /// Seconds since it woke up.
    pub age: f32,
}

impl Awake {
    pub fn stage(&self) -> Stage {
        match self.age {
            a if a < RUMBLES => Stage::Rumbles,
            a if a < RUMBLES + SPITS => Stage::Erupts,
            _ => Stage::Calms,
        }
    }

    /// How hard it works, 0 to 1.
    pub fn force(&self) -> f32 {
        match self.stage() {
            Stage::Rumbles => 0.35 * self.age / RUMBLES,
            Stage::Erupts => 1.0,
            Stage::Calms => (1.0 - (self.age - RUMBLES - SPITS) / CALMS).clamp(0.0, 1.0) * 0.6,
        }
    }

    /// Height of the lava in the crater.
    fn level(&self) -> i32 {
        let (low, high) = (self.of.rests(), self.of.brim());
        let share = match self.stage() {
            Stage::Rumbles => 0.0,
            Stage::Erupts => (self.age - RUMBLES) / FILLS,
            Stage::Calms => 1.0 - (self.age - RUMBLES - SPITS) / (CALMS * 0.7),
        };
        low + ((high - low) as f32 * share.clamp(0.0, 1.0) + 0.5) as i32
    }

    /// Just above the lava in the middle of the crater.
    pub fn mouth(&self) -> V3 {
        let [x, y, z] = middle(self.of.pos);
        [x, y - self.of.pos[1] as f32 + self.level() as f32 + 0.6, z]
    }
}

/// Seconds a volcano is awake at this time of the year, if it is.
pub fn awake(of: &Volcano, season: f32) -> Option<f32> {
    let now = season * SEASON;
    let turn = floor(now / TURN);
    let begins = (dice(of.seed, turn, 0, 92) % (TURN - WHOLE) as u32) as f32;
    Some(now - turn as f32 * TURN - begins).filter(|age| (0.0..WHOLE).contains(age))
}

pub struct Volcanoes {
    pub awake: Vec<Awake>,
    /// Those somebody has woken, by their place.
    called: Vec<(Cell, f32)>,
    lava: Lava,
    wait: f32,
    scorch: f32,
}

/// All volcanoes within `far` blocks.
pub fn around(world: &World, pos: V3, far: f32) -> Vec<Volcano> {
    let (x, z) = (floor(pos[0]), floor(pos[2]));
    let mut all: Vec<Volcano> = Vec::new();
    let turns = far as i32 / WIDE + 1;
    for (dx, dz) in (-turns..=turns).flat_map(|dz| (-turns..=turns).map(move |dx| (dx, dz))) {
        all.extend(world.lines.volcano(x + dx * WIDE, z + dz * WIDE).filter(|v| v.far(x, z) < far));
    }
    all.sort_by(|a, b| a.far(x, z).total_cmp(&b.far(x, z)));
    all
}

impl Volcanoes {
    /// Lava of a saved world goes on cooling.
    pub fn new(world: &World) -> Self {
        let mut lava = Lava::new(world.seed);
        lava.recall(world);
        Self { awake: Vec::new(), called: Vec::new(), lava, wait: 0.0, scorch: 0.0 }
    }

    /// Wake the nearest one. `None` if there is none in reach.
    pub fn call(&mut self, world: &World, pos: V3) -> Option<Volcano> {
        let v = *around(world, pos, SEEN).first()?;
        self.called.retain(|c| c.0 != v.pos);
        self.called.push((v.pos, 0.0));
        Some(v)
    }

    /// Cells of flowing lava.
    pub fn flowing(&self) -> usize {
        self.lava.flowing()
    }

    /// Those that spit now: their streams do not cool.
    fn fed(&self) -> Vec<Volcano> {
        self.awake.iter().filter(|a| a.stage() == Stage::Erupts).map(|a| a.of).collect()
    }
}

/// Bring the lake in a crater to a height. The cells above it are as empty as
/// the land was made.
fn fill(world: &mut World, v: &Volcano, level: i32) {
    let [x0, _, z0] = v.pos;
    let columns = || (-RIM..=RIM).flat_map(|dz| (-RIM..=RIM).map(move |dx| (x0 + dx, z0 + dz)));
    let mut left = CELLS;
    let up = (v.rests() + 1..=level).map(|y| (y, AIR, LAVA));
    let down = (level.max(v.rests()) + 1..=v.brim()).rev().map(|y| (y, LAVA, AIR));
    for (y, old, new) in down.chain(up) {
        for (x, z) in columns().filter(|&(x, z)| v.holds([x, y, z])) {
            if world.get_block(x, y, z) != old {
                continue;
            }
            world.set_block(x, y, z, new);
            if new == AIR {
                world.modifications.remove(&(x, y, z));
            }
            left -= 1;
            if left == 0 {
                return;
            }
        }
    }
}

impl Sim {
    /// Everything that is molten.
    pub(super) fn melt(&mut self, people: &[Person], dt: f32, out: &mut Vec<Effect>) {
        self.volcanoes.called.retain_mut(|c| {
            c.1 += dt;
            c.1 < WHOLE
        });
        self.volcanoes.wait -= dt;
        if self.volcanoes.wait <= 0.0 {
            self.volcanoes.wait = BEAT;
            self.tend_craters(people);
        }
        let fed = self.volcanoes.fed();
        let rain = if self.rough { self.weather.fall } else { 0.0 };
        for sign in self.volcanoes.lava.step(&mut self.world, &fed, rain, dt) {
            match sign {
                lava::Sign::Hisses(cell) => self.hiss(cell),
                lava::Sign::Kindles(cell) => self.kindle(cell),
            }
        }
        self.volcanoes.scorch -= dt;
        if self.volcanoes.scorch <= 0.0 {
            self.volcanoes.scorch = SCORCH;
            self.scald(people, out);
        }
    }

    fn tend_craters(&mut self, people: &[Person]) {
        let mut near: Vec<(Volcano, f32)> = Vec::new();
        for p in people {
            for v in around(&self.world, p.pos, SEEN) {
                let far = v.far(floor(p.pos[0]), floor(p.pos[2]));
                match near.iter_mut().find(|n| n.0.pos == v.pos) {
                    Some(n) => n.1 = n.1.min(far),
                    None => near.push((v, far)),
                }
            }
        }
        let called = |v: &Volcano| self.volcanoes.called.iter().find(|c| c.0 == v.pos).map(|c| c.1);
        let season = self.weather.season;
        self.volcanoes.awake = near.iter().filter_map(|(v, _)| Some(Awake { of: *v, age: called(v).or_else(|| awake(v, season))? })).collect();
        for (v, _) in near.iter().filter(|n| n.1 < NEAR) {
            let [x, _, z] = v.pos;
            if ![(-RIM, -RIM), (RIM, -RIM), (-RIM, RIM), (RIM, RIM)].iter().all(|(dx, dz)| self.world.is_loaded(x + dx, z + dz)) {
                continue;
            }
            let now = self.volcanoes.awake.iter().find(|a| a.of.pos == v.pos).copied();
            fill(&mut self.world, v, now.map_or(v.rests(), |a| a.level()));
            if let Some(a) = now.filter(|a| a.stage() == Stage::Erupts) {
                self.spit(&a);
            }
        }
    }

    /// Glowing lumps fly out of the crater. Where they land it burns.
    fn spit(&mut self, a: &Awake) {
        let random = &mut self.bodies.random;
        if random.unit() > 0.3 {
            return;
        }
        let (s, c) = sin_cos(random.unit() * core::f32::consts::TAU);
        let (out, up) = (5.0 + random.unit() * 13.0, 15.0 + random.unit() * 9.0);
        let from = add(a.mouth(), [s * 3.0, 1.0, c * 3.0]);
        self.bodies.throw(LAVA, from, [s * out, up, c * out]);
    }

    fn hiss(&mut self, cell: Cell) {
        let from = add(middle(cell), [0.0, 0.6, 0.0]);
        self.bodies.chips(LAVA, from, 5, 1.6);
        if self.bodies.sprays.len() < 16 {
            // A burst large enough to lift steam as well as droplets.
            self.bodies.sprays.push((from, 20, 1.8));
        }
    }

    fn kindle(&mut self, cell: Cell) {
        let id = self.world.get_block(cell[0], cell[1], cell[2]);
        if block::item(id) == block::CHARGE {
            self.circuit.light(&mut self.world, cell, 0.4);
        } else if fuel(id).is_some() {
            self.fire.light(&self.world, cell);
        }
    }

    /// Whoever and whatever is in lava burns.
    fn scald(&mut self, people: &[Person], out: &mut Vec<Effect>) {
        let below = |pos: V3| add(pos, [0.0, -0.5, 0.0]);
        for p in people {
            let heat = lava::heat(&self.world, p.pos);
            if heat > 0.0 {
                out.push(Effect::Strike { person: p.id, damage: heat * BURNS, from: below(p.pos), cause: crate::survival::Cause::Lava });
            }
        }
        let hurt: Vec<(u32, f32, V3)> = self.life.creatures.iter().map(|c| (c.id, lava::heat(&self.world, c.pos), c.pos)).filter(|h| h.1 > 0.5).collect();
        for (id, heat, pos) in hurt {
            out.extend(self.hit(id, heat * BURNS, below(pos)));
        }
        let world = &self.world;
        let mut gone = Vec::new();
        self.bodies.cubes.retain(|c| {
            let [x, y, z] = cell(c.pos);
            let burns = c.kind == Kind::Item && !matches!(c.id, BASALT | block::OBSIDIAN) && world.get_block(x, y, z) == LAVA;
            if burns {
                gone.push(c.pos);
            }
            !burns
        });
        for pos in gone.into_iter().take(6) {
            self.bodies.chips(LAVA, add(pos, [0.0, 0.5, 0.0]), 4, 1.4);
        }
    }

    /// Water out of a bucket on lava. Returns how much became stone.
    pub(super) fn chill(&mut self, at: Cell) -> usize {
        let count = self.volcanoes.lava.douse(&mut self.world, at);
        if count > 0 {
            self.hiss(at);
        }
        count
    }

    /// Whether somebody with the feet at `pos` is in lava.
    pub fn in_lava(&self, pos: V3) -> bool {
        lava::heat(&self.world, pos) >= 1.0 && self.world.get_block(floor(pos[0]), floor(pos[1]), floor(pos[2])) != WATER
    }

    /// The highest place to stand beside a volcano, with the crater in view.
    pub fn lookout(&mut self, v: &Volcano) -> V3 {
        // Away from the gap, where nothing runs down.
        let at = |far: f32| [v.pos[0] as f32 - v.way[0] * far, 0.0, v.pos[2] as f32 - v.way[1] * far].map(floor);
        let [x, _, z] = at(RIM as f32 + 34.0);
        self.world.ensure_chunks_around(x, z, 2);
        let y = self.world.top(x, z) + 1;
        middle(step([x, y, z], [0, 0, 0]))
    }
}
