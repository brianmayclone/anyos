//! Below the surface: with gear, seen from outside, and without any air left.

use super::{fishing, Demo, Scene};
use crate::block;
use crate::math::*;
use crate::state::GameState;

pub fn dive(s: &mut GameState) -> Demo {
    fishing::fishing(s);
    let (x, y, z) = s.player.position();
    let mut deep = [x, y, z];
    if let Some((pos, ahead)) = fishing::bank(s) {
        let at = add(pos, scale(ahead, 4.0));
        s.player.move_to(at[0], crate::world::SEA_LEVEL as f32 - 2.2, at[2]);
        deep = add(pos, scale(ahead, 14.0));
        deep[1] = crate::world::SEA_LEVEL as f32 - 3.4;
    }
    s.player.set_flying(true);
    s.player.pitch = 0.12;
    s.vitals = crate::survival::Vitals::new(true);
    s.inventory.add_block(block::GEAR);
    s.inventory.bind(block::GEAR);
    crate::session::wear(s);
    s.vitals.breath.bottle = 171.0;
    Demo::of(Scene::always(move |_, s, beat| act(s, beat.second, deep)))
}

pub fn act(s: &mut GameState, second: u32, deep: V3) {
    match second {
        0..=7 => s.outside = false,
        8..=15 => {
            s.outside = true;
            s.player.move_to(deep[0], deep[1], deep[2]);
            s.player.pitch = 0.42;
        }
        16 => {
            s.player.pitch = 0.12;
            s.outside = false;
            s.vitals.breath.worn = false;
            s.vitals.breath.air = 7.0;
        }
        _ => {}
    }
}
