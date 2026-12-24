//! The world and everything that happens in it by itself. The one who hosts
//! a game runs it, guests only see the result.

use alloc::vec::Vec;

use crate::block;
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
}

/// What a step does to players.
#[derive(Clone, Copy, Debug)]
pub enum Effect {
    Strike { person: u32, damage: f32, from: V3 },
    Give { person: u32, id: u8, count: u16 },
    Impact(Impact),
}

/// The cell somebody looks at from the outside, in the middle.
pub fn middle([x, y, z]: Cell) -> V3 {
    [x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5]
}

impl Sim {
    pub fn new(world: World) -> Self {
        let seed = world.seed;
        Self { world, bodies: Bodies::new(seed), flow: Flow::default(), life: Life::new(seed) }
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
        self.bodies.chips(id, middle(at), 14, 2.4);
        self.changed(at, by);
    }

    pub fn put(&mut self, at: Cell, id: u8, by: V3) -> bool {
        let [x, y, z] = at;
        if !self.world.can_place(x, y, z) || !block::is_collectible(id) {
            return false;
        }
        self.world.set_block(x, y, z, id);
        self.changed(at, by);
        true
    }

    pub fn step(&mut self, people: &[Person], dark: bool, dt: f32) -> Vec<Effect> {
        self.bodies.step(&mut self.world, &mut self.flow, dt);
        self.flow.step(&mut self.world);
        let mut out: Vec<Effect> = self.bodies.impacts.drain(..).map(Effect::Impact).collect();
        for deed in self.life.step(&self.world, people, dark, dt) {
            self.carry_out(deed, &mut out);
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
