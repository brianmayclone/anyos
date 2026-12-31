//! The own hands at work, each from the same place: digging, chopping, with
//! a pickaxe, breaking off, changing the tool, and in a narrow tunnel.

use super::{camera, Demo, Scene};
use crate::block;
use crate::math::*;
use crate::state::GameState;

/// Seconds of each part.
const PART: u32 = 6;

pub fn hands(s: &mut GameState) -> Demo {
    let (x, y, z) = s.player.position();
    let floor = cell([x, y + 3.0, z]);
    let mut part = u32::MAX;
    Demo::of(Scene::always(move |_, s, beat| {
        let now = (beat.second / PART) % 7;
        if now != part {
            part = now;
            anyos_std::println!("forger: hands part {} at {} s", part, beat.second);
            stage(s, floor, part == 5);
            let has = s.inventory.count(block::PICKAXE) > 0;
            // Nothing in the supplies for the first and the last part.
            if (part % 6 != 0) != has {
                if has {
                    s.inventory.hand_out(block::PICKAXE, u16::MAX);
                } else {
                    s.inventory.add_block(block::PICKAXE);
                }
            }
        }
        let [x, y, z] = floor;
        let away = if part == 5 { 1 } else { 2 };
        let target = [x, y + 2, z - away];
        let id = match part {
            0 => block::DIRT,
            1 => block::WOOD_LOG,
            // The tool changes with the block.
            4 if beat.ms / 1500 % 2 == 0 => block::WOOD_LOG,
            6 => block::WOOD_LOG,
            _ => block::STONE,
        };
        // Whatever breaks is there again at the next picture.
        if s.sim.world.get_block(target[0], target[1], target[2]) != id {
            s.sim.world.set_block(target[0], target[1], target[2], id);
        }
        // Breaks off again and again.
        s.mining_active = beat.second % PART > 0 && (part != 3 || beat.ms % 1400 < 380);
        let at = [x, z].map(|v| v as f32 + 0.5);
        camera::look(s, [at[0], y as f32 + 1.0, at[1]], sub(crate::sim::middle(target), [0.0, 0.1, 0.0]));
    }))
}

/// A floor in the open with one block to work on, or a tunnel around it.
fn stage(s: &mut GameState, [x, y, z]: [i32; 3], tunnel: bool) {
    for (dx, dz) in (-4..=4i32).flat_map(|a| (-6..=3i32).map(move |b| (a, b))) {
        s.sim.world.set_block(x + dx, y, z + dz, block::GRASS);
        for h in 1..=5 {
            let rock = tunnel && (dx != 0 || h > 2) && dx.abs() < 3 && h < 5;
            s.sim.world.set_block(x + dx, y + h, z + dz, if rock { block::STONE } else { block::AIR });
        }
    }
    s.sim.world.set_block(x, y + 1, z - if tunnel { 1 } else { 2 }, block::COBBLESTONE);
}
