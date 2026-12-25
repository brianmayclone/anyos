//! A hall with tall coloured windows. In the morning the sun stands behind
//! them and draws them on the floor.

use super::{Demo, Scene};
use crate::block::*;
use crate::state::GameState;

const WIDE: i32 = 7;
const LONG: i32 = 16;
const HIGH: i32 = 9;

pub fn chapel(s: &mut GameState) -> Demo {
    let (x, _, z) = s.sim.world.spawn();
    let (x, z) = (x as i32, z as i32 - 18);
    s.sim.world.ensure_chunks_around(x, z, 3);
    let y = s.sim.world.height(x, z).max(66);
    let mut set = |c: [i32; 3], id| s.sim.world.set_block(x + c[0], y + c[1], z + c[2], id);
    for (i, k) in (-WIDE - 4..=WIDE + 4).flat_map(|i| (-12..=LONG + 2).map(move |k| (i, k))) {
        (1..=18).for_each(|h| set([i, h, k], AIR));
        set([i, 0, k], GRASS);
        (1..=6).for_each(|d| set([i, -d, k], DIRT));
    }
    let panes = [RED_GLASS, AMBER_GLASS, GREEN_GLASS, AMBER_GLASS, RED_GLASS];
    for (i, k) in (-WIDE..=WIDE).flat_map(|i| (0..=LONG).map(move |k| (i, k))) {
        set([i, 0, k], CONCRETE);
        set([i, HIGH, k], WOOD_PLANKS);
        let wall = i.abs() == WIDE || k == 0 || k == LONG;
        for h in (1..HIGH).filter(|_| wall) {
            // Five windows, two wide, towards the morning.
            let column = i + WIDE - 1;
            let window = k == 0 && (2..HIGH - 1).contains(&h) && column % 3 != 2 && (0..13).contains(&column) && i < WIDE;
            set([i, h, k], if window { panes[(column / 3) as usize] } else { STONE });
        }
    }
    s.player.move_to(x as f32 + 0.5, y as f32 + 1.0, (z + LONG) as f32 - 1.0);
    (s.player.yaw, s.player.pitch) = (0.0, 0.16);
    Demo::of(Scene::Look)
}
