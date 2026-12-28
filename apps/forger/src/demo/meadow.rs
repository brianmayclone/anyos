//! Every flower in a row, bees at work, and swarms at noon and at night.

use super::{Demo, Scene, Stop};
use crate::block::*;
use crate::state::GameState;

/// `--meadow`, or `--meadow=night`. `--meadow=bare` has no flowers and no
/// insects, to see what they cost.
pub fn meadow(s: &mut GameState, night: bool, bare: bool) -> Demo {
    let (x0, z0) = s.sim.world.start;
    s.sim.world.ensure_chunks_around(x0, z0, 3);
    let y0 = s.sim.world.top(x0, z0).max(crate::world::SEA_LEVEL + 3);
    let w = &mut s.sim.world;
    for (x, z) in (-20..=20i32).flat_map(|x| (-20..=14i32).map(move |z| (x, z))) {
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
    for i in 0..FLOWER_KINDS as i32 {
        put(i - 7, 1, 2, FLOWERS + i as crate::block::Id);
        for k in 0..6 {
            put((i * 5 + k * 7) % 17 - 8, 1, -2 - (i * 3 + k * 4) % 9, FLOWERS + i as crate::block::Id);
        }
    }
    if bare {
        for (x, z) in (-9..=9).flat_map(|x| (-11..=2).map(move |z| (x, z))) {
            put(x, 1, z, AIR);
        }
    }
    s.renderer.movers.insects.off = bare;
    // An oak with a nest, hives and what is made of it all.
    for up in 1..=5 {
        put(-9, up, -4, WOOD_LOG);
    }
    for (x, z) in (-2..=2i32).flat_map(|x| (-2..=2i32).map(move |z| (x, z))) {
        for up in 4..=7i32 {
            if x.abs() + z.abs() + (up - 5).abs() < 5 && (x, z, up > 5) != (0, 0, false) {
                put(x - 9, up, z - 4, LEAVES);
            }
        }
    }
    put(-8, 3, -4, NEST + 2);
    put(-4, 1, 5, HIVE);
    put(-2, 1, 5, HIVES + 1);
    put(0, 1, 5, HIVES + COMBS as crate::block::Id);
    for i in 0..DYE_KINDS as i32 {
        put(2 + i % 4, 1 + i / 4, 6, WOOLS + i as crate::block::Id);
    }
    put(3, 3, 6, CANDLE);
    put(5, 3, 6, LANTERN);
    put(-6, 1, 6, LANTERN);
    put(-7, 1, 5, TORCH);
    // A pond for dragonflies and midges.
    for (x, z) in (8..=16).flat_map(|x| (-9..=1).map(move |z| (x, z))) {
        put(x, 0, z, WATER);
    }
    s.sim.weather.season = 1.4;
    crate::clock::set_day(600, if night { 23.0 } else { 12.5 });
    let at = |x: f32, up: f32, z: f32| [x0 as f32 + x, y0 as f32 + up, z0 as f32 + z];
    let stops = alloc::vec![
        Stop { from: at(-4.6, 1.5, 4.3), to: at(-4.6, 1.1, 2.5) },
        Stop { from: at(-0.4, 1.5, 4.3), to: at(-0.4, 1.1, 2.5) },
        Stop { from: at(4.4, 1.5, 4.3), to: at(4.4, 1.1, 2.5) },
        Stop { from: at(-1.0, 1.7, 7.9), to: at(-1.0, 1.4, 5.5) },
        Stop { from: at(-5.6, 2.6, -2.2), to: at(-7.6, 3.3, -3.6) },
        Stop { from: at(4.4, 2.6, 9.0), to: at(4.0, 2.6, 6.5) },
        Stop { from: at(6.0, 1.9, 2.0), to: at(11.0, 1.4, -4.0) },
        Stop { from: at(0.0, 1.8, 0.5), to: at(-1.0, 1.4, -6.0) },
    ];
    Demo::of(Scene::Tour(stops))
}
