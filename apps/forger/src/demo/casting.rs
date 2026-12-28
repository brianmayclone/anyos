//! A wall of concrete with windows of coloured glass, and a bridge that is
//! poured over boards, sets and then stands without them.

use super::{Demo, Scene};
use crate::block::*;
use crate::state::GameState;

const HALF: i32 = 4;

fn place(s: &GameState) -> [i32; 3] {
    let (x, _, z) = s.sim.world.spawn();
    let (x, z) = (x as i32, z as i32 - 14);
    [x, s.sim.world.height(x, z).max(66), z]
}

pub fn casting(s: &mut GameState) -> Demo {
    let [x, y, z] = place(s);
    s.sim.world.ensure_chunks_around(x, z, 3);
    let mut set = |c: [i32; 3], id| s.sim.world.set_block(x + c[0], y + c[1], z + c[2], id);
    for (i, k) in (-11..=11).flat_map(|i| (-9..=13).map(move |k| (i, k))) {
        (1..=16).for_each(|h| set([i, h, k], AIR));
        set([i, 0, k], GRASS);
        (1..=6).for_each(|d| set([i, -d, k], DIRT));
    }
    // The wall, two blocks of glass between pillars.
    let panes = [RED_GLASS, AMBER_GLASS, GLASS, GREEN_GLASS];
    for (i, h) in (0..=12).flat_map(|i| (1..=6).map(move |h| (i, h))) {
        let window = i % 3 != 0 && (2..=5).contains(&h);
        set([i - 6, h, -6], if window { panes[(i / 3) as usize] } else { CONCRETE });
    }
    // Piers and the boards between them.
    for h in 1..=2 {
        set([-HALF - 1, h, 1], CONCRETE);
        set([HALF + 1, h, 1], CONCRETE);
    }
    (-HALF..=HALF).for_each(|i| set([i, 1, 1], WOOD_PLANKS));
    s.player.move_to(x as f32 + 0.5, y as f32 + 1.0, z as f32 + 8.5);
    (s.player.yaw, s.player.pitch) = (0.0, 0.06);
    Demo::of(Scene::always(|_, s, beat| work(s, beat.second)))
}

/// Pour, wait until it is hard, then take the boards away.
pub fn work(s: &mut GameState, second: u32) {
    let [x, y, z] = place(s);
    let by = [x as f32 + 0.5, y as f32 + 1.0, z as f32 + 8.5];
    let i = second as i32 - 3 - HALF;
    let at = [x + i, y + 2, z + 1];
    if i.abs() <= HALF && s.sim.world.get_block(at[0], at[1], at[2]) == AIR {
        s.sim.put(at, CONCRETE_WET, by);
    }
    let hard = (-HALF..=HALF).all(|i| s.sim.world.get_block(x + i, y + 2, z + 1) == CONCRETE);
    if hard && s.sim.world.get_block(x, y + 1, z + 1) == WOOD_PLANKS {
        for i in -HALF..=HALF {
            s.sim.world.set_block(x + i, y + 1, z + 1, AIR);
        }
        for i in -HALF..=HALF {
            s.sim.changed([x + i, y + 1, z + 1], by);
        }
        anyos_std::println!("[forger/casting] boards away at {} s", second);
    }
}
