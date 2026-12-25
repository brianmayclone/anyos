//! The world and everything that happens in it by itself. The one who hosts
//! a game runs it, guests only see the result.

use alloc::vec::Vec;

use crate::block;
use crate::circuit::{Circuit, AHEAD};
use crate::physics::{blast, rail, train::Rails};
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
    pub rails: Rails,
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
        Self { world, bodies: Bodies::new(seed), flow: Flow::default(), life: Life::new(seed), circuit: Circuit::default(), rails: Rails::default(), weather: Weather::new(seed) }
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
        if !block::is_breakable(id) || block::item(id) == block::RAIL && self.rails.cells(&self.world).contains(&at) {
            return;
        }
        self.world.set_block(x, y, z, block::AIR);
        self.bodies.drop_item(id, middle(at));
        self.bodies.chips(block::item(id), middle(at), 14, 2.4);
        self.changed(at, by);
    }

    pub fn put(&mut self, at: Cell, id: u8, by: V3) -> bool {
        let [x, y, z] = at;
        if block::is_vehicle(id) {
            let number = self.bodies.number();
            return self.rails.place(&self.world, number, id, at, sub(middle(at), by)).is_ok();
        }
        if !self.world.can_place(x, y, z) || !block::is_collectible(id) {
            return false;
        }
        // Small parts lie on the ground, and gates look away from the player.
        if block::is_slim(id) && !self.world.is_solid(x, y - 1, z) {
            return false;
        }
        if id == block::RAIL {
            let busy = self.rails.cells(&self.world);
            rail::put(&mut self.world, at, sub(middle(at), by), &|c| busy.contains(&c));
        } else {
            self.world.set_block(x, y, z, placed(id, at, by));
        }
        self.changed(at, by);
        true
    }

    pub fn step(&mut self, people: &[Person], dark: bool, dt: f32) -> Vec<Effect> {
        self.weather.step(dt, false);
        self.bodies.step(&mut self.world, &mut self.flow, dt);
        self.bodies.sail(&mut self.world, &mut self.flow, |id| people.iter().any(|p| p.id == id), dt);
        self.flow.step(&mut self.world);
        let mut hits = self.run_trains(people, dt);
        let mut blasts = Vec::new();
        for at in self.circuit.step(&mut self.world, dt) {
            blasts.extend(self.explode(at, people));
        }
        let mut out: Vec<Effect> = self.bodies.impacts.drain(..).map(Effect::Impact).collect();
        out.extend(blasts);
        out.append(&mut hits);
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

    /// Move the trains. They hurt whoever stands in their way.
    fn run_trains(&mut self, people: &[Person], dt: f32) -> Vec<Effect> {
        let lost = self.rails.step(&mut self.world, |id| people.iter().any(|p| p.id == id), dt);
        for (pos, goods) in lost {
            self.bodies.chips(block::IRON_ORE, pos, 24, 4.0);
            for (id, count) in goods {
                (0..count.min(24)).for_each(|_| self.bodies.drop_item(id, pos));
            }
        }
        for pos in core::mem::take(&mut self.rails.bumps) {
            self.bodies.chips(block::IRON_ORE, add(pos, [0.0, 0.4, 0.0]), 5, 1.6);
        }
        let mut out = Vec::new();
        for (at, way) in self.rails.dangers() {
            let hit = |pos: V3| {
                let d = sub(pos, at);
                d[1].abs() < 1.7 && d[0] * d[0] + d[2] * d[2] < 0.7
            };
            let damage = length(way) * 4.0;
            let from = sub(at, way);
            let mut any = false;
            for p in people.iter().filter(|p| hit(p.pos) && self.rails.riding(p.id).is_none()) {
                any = true;
                out.push(Effect::Strike { person: p.id, damage, from });
            }
            let near: Vec<u32> = self.life.creatures.iter().filter(|c| hit(c.pos)).map(|c| c.id).collect();
            for id in near {
                any = true;
                out.extend(self.hit(id, damage, from));
            }
            if any {
                self.rails.struck(at);
            }
        }
        out
    }

    /// Craft or vehicle somebody is on, with the seat there.
    pub fn riding(&self, person: u32) -> Option<(u32, V3)> {
        self.bodies.riding(person).map(|(b, seat)| (b.id, seat)).or_else(|| self.rails.riding(person))
    }

    /// Where a seat is now, and the course. `None` for an unknown craft.
    pub fn seat(&self, id: u32, seat: V3) -> Option<(V3, f32)> {
        let body = self.bodies.bodies.iter().find(|b| b.id == id).map(|b| (b.point(seat), b.yaw()));
        body.or_else(|| self.rails.seen.iter().find(|s| s.id == id).map(|s| (s.point(seat), s.yaw())))
    }

    pub fn leave(&mut self, person: u32) {
        self.bodies.leave(person);
        self.rails.leave(person);
    }

    pub fn steer(&mut self, person: u32, wish: [f32; 2]) {
        self.bodies.steer(person, wish);
        self.rails.steer(person, wish);
    }

    /// Flip a switch or light a charge.
    pub fn touch(&mut self, at: Cell) -> bool {
        if block::item(self.world.get_block(at[0], at[1], at[2])) == block::RAIL {
            return !self.rails.cells(&self.world).contains(&at) && rail::throw(&mut self.world, at);
        }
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
