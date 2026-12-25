//! A cave with pillars, two torches, coloured walls and a shaft to the sky:
//! everything that shows how light finds its way.

use super::{Demo, Scene};
use crate::block::*;
use crate::state::GameState;

const WIDE: i32 = 10;
const LONG: i32 = 18;

pub fn cave(s: &mut GameState) -> Demo {
    let (x, _, z) = s.sim.world.spawn();
    let (x, z) = (x as i32, z as i32 - 18);
    s.sim.world.ensure_chunks_around(x, z, 3);
    let y = s.sim.world.height(x, z).max(66);
    let mut set = |c: [i32; 3], id| s.sim.world.set_block(x + c[0], y + c[1], z + c[2], id);
    for (i, k) in (-WIDE - 3..=WIDE + 3).flat_map(|i| (-3..=LONG + 3).map(move |k| (i, k))) {
        // Uneven walls, floor and ceiling, always the same.
        let rough = |a: i32| ((i * 7 + k * 13 + a) * 2654435 >> 7).rem_euclid(3) / 2;
        let inside = i.abs() < WIDE - rough(1) && (1 + rough(2)..LONG).contains(&k);
        let ceiling = 7 - i.abs() / 4 - rough(3);
        for h in -4..=11 {
            let hollow = inside && (1..ceiling).contains(&h);
            set([i, h, k], if hollow { AIR } else { STONE });
        }
        (12..=18).for_each(|h| set([i, h, k], AIR));
    }
    // Clay and bricks give their red to the stones beside them.
    for (k, h) in (4..9).flat_map(|k| (1..4).map(move |h| (k, h))) {
        (WIDE - 3..WIDE).for_each(|i| set([-i, h, k], BRICK));
    }
    // The shaft, with grass where its light falls.
    for (i, k) in (4..7).flat_map(|i| (4..7).map(move |k| (i, k))) {
        (1..=11).for_each(|h| set([i, h, k], AIR));
        set([i, 0, k], GRASS);
    }
    for (i, k) in [(-3, 6), (1, 4), (-1, 11), (4, 12)] {
        (1..8).for_each(|h| set([i, h, k], WOOD_LOG));
    }
    for (i, k) in [(-5, 9), (2, 8)] {
        set([i, 1, k], COBBLESTONE);
        set([i, 2, k], TORCH);
    }
    s.player.move_to(x as f32 + 0.5, y as f32 + 1.0, (z + LONG) as f32 - 1.5);
    (s.player.yaw, s.player.pitch) = (0.0, 0.05);
    Demo::of(Scene::Look)
}
