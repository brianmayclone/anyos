//! A tree at the edge of a clearing loses its snow: first in the thaw, then
//! after a blow at its trunk, and again. `--season=3 --snow=80` shows powder
//! in the wind in place of the thaw, `--broad` takes a broad tree, also in the
//! other seasons: `--broad --season=2`.

use super::{camera, Demo, Scene};
use crate::block;
use crate::math::*;
use crate::state::GameState;

/// Seconds from one blow to the next.
const PART: u32 = 10;
const AWAY: f32 = 8.0;

pub fn treesnow(s: &mut GameState, broad: bool) -> Demo {
    let pos = s.player.position();
    let [x, _, z] = cell(pos.into());
    s.sim.world.ensure_chunks_around(x, z, 3);
    let w = &s.sim.world;
    let trunk = |x: i32, z: i32| {
        let y = w.natural(x, z) + 1;
        let leaves = if broad { block::LEAVES } else { block::NEEDLES };
        let top = (y..y + 30).take_while(|&y| w.get_block(x, y, z) == block::WOOD_LOG).count() as i32;
        (top > 3 && w.get_block(x, y + top, z) == leaves).then_some([x, y + 1, z])
    };
    let sides = (0..8).map(|i| sin_cos(i as f32 * core::f32::consts::FRAC_PI_4));
    // Nothing may stand between the eye and the tree.
    let free = |t: [i32; 3], (a, b): (f32, f32)| {
        (4..=AWAY as i32 + 1).all(|k| {
            let (x, z) = (floor(t[0] as f32 + 0.5 + a * k as f32), floor(t[2] as f32 + 0.5 + b * k as f32));
            w.laden(x, z).is_none() && (w.natural(x, z) - t[1]).abs() < 4
        })
    };
    let mut places: alloc::vec::Vec<_> = (-32..=32).flat_map(|a: i32| (-32..=32).map(move |b: i32| (a * a + b * b, [x + a, z + b]))).collect();
    places.sort_unstable();
    let found = places.into_iter().filter_map(|(_, [x, z])| trunk(x, z)).find_map(|t| sides.clone().find(|d| free(t, *d)).map(|d| (t, d)));
    if s.sim.weather.snow < 0.1 && !broad {
        s.sim.weather.set(0.12, crate::weather::Kind::Clear, 0.0, 0.9);
        s.sim.weather.settle();
    }
    let snow = s.sim.weather.snow;
    let Some((t, (a, b))) = found else {
        anyos_std::println!("forger: treesnow finds no tree");
        return Demo::of(Scene::steps(|_, _| {}));
    };
    anyos_std::println!("forger: treesnow at {:?}", t);
    let foot = crate::sim::middle(t);
    Demo::of(Scene::fresh(move |s, second, new| {
        let at = [foot[0] + a * AWAY, 0.0, foot[2] + b * AWAY];
        let ground = s.sim.world.natural(floor(at[0]), floor(at[2])) as f32;
        camera::look(s, [at[0], ground + 2.8, at[2]], add(foot, [0.0, 2.8, 0.0]));
        s.sim.weather.snow = snow;
        if new && second % PART == PART - 1 {
            crate::treesnow::shake(s, t);
            anyos_std::println!("forger: treesnow blow at {} s", second);
        }
    }))
}
