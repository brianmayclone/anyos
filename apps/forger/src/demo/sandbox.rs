//! A bin full of sand loses a wall, and gravel is poured from above.

use super::{Demo, Scene};
use crate::block::*;
use crate::state::GameState;

const HIGH: i32 = 6;

fn place(s: &GameState) -> [i32; 3] {
    let (x, _, z) = s.sim.world.spawn();
    let (x, z) = (x as i32, z as i32 - 14);
    [x, s.sim.world.height(x, z).max(66), z]
}

pub fn sandbox(s: &mut GameState) -> Demo {
    let [x, y, z] = place(s);
    s.sim.world.ensure_chunks_around(x, z, 3);
    let mut set = |c: [i32; 3], id| s.sim.world.set_block(x + c[0], y + c[1], z + c[2], id);
    // The left half has a floor of stone, right of it is the meadow.
    for (i, k) in (-11..=0).flat_map(|i| (-9..=9).map(move |k| (i, k))) {
        (1..=16).for_each(|h| set([i, h, k], AIR));
        (0..=6).for_each(|d| set([i, -d, k], COBBLESTONE));
    }
    for (i, k) in (-2..=2).flat_map(|i| (-2..=2).map(move |k| (i, k))) {
        let wall = i32::abs(i).max(i32::abs(k)) == 2;
        (1..=HIGH).for_each(|h| set([i - 4, h, k], if wall { WOOD_PLANKS } else { SAND }));
    }
    let up = s.sim.world.top(x, z + 12).max(y);
    s.player.move_to(x as f32 + 0.5, up as f32 + 1.0, z as f32 + 12.5);
    (s.player.yaw, s.player.pitch) = (0.0, 0.12);
    Demo::of(Scene::steps(act))
}

pub fn act(s: &mut GameState, second: u32) {
    let [x, y, z] = place(s);
    let by = [x as f32, y as f32, z as f32 + 12.0];
    if second == 5 {
        let gone: alloc::vec::Vec<_> = (-1..=1).flat_map(|i| (1..=HIGH).map(move |h| [x + i - 4, y + h, z + 2])).collect();
        gone.iter().for_each(|c| s.sim.world.set_block(c[0], c[1], c[2], AIR));
        gone.iter().for_each(|&c| s.sim.changed(c, by));
    }
    if (5..45).contains(&second) {
        let at = [x + 5, y + 9, z];
        s.sim.world.set_block(at[0], at[1], at[2], GRAVEL);
        s.sim.changed(at, by);
    }
}
