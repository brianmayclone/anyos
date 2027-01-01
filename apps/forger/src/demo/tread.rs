//! Grass that bends: a deer goes back and forth through a level meadow, seen
//! from the side, and then somebody walks there and looks at the ground.

use super::{camera, Demo, Scene};
use crate::block;
use crate::life::Species;
use crate::math::*;
use crate::state::GameState;

pub fn tread(s: &mut GameState) -> Demo {
    let (x, y, z) = s.player.position();
    let [x, y, z] = cell([x, y + 2.0, z]);
    for (a, b) in (-9..=9).flat_map(|a| (-9..=9).map(move |b| (a, b))) {
        for h in -2..7 {
            s.sim.world.set_block(x + a, y + h, z + b, if h < 0 { block::DIRT } else if h == 0 { block::GRASS } else { block::AIR });
        }
    }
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
            if let Some(c) = s.sim.life.creatures.iter_mut().find(|c| c.id == id) {
                (c.pos, c.vel, c.ahead, c.stride) = (add(middle, [way * 4.0, 0.0, 0.0]), [0.0; 3], [ahead, 0.0, 0.0], t * 2.0);
            }
            camera::look(s, add(middle, [0.0, 0.6, 4.2]), add(middle, [way * 2.0, 0.3, 0.0]));
        } else {
            let foot = add(middle, [way * 4.0, 0.0, 2.5]);
            camera::look(s, foot, add(foot, [ahead * 1.6, 0.0, 0.0]));
        }
    }))
}
