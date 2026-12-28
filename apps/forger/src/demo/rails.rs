//! A railway around a small lake: a ring with a hill, a bridge and a siding.

use super::{Demo, Scene};
use crate::block::*;
use crate::math::*;
use crate::physics::Cell;
use crate::state::GameState;

/// The engine, and places to look at the train from.
#[derive(PartialEq, Clone, Copy)]
pub struct Trip {
    engine: Cell,
    middle: V3,
}

const WIDE: i32 = 22;
const DEEP: i32 = 15;

pub fn train(s: &mut GameState) -> Demo {
    let (x0, z0) = s.sim.world.start;
    let z0 = z0 - DEEP - 6;
    s.sim.world.ensure_chunks_around(x0, z0, 4);
    let y = s.sim.world.top(x0, z0 + DEEP).max(crate::world::SEA_LEVEL + 3);
    let w = &mut s.sim.world;
    for (x, z) in (-WIDE - 5..=WIDE + 5).flat_map(|x| (-DEEP - 5..=DEEP + 5).map(move |z| (x, z))) {
        let far = (x * x) as f32 / 150.0 + (z * z) as f32 / 60.0;
        let lake = far < 1.0;
        for deep in (1..y).rev().take(30) {
            if !w.is_solid(x0 + x, deep, z0 + z) {
                w.set_block(x0 + x, deep, z0 + z, DIRT);
            }
        }
        for above in 0..24 {
            let id = if above > 0 { AIR } else if lake { WATER } else if far < 1.25 { SAND } else { GRASS };
            if w.get_block(x0 + x, y + above, z0 + z) != id {
                w.set_block(x0 + x, y + above, z0 + z, id);
            }
        }
        if lake {
            w.set_block(x0 + x, y - 1, z0 + z, SAND);
        }
    }
    // Two steps up and down on the far side.
    let hill = |x: i32| match x.abs() {
        0..=6 => 2,
        7..=9 => 1,
        _ => 0,
    };
    for x in -9..=9i32 {
        for up in 1..=hill(x) {
            for z in -DEEP - 2..=-DEEP + 2 {
                w.set_block(x0 + x, y + up, z0 + z, if up == hill(x) { GRASS } else { DIRT });
            }
        }
    }
    let mut lay = |x: i32, z: i32, up: i32, look: V3| {
        let at = [x0 + x, y + 1 + up, z0 + z];
        s.sim.put(at, RAIL, sub(crate::sim::middle(at), look));
    };
    const EAST: V3 = [1.0, 0.0, 0.0];
    const WEST: V3 = [-1.0, 0.0, 0.0];
    const NORTH: V3 = [0.0, 0.0, -1.0];
    const SOUTH: V3 = [0.0, 0.0, 1.0];
    (-WIDE..=WIDE).for_each(|x| lay(x, DEEP, 0, EAST));
    (-DEEP..DEEP).rev().for_each(|z| lay(WIDE, z, 0, NORTH));
    (-WIDE..WIDE).rev().for_each(|x| lay(x, -DEEP, hill(x), WEST));
    (-DEEP + 1..DEEP).for_each(|z| lay(-WIDE, z, 0, SOUTH));
    // The siding leaves to the south.
    (DEEP + 1..=DEEP + 4).for_each(|z| lay(-14, z, 0, SOUTH));
    let engine = [x0 + 6, y + 1, z0 + DEEP];
    let by = |c: Cell| sub(crate::sim::middle(c), EAST);
    for (x, id) in [(6, LOCO), (3, HOPPER), (0, COACH), (-3, COACH)] {
        let at = [x0 + x, y + 1, z0 + DEEP];
        anyos_std::println!("forger: vehicle {} on rails {}", id, s.sim.put(at, id, by(at)));
    }
    for (x, z) in [(3, DEEP + 2), (-3, DEEP + 2), (9, DEEP + 2)] {
        s.sim.world.set_block(x0 + x, y + 1, z0 + z, WOOD_LOG);
        s.sim.world.set_block(x0 + x, y + 2, z0 + z, TORCH);
    }
    s.player.move_to(x0 as f32 + 7.5, y as f32 + 1.0, z0 as f32 + DEEP as f32 + 4.6);
    (s.player.yaw, s.player.pitch) = (-0.55, 0.14);
    let middle = [x0 as f32 + 0.5, y as f32 + 1.0, z0 as f32 + 0.5];
    let trip = Trip { engine, middle };
    Demo::of(Scene::always(move |demo, s, beat| demo.travel_by_train(s, beat.now, trip)))
}

impl Demo {
    /// Stoke, step in, drive round, then watch from outside.
    pub(super) fn travel_by_train(&mut self, s: &mut GameState, now: u32, trip: Trip) {
        let second = now.wrapping_sub(self.begin) / 1000;
        let host = crate::net::server::HOST;
        let new = second != self.stage;
        self.stage = second;
        let Some(engine) = s.sim.rails.seen.iter().find(|c| c.kind == LOCO).cloned() else { return };
        if new && second % 3 == 0 {
            let [x, y, z] = engine.pos.map(|v| v as i32);
            anyos_std::println!("forger: second {} engine at {} {} {} speed {} steam {} coal {} aboard {} trains {}", second, x, y, z, (engine.speed * 10.0) as i32, (engine.steam * 100.0) as i32, engine.coal, s.player.seat.is_some(), s.sim.rails.trains.len());
        }
        if s.outside && !self.by_hand {
            let turn = (now.wrapping_sub(self.begin) as f32 * 0.001 - 15.0) * 0.28;
            s.player.yaw = engine.yaw() + 0.9 + turn;
            s.player.pitch = 0.2;
        }
        if self.by_hand || !new {
            return;
        }
        match second {
            3 => {
                (0..4).for_each(|_| {
                    s.sim.rails.handle(host, engine.id, COAL_ORE, 32);
                });
                if let Some(tub) = s.sim.rails.seen.iter().find(|c| c.kind == HOPPER).map(|c| c.id) {
                    (0..6).for_each(|_| {
                        s.sim.rails.handle(host, tub, COAL_ORE, 32);
                    });
                }
                s.sim.rails.handle(host, engine.id, AIR, 0);
                (s.player.yaw, s.player.pitch) = (core::f32::consts::FRAC_PI_2, 0.12);
            }
            9 | 26 => crate::session::call(s, crate::physics::train::Call::Whistle),
            10 => s.player.forward = true,
            // From outside: behind, both sides, then ahead of the train.
            15 | 33 => s.outside = true,
            42 => {
                s.player.forward = false;
                s.player.jump = true;
            }
            _ => {}
        }
        let _ = (trip.engine, trip.middle);
    }
}
