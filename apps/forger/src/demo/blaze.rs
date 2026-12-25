//! A camp in the evening beside a wooden hut that catches fire.

use super::{Demo, Scene, Stop};
use crate::block::{self, *};
use crate::state::GameState;

pub fn blaze(s: &mut GameState, camp_only: bool) -> Demo {
    let (x, _, z) = s.sim.world.spawn();
    let (x, z) = (x as i32, z as i32 - 14);
    let y = (-5..=5).flat_map(|i| (-5..=9).map(move |k| (i, k))).map(|(i, k)| s.sim.world.height(x + i, z + k)).max().unwrap_or(70);
    let mut set = |c: [i32; 3], id| s.sim.world.set_block(x + c[0], y + c[1], z + c[2], id);
    // A clearing.
    for i in -8..=8 {
        for k in -7..=11 {
            (1..=14).for_each(|h| set([i, h, k], AIR));
            (-2..0).for_each(|h| set([i, h, k], DIRT));
            set([i, 0, k], GRASS);
        }
    }
    for i in -3i32..=3 {
        for k in -3i32..=2 {
            let edge = i.abs() == 3 || k == -3 || k == 2;
            for h in 1..=3 {
                let corner = i.abs() == 3 && (k == -3 || k == 2);
                let gap = k == 2 && i == 0 && h < 3 || h == 2 && (k == 2 && i.abs() == 2 || i.abs() == 3 && k == 0);
                if edge && !gap {
                    set([i, h, k], if corner { WOOD_LOG } else { WOOD_PLANKS });
                }
            }
            for h in 4..=6 {
                if (k * 2 + 1).abs() / 2 <= 6 - h {
                    set([i, h, k], WOOD_PLANKS);
                }
            }
        }
    }
    let fire = [x - 2, y + 1, z + 7];
    set([-2, 0, 7], DIRT);
    set([-2, 1, 7], block::burning(LOGS));
    s.sim.hearths.tend(&mut s.sim.world, fire, FISH);
    if !camp_only {
        s.sim.fire.light(&s.sim.world, [x + 3, y + 1, z - 1]);
        s.sim.fire.light(&s.sim.world, [x + 2, y + 1, z + 2]);
    }
    let at = |c: [f32; 3]| [x as f32 + c[0], y as f32 + c[1], z as f32 + c[2]];
    let stop = if camp_only { Stop { from: at([-0.2, 1.0, 9.9]), to: at([-1.5, -0.1, 7.5]) } } else { Stop { from: at([1.8, 1.4, 12.5]), to: at([-0.2, 3.4, 1.0]) } };
    s.inventory.add_block(LIGHTER);
    s.inventory.bind(LIGHTER);
    Demo::of(Scene::Tour(alloc::vec![stop]))
}
