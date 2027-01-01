//! Water that gives way: somebody wades in a circle, then a deer does, and
//! at last things fall in.

use super::{camera, Demo, Scene};
use crate::block;
use crate::life::Species;
use crate::math::*;
use crate::state::GameState;
use crate::world::SEA_LEVEL;

/// Half of the basin that is made for it.
const WIDE: i32 = 8;

pub fn wade(s: &mut GameState) -> Demo {
    let (x, _, z) = s.player.position();
    let [x, _, z] = cell([x, 0.0, z]);
    let y = SEA_LEVEL;
    for (a, b) in (-WIDE - 2..=WIDE + 2).flat_map(|a| (-WIDE - 2..=WIDE + 2).map(move |b| (a, b))) {
        let pool = a.abs() <= WIDE && b.abs() <= WIDE;
        for h in y - 2..y + 8 {
            let id = match h - y {
                -2 => block::SAND,
                -1 | 0 if pool => block::WATER,
                -1 | 0 => block::COBBLESTONE,
                _ => block::AIR,
            };
            s.sim.world.set_block(x + a, h, z + b, id);
        }
    }
    s.sim.life.creatures.clear();
    let middle = [x as f32 + 0.5, (y + 1) as f32, z as f32 + 0.5];
    let mut deer = None;
    Demo::of(Scene::always(move |_, s, beat| {
        let t = beat.second as f32 + (beat.ms % 1000) as f32 * 0.001;
        let round = |t: f32, r: f32| {
            let (sin, cos) = sin_cos((t * 3.2 / r) % core::f32::consts::TAU);
            [cos * r, sin * r]
        };
        match beat.second % 24 {
            // With the own eyes, the wave before the knees.
            0..=7 => {
                let ([a, b], [c, d]) = (round(t, 4.5), round(t + 0.9, 4.5));
                let foot = add(middle, [a, -1.0, b]);
                camera::look(s, foot, add(middle, [c, -0.3, d]));
            }
            // From the edge: an animal on the same way.
            8..=15 => {
                let id = *deer.get_or_insert_with(|| s.sim.life.add(Species::Deer, add(middle, [4.0, -1.0, 0.0])).id);
                let [a, b] = round(t, 4.0);
                if let Some(c) = s.sim.life.creatures.iter_mut().find(|c| c.id == id) {
                    let pos = add(middle, [a, -1.0, b]);
                    c.ahead = normalize(sub(pos, c.pos));
                    (c.pos, c.vel, c.stride) = (pos, [0.0; 3], t * 3.2);
                }
                camera::look(s, add(middle, [0.0, 1.2, WIDE as f32 + 1.4]), middle);
            }
            // Something falls in, again and again.
            _ => {
                let fall = (beat.ms % 2000) as f32 * 0.001;
                if let Some(c) = deer.and_then(|id| s.sim.life.creatures.iter_mut().find(|c| c.id == id)) {
                    c.pos = add(middle, [1.5, (3.0 - 4.9 * fall * fall).max(-1.0), 2.0]);
                }
                camera::look(s, add(middle, [0.0, 1.2, WIDE as f32 + 1.4]), middle);
            }
        }
    }))
}
