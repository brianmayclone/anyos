//! Grass that bends: a deer goes back and forth through a meadow, seen
//! from the side, and then somebody walks there and looks at the ground.

use super::{camera, Demo, Scene};
use crate::block;
use crate::life::Species;
use crate::math::*;
use crate::state::GameState;

/// A point on the ground.
fn on(world: &crate::world::World, [x, y, z]: V3) -> V3 {
    let ground = (-2..=2).rev().find_map(|k| crate::relief::height(world, [x, y + k as f32, z])).unwrap_or(y);
    [x, ground, z]
}

pub fn tread(s: &mut GameState) -> Demo {
    let (x, _, z) = s.player.position();
    let [x, _, z] = cell([x, 0.0, z]);
    s.sim.world.ensure_chunks_around(x, z, 7);
    let world = &s.sim.world;
    // The most level piece of a real meadow near by: no turf grows on slopes
    // or where somebody has built.
    let rough = |x: i32, z: i32| {
        let y = world.top(x, z);
        let all = (0..99).map(|i| (x + i % 11 - 5, z + i / 11 - 3));
        all.map(|(x, z)| {
            let high = world.top(x, z);
            let meadow = world.get_block(x, high, z) == block::GRASS && crate::relief::floor_of(world, [x, high, z]).is_some();
            (high - y).abs() + if meadow { 0 } else { 4 }
        }).sum::<i32>()
    };
    let [x, z] = (0..2401).map(|i| [x + (i % 49 - 24) * 4, z + (i / 49 - 24) * 4]).min_by_key(|[x, z]| rough(*x, *z)).unwrap_or([x, z]);
    let y = world.top(x, z);
    s.sim.life.creatures.clear();
    let middle = [x as f32 + 0.5, (y + 1) as f32, z as f32 + 0.5];
    let mut deer = None;
    Demo::of(Scene::always(move |_, s, beat| {
        let t = beat.second as f32 + (beat.ms % 1000) as f32 * 0.001;
        // There and back in eight seconds.
        let part = (t / 8.0) - floor(t / 8.0) as f32;
        let (way, ahead) = if part < 0.5 { (part * 4.0 - 1.0, 1.0) } else { (3.0 - part * 4.0, -1.0) };
        if beat.second % 16 < 8 {
            let id = *deer.get_or_insert_with(|| s.sim.life.add(Species::Deer, middle).id);
            let pos = on(&s.sim.world, add(middle, [way * 4.0, 0.0, 0.0]));
            if let Some(c) = s.sim.life.creatures.iter_mut().find(|c| c.id == id) {
                (c.pos, c.vel, c.ahead, c.stride) = (pos, [0.0; 3], [ahead, 0.0, 0.0], t * 2.0);
            }
            let eye = on(&s.sim.world, add(middle, [0.0, 0.0, 2.4]));
            camera::look(s, eye, add(middle, [0.0, 0.1, 0.0]));
        } else {
            let foot = on(&s.sim.world, add(middle, [way * 4.0, 0.0, 2.5]));
            camera::look(s, foot, add(foot, [ahead * 1.6, 0.0, 0.0]));
        }
    }))
}
