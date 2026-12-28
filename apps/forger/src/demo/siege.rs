//! A night with walkers all around: beside a torch, in a hut with an open
//! door, with a torch in the hand, and at last without any of that.

use super::{Demo, Scene};
use crate::block::*;
use crate::life::Species;
use crate::math::{length, sub};
use crate::state::GameState;

const WIDE: i32 = 18;

pub fn siege(s: &mut GameState) -> Demo {
    let (x, _, z) = s.sim.world.spawn();
    let (x, z) = (x as i32, z as i32);
    s.sim.world.ensure_chunks_around(x, z, 3);
    let y = s.sim.world.top(x, z) + 2;
    let w = &mut s.sim.world;
    for (i, k) in (-WIDE..=WIDE).flat_map(|i| (-WIDE..=WIDE).map(move |k| (i, k))) {
        (1..=26).for_each(|h| if w.get_block(x + i, y + h, z + k) != AIR { w.set_block(x + i, y + h, z + k, AIR) });
        w.set_block(x + i, y, z + k, GRASS);
    }
    for ([i, h, k], id) in crate::life::mind::plan() {
        w.set_block(x + i - 2, y + 1 + h, z + k + 6, if id == TORCH { AIR } else { id });
    }
    w.set_block(x + 1, y + 1, z - 1, TORCH);
    s.vitals.survival = true;
    s.inventory.gain(TORCH, 5);
    s.inventory.bind(TORCH);
    s.sim.life.lore.nights = 20;
    let at = [x, y + 1, z];
    Demo::of(Scene::fresh(move |s, second, new| work(s, second, new, at)))
}

pub(super) fn work(s: &mut GameState, second: u32, new: bool, [x, y, z]: [i32; 3]) {
    if !new {
        return;
    }
    let mut stand = |k: f32, yaw: f32| {
        s.player.move_to(x as f32 + 0.5, y as f32, z as f32 + k);
        (s.player.yaw, s.player.pitch) = (yaw, 0.05);
    };
    match second {
        1 => stand(0.5, 0.0),
        16 => stand(8.0, core::f32::consts::PI),
        32 => {
            s.sim.world.set_block(x + 1, y, z - 1, AIR);
            stand(-4.0, 0.0);
        }
        _ => {}
    }
    let slot = (0..9).find(|&i| (s.inventory.slot_block(i) == Some(TORCH)) == (32..48).contains(&second));
    s.inventory.set_selected_slot(slot.unwrap_or(0));
    if matches!(second, 2 | 17 | 33 | 48) {
        s.sim.life.creatures.retain(|c| c.species != Species::Husk);
        for (i, k) in [(13, -6), (-13, -5), (4, -14), (-5, -13), (12, 14)] {
            s.sim.life.add(Species::Husk, [(x + i) as f32 + 0.5, y as f32, (z + k) as f32 + 0.5]);
        }
    }
    let (px, py, pz) = s.player.position();
    let far = s.sim.life.creatures.iter().filter(|c| c.species == Species::Husk).map(|c| length(sub(c.pos, [px, py, pz])));
    anyos_std::println!("forger: siege {}s health {:.0} walkers {} closest {:.1}", second, s.vitals.health, far.clone().count(), far.fold(99.0, f32::min));
}
