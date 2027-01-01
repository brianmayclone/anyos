//! Materials next to each other, as walls and as ground, for pictures: from
//! in front, along the wall, from above, and the ground with both rows.

use super::{camera, Demo, Scene};
use crate::block;
use crate::math::*;
use crate::state::GameState;

const WALLS: [[block::Id; 12]; 3] = [
    [
        block::BRICK, block::COBBLESTONE, block::WOOD_PLANKS, block::STONE, block::GRAVEL, block::SANDSTONE,
        block::LIMESTONE, block::IRON_ORE, block::DIRT, block::SAND, block::CLAY, block::SNOW,
    ],
    [
        block::GRASS, block::WOOD_LOG, block::CONCRETE, block::WOOL, block::HAY, block::MOSS,
        block::BASALT, block::SLAG, block::SANDBAG, block::FLOWSTONE, block::OBSIDIAN, block::WORKBENCH,
    ],
    [
        block::LEAVES, block::NEEDLES, block::CAVE_ICE, block::CRYSTAL, block::GLASS, block::RED_GLASS,
        block::COAL_ORE, block::GOLD_ORE, block::DIAMOND_ORE, block::BEDROCK, block::CONCRETE_WET, block::GUANO,
    ],
];

pub fn samples(s: &mut GameState, view: usize) -> Demo {
    let wall = WALLS[view / 4 % WALLS.len()];
    let (x, y, z) = s.player.position();
    let [x, y, z] = cell([x, y + 6.0, z]);
    for (a, c) in (-9..=9).flat_map(|a| (-6..=6).map(move |c| (a, c))) {
        for h in 0..9 {
            s.sim.world.set_block(x + a, y + h, z + c, block::AIR);
        }
        // The ground shows the same ones once more, two wide.
        let ground = wall[((a + 9) / 3) as usize % 6 + if c > 0 { 6 } else { 0 }];
        s.sim.world.set_block(x + a, y, z + c, ground);
    }
    for (i, id) in wall.into_iter().enumerate() {
        let (a, h) = (i as i32 % 6 * 2 - 6, i as i32 / 6 * 2);
        for (b, k) in (0..2).flat_map(|b| (0..2).map(move |k| (b, k))) {
            s.sim.world.set_block(x + a + b, y + 1 + h + k, z - 4, id);
        }
    }
    let at = [x as f32 + 0.5, y as f32 + 1.0, z as f32];
    let (foot, look) = match view % 4 {
        0 => (at, [0.0, 0.05, -1.0]),
        1 => (add(at, [-5.6, 0.0, -2.0]), [1.0, -0.05, -0.42]),
        2 => (add(at, [-3.5, 0.0, -1.5]), [0.25, -0.75, -0.6]),
        _ => (add(at, [0.0, 0.0, 5.0]), [0.0, -0.42, -1.0]),
    };
    let to = add(add(foot, [0.0, crate::player::EYE_HEIGHT, 0.0]), scale(look, 4.0));
    Demo::of(Scene::always(move |_, s, _| camera::look(s, foot, to)))
}
