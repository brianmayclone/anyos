//! The helper and a night walker close up: from the front, from the side,
//! at work and walking.

use super::{Demo, Scene};
use crate::block::*;
use crate::life::Species;
use crate::net::server::HOST;
use crate::state::GameState;

pub fn portraits(s: &mut GameState) -> Demo {
    let demo = super::apprentice::apprentice(s);
    let Scene::Apprentice([x, y, z]) = demo.scene else { return demo };
    let id = s.sim.life.add(Species::Husk, [x as f32 + 1.9, y as f32, z as f32 + 3.2]).id;
    s.sim.life.creatures.retain(|c| c.id == id || c.species == Species::Helper);
    s.player.pitch = 0.16;
    Demo::of(Scene::Portraits([x, y, z]))
}

/// Holds both where they are and moves only their legs.
pub fn act(s: &mut GameState, [x, y, z]: [i32; 3], now: u32) {
    let part = now / 3000 % 4;
    for c in &mut s.sim.life.creatures {
        let side = match c.species {
            Species::Helper if c.master == HOST => -0.75,
            Species::Husk => 0.95,
            _ => continue,
        };
        c.pos = [x as f32 + 0.5 + side, y as f32, z as f32 + 4.0];
        c.vel = [0.0; 3];
        c.health = c.species.health();
        c.hurt = 9.0;
        c.mind.age = 0.0;
        c.ahead = [[0.0, 0.0, 1.0], [0.7, 0.0, 0.7], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]][part as usize];
        c.load = (part == 1 && c.species == Species::Helper).then_some((BRICK, 4));
        // The first one stands.
        c.stride = if part == 0 { 0.0 } else { now as f32 * 0.0022 };
    }
}

/// Mara, Jorin, Runa, Kasper and Levin beside each other.
const CAST: [u32; 5] = [0, 1, 4, 7, 23];

pub fn cast(s: &mut GameState) -> Demo {
    let demo = portraits(s);
    let Scene::Portraits(at) = demo.scene else { return demo };
    s.sim.life.creatures.clear();
    for name in CAST {
        s.sim.life.add(Species::Villager, at.map(|v| v as f32)).master = name;
    }
    Demo::of(Scene::Cast(at))
}

/// They stand there and turn around slowly.
pub fn stand(s: &mut GameState, [x, y, z]: [i32; 3], now: u32) {
    let (sn, cs) = crate::math::sin_cos((now / 3000 % 4) as f32 * 0.8 - 0.8);
    s.sim.life.creatures.retain(|c| CAST.contains(&c.master) && c.species == Species::Villager);
    for (i, c) in s.sim.life.creatures.iter_mut().enumerate() {
        c.pos = [x as f32 + 0.5 + (i as f32 - 2.0) * 0.82, y as f32, z as f32 + 3.4];
        c.vel = [0.0; 3];
        c.hurt = 9.0;
        c.ahead = [sn, 0.0, cs];
        c.stride = 0.0;
    }
}
