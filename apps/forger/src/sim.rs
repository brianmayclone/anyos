//! The world and everything that happens in it by itself. The one who hosts
//! a game runs it, guests only see the result.

use alloc::vec::Vec;

use crate::block;
use crate::circuit::{Circuit, AHEAD};
use crate::physics::blast;
use crate::physics::craft::Refusal;
use crate::weather::Weather;
use crate::life::{Deed, Life, Person};
use crate::math::*;
use crate::physics::bodies::{Bodies, Impact};
use crate::physics::flow::Flow;
use crate::physics::Cell;
use crate::world::World;

pub struct Sim {
    pub world: World,
    pub bodies: Bodies,
    pub flow: Flow,
    pub life: Life,
    pub circuit: Circuit,
    pub weather: Weather,
}

/// What a step does to players.
#[derive(Clone, Copy, Debug)]
pub enum Effect {
    Strike { person: u32, damage: f32, from: V3 },
    Give { person: u32, id: u8, count: u16 },
    Impact(Impact),
    /// Something went off here.
    Blast(V3),
}

/// The cell somebody looks at from the outside, in the middle.
pub fn middle([x, y, z]: Cell) -> V3 {
    [x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5]
}

/// The block a material becomes in a cell, seen from `by`.
pub fn placed(id: u8, at: Cell, by: V3) -> u8 {
    if !(block::GATE_AND..=block::GATE_NOT).contains(&id) {
        return id;
    }
    let way = sub(middle(at), by);
    let ahead = (0..4).max_by(|&a, &b| {
        let along = |d: usize| way[0] * AHEAD[d][0] as f32 + way[2] * AHEAD[d][2] as f32;
        along(a).total_cmp(&along(b))
    });
    block::gate_cell(id, ahead.unwrap_or(0) as u8, false)
}

impl Sim {
    pub fn new(mut world: World) -> Self {
        let seed = world.seed;
        // A saved circuit looks at itself once.
        let parts = world.modifications.iter().filter(|(_, id)| block::is_electric(**id));
        world.sparks = parts.map(|(&(x, y, z), _)| [x, y, z]).collect();
        Self { world, bodies: Bodies::new(seed), flow: Flow::default(), life: Life::new(seed), circuit: Circuit::default(), weather: Weather::new(seed) }
    }

    /// A cell got a new block or lost one: let go what has no hold any more.
    pub fn changed(&mut self, at: Cell, by: V3) {
        let away = sub(middle(at), by);
        self.flow.wake(at);
        self.bodies.collapse(&mut self.world, &mut self.flow, &[at], [away[0], 0.0, away[2]]);
    }

    /// Break a block. It jumps out as a thing to pick up.
    pub fn dig(&mut self, at: Cell, by: V3) {
        let [x, y, z] = at;
        let id = self.world.get_block(x, y, z);
        if !block::is_breakable(id) {
            return;
        }
        self.world.set_block(x, y, z, block::AIR);
        self.bodies.drop_item(id, middle(at));
        self.bodies.chips(block::item(id), middle(at), 14, 2.4);
        self.changed(at, by);
    }

    pub fn put(&mut self, at: Cell, id: u8, by: V3) -> bool {
        let [x, y, z] = at;
        if !self.world.can_place(x, y, z) || !block::is_collectible(id) {
            return false;
        }
        // Small parts lie on the ground, and gates look away from the player.
        if block::is_slim(id) && !self.world.is_solid(x, y - 1, z) {
            return false;
        }
        self.world.set_block(x, y, z, placed(id, at, by));
        self.changed(at, by);
        true
    }

    pub fn step(&mut self, people: &[Person], dark: bool, dt: f32) -> Vec<Effect> {
        self.weather.step(dt, false);
        self.bodies.step(&mut self.world, &mut self.flow, dt);
        self.bodies.sail(&mut self.world, &mut self.flow, |id| people.iter().any(|p| p.id == id), dt);
        self.flow.step(&mut self.world);
        let mut blasts = Vec::new();
        for at in self.circuit.step(&mut self.world, dt) {
            blasts.extend(self.explode(at, people));
        }
        let mut out: Vec<Effect> = self.bodies.impacts.drain(..).map(Effect::Impact).collect();
        out.extend(blasts);
        for deed in self.life.step(&self.world, people, dark, dt) {
            self.carry_out(deed, &mut out);
        }
        out
    }

    /// Take the wheel of what is built around a helm.
    pub fn board(&mut self, person: u32, helm: Cell, look: V3) -> Result<(), Refusal> {
        self.bodies.board(&mut self.world, &mut self.flow, person, helm, look)
    }

    /// All changes of the world, with every craft put down where it is.
    pub fn moored(&self) -> alloc::collections::BTreeMap<(i32, i32, i32), u8> {
        let mut all = self.world.modifications.clone();
        for body in self.bodies.bodies.iter().filter(|b| b.craft.is_some()) {
            all.extend(body.parked(&self.world).into_iter().flatten().map(|([x, y, z], id)| ((x, y, z), id)));
        }
        all
    }

    /// Flip a switch or light a charge.
    pub fn touch(&mut self, at: Cell) -> bool {
        self.circuit.touch(&mut self.world, at)
    }

    fn explode(&mut self, at: Cell, people: &[Person]) -> Vec<Effect> {
        let from = middle(at);
        let mut out = alloc::vec![Effect::Blast(from)];
        let (gone, lit) = blast::explode(&mut self.world, &mut self.bodies, at);
        for (i, cell) in lit.into_iter().enumerate() {
            self.circuit.light(&mut self.world, cell, 0.12 + i as f32 * 0.05);
        }
        for &cell in &gone {
            self.flow.wake(cell);
        }
        self.bodies.collapse(&mut self.world, &mut self.flow, &gone, [0.0, 0.0, 1.0]);
        let hurt = |pos: V3| 95.0 * (1.0 - length(sub(add(pos, [0.0, 0.9, 0.0]), from)) / blast::FELT);
        for p in people.iter().filter(|p| hurt(p.pos) > 0.0) {
            out.push(Effect::Strike { person: p.id, damage: hurt(p.pos), from });
        }
        let near: Vec<(u32, f32)> = self.life.creatures.iter().map(|c| (c.id, hurt(c.pos))).filter(|(_, d)| *d > 0.0).collect();
        for (id, damage) in near {
            out.extend(self.hit(id, damage, from));
        }
        out
    }

    pub fn carry_out(&mut self, deed: Deed, out: &mut Vec<Effect>) {
        match deed {
            Deed::Strike { person, damage, from } => out.push(Effect::Strike { person, damage, from }),
            Deed::Give { person, id, count } => out.push(Effect::Give { person, id, count }),
            Deed::Break(at) => self.dig(at, add(middle(at), [0.8, 0.0, 0.3])),
            Deed::Place(at, id) => {
                self.put(at, id, middle(at));
            }
            Deed::Drop(id, pos) => self.bodies.drop_item(id, pos),
            Deed::Gone { pos, .. } => self.bodies.chips(block::COBBLESTONE, pos, 18, 2.6),
        }
    }

    /// Hit a creature from outside.
    pub fn hit(&mut self, id: u32, damage: f32, from: V3) -> Vec<Effect> {
        let (mut deeds, mut out) = (Vec::new(), Vec::new());
        self.life.hit(id, damage, from, &mut deeds);
        for deed in deeds {
            self.carry_out(deed, &mut out);
        }
        out
    }
}
