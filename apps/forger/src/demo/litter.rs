//! Things thrown on the grass, to see how they come to lie.

use super::{Demo, Scene};
use crate::block::*;
use crate::math::*;
use crate::state::GameState;

pub fn litter(s: &mut GameState) -> Demo {
    let (x, y, z) = s.player.position();
    (s.player.yaw, s.player.pitch) = (0.0, 0.5);
    let things = [PICKAXE, BOW, FISH, ROD, ARROW, BUCKET, LIGHTER, MEAT, BREAD, LAMP, COBBLESTONE, CHAIR];
    for (i, id) in things.into_iter().enumerate() {
        s.sim.bodies.drop_item(id, [x + (i % 4) as f32 * 0.8 - 1.2, y + 1.6, z - 2.2 - (i / 4) as f32 * 0.8]);
        if let Some(c) = s.sim.bodies.cubes.last_mut() {
            c.vel = scale(c.vel, 0.4);
            c.spin = [4.0 - i as f32 * 0.6, 2.0, 3.0];
        }
    }
    Demo::of(Scene::Look)
}
