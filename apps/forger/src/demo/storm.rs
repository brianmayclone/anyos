//! Two houses in a storm: one with short spans and corners, and one with a
//! roof that reaches far out beside a high thin wall.

use super::{Demo, Scene};
use crate::block::*;
use crate::state::GameState;
use crate::weather::Kind;

/// A storm front comes up from its horizon, breaks and passes.
pub fn front(s: &mut GameState) -> Demo {
    let (x, _, z) = s.sim.world.spawn();
    s.sim.world.ensure_chunks_around(x as i32, z as i32, 3);
    let y = s.sim.world.top(x as i32, z as i32) as f32 + 9.0;
    s.player.set_flying(true);
    s.player.move_to(x, y, z);
    let w = &mut s.sim.weather;
    w.set(w.season, Kind::Clear, 0.0, 0.0);
    w.settle();
    w.brew(Kind::Storm, 165.0);
    w.step(0.01, true);
    s.player.yaw = crate::math::atan2(w.from[0], -w.from[1]);
    s.player.pitch = 0.16;
    Demo::of(Scene::Look)
}

pub fn storm(s: &mut GameState) -> Demo {
    let (x, _, z) = s.sim.world.spawn();
    let (x, z) = (x as i32, z as i32 - 16);
    s.sim.world.ensure_chunks_around(x, z, 3);
    let y = s.sim.world.height(x, z).max(66);
    let mut set = |c: [i32; 3], id| s.sim.world.set_block(x + c[0], y + c[1], z + c[2], id);
    for (i, k) in (-16..=16).flat_map(|i| (-10..=18).map(move |k| (i, k))) {
        (1..=18).for_each(|h| set([i, h, k], AIR));
    }
    // Only fill holes. Ground somebody put there counts as a building.
    for (i, k) in (-16..=16).flat_map(|i| (-10..=18).map(move |k| (i, k))) {
        for d in 0..=6 {
            if !s.sim.world.is_solid(x + i, y - d, z + k) {
                s.sim.world.set_block(x + i, y - d, z + k, if d == 0 { GRASS } else { DIRT });
            }
        }
    }
    let mut set = |c: [i32; 3], id| s.sim.world.set_block(x + c[0], y + c[1], z + c[2], id);
    // Walls all around and a roof that ends with them.
    for (i, k) in (-13..=-6).flat_map(|i| (-4..=2).map(move |k| (i, k))) {
        let wall = i == -13 || i == -6 || k == -4 || k == 2;
        let door = i == -9 && k == 2;
        (1..=4).filter(|h| wall && !(door && *h < 3)).for_each(|h| set([i, h, k], if h == 1 { COBBLESTONE } else { WOOD_PLANKS }));
        set([i, 5, k], BRICK);
    }
    // Two thin posts carry far too much, and nothing braces the wall.
    for i in 1..=14 {
        for k in -4..=2 {
            set([i, 6, k], WOOD_PLANKS);
        }
    }
    (1..=5).for_each(|h| {
        set([7, h, -1], WOOD_LOG);
        set([8, h, -1], WOOD_LOG);
    });
    for k in -7..=1 {
        (1..=9).for_each(|h| set([-1, h, k], WOOD_PLANKS));
    }
    s.player.move_to(x as f32 + 11.5, y as f32 + 1.0, z as f32 + 13.5);
    (s.player.yaw, s.player.pitch) = (-0.55, -0.12);
    let season = s.sim.weather.season;
    s.sim.weather.set(season, Kind::Storm, 1.0, 0.0);
    s.sim.weather.settle();
    Demo::of(Scene::Look)
}
