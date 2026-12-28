//! A field beside a pond, small trees in rows, and time that runs fast.

use super::{Demo, Scene, Stop};
use crate::block::*;
use crate::plants::Climate;
use crate::state::GameState;

/// Seconds of growth in a second of the scene.
const HASTE: f32 = 14.0;

pub fn garden(s: &mut GameState) -> Demo {
    let (x0, z0) = s.sim.world.start;
    let z0 = z0 - 14;
    s.sim.world.ensure_chunks_around(x0, z0, 3);
    let y0 = s.sim.world.top(x0, z0).max(crate::world::SEA_LEVEL + 3);
    let w = &mut s.sim.world;
    for (x, z) in (-20..=20i32).flat_map(|x| (-14..=16i32).map(move |z| (x, z))) {
        for deep in (1..y0).rev().take(16) {
            if !w.is_solid(x0 + x, deep, z0 + z) {
                w.set_block(x0 + x, deep, z0 + z, DIRT);
            }
        }
        for up in 0..24 {
            let id = if up == 0 { GRASS } else { AIR };
            if w.get_block(x0 + x, y0 + up, z0 + z) != id {
                w.set_block(x0 + x, y0 + up, z0 + z, id);
            }
        }
    }
    let mut put = |x: i32, up: i32, z: i32, id: crate::block::Id| w.set_block(x0 + x, y0 + up, z0 + z, id);
    // Water between two fields. Each row is a stage further.
    for (x, z) in (-7..=6).flat_map(|x| (-3..=3).map(move |z| (x, z))) {
        if z == 0 {
            put(x, 0, z, WATER);
            continue;
        }
        put(x, 0, z, if x == 6 { FIELD } else { WET_FIELD });
        if x < 6 {
            put(x, 1, z, wheat_cell(((x + 7) / 2) as u8));
        }
    }
    for (x, z, id) in [(-5, -7, SAPLING), (-3, -7, YOUNG_OAK), (3, -7, PINE_SAPLING), (5, -7, YOUNG_PINE), (-10, -6, YOUNG_OAK), (11, -8, YOUNG_PINE), (0, -10, YOUNG_OAK)] {
        put(x, 1, z, id);
    }
    // Bare earth, for the grass.
    for (x, z) in (8..=13).flat_map(|x| (1..=6).map(move |z| (x, z))) {
        put(x, 0, z, DIRT);
    }
    let at = |x: f32, up: f32, z: f32| [x0 as f32 + x, y0 as f32 + up, z0 as f32 + z];
    let stops = alloc::vec![
        Stop { from: at(0.0, 2.4, 9.5), to: at(-0.5, 1.4, -2.0) },
        Stop { from: at(2.2, 0.9, 5.6), to: at(4.6, 1.5, 1.0) },
        Stop { from: at(-4.0, 0.6, -4.2), to: at(-3.9, 1.2, -7.5) },
        Stop { from: at(4.2, 0.6, -4.2), to: at(4.1, 1.2, -7.5) },
        Stop { from: at(1.0, 3.0, 13.0), to: at(-1.0, 3.0, -8.0) },
    ];
    Demo { beside: Some(grow), ..Demo::of(Scene::Tour(stops)) }
}

pub fn hurry(s: &mut GameState, dt: f32) {
    let w = &s.sim.weather;
    let climate = Climate { season: w.season, cold: w.cold(), rain: w.fall };
    s.sim.plants.step(&mut s.sim.world, climate, &[], |_| false, dt * HASTE);
}

/// Plants grow faster than they should, after the first pictures.
fn grow(s: &mut GameState, second: u32) {
    if second > 12 {
        hurry(s, 1.0 / 50.0);
    }
}
