//! The mood below ground: drops that fall from the stones, mist where water
//! comes down, and air one should not stay in.

use crate::audio::sounds;
use crate::block;
use crate::land::karst::SINCE;
use crate::life::spider::buried;
use crate::math::*;
use crate::state::GameState;

/// How far around the player drops fall, and how long one takes to grow.
const NEAR: f32 = 13.0;
const PAUSE: f32 = 0.34;
/// Seconds between two warnings.
const WARNS: f32 = 14.0;

#[derive(Default)]
pub struct Caverns {
    until: f32,
    warned: f32,
}

/// For every picture.
pub fn step(s: &mut GameState, dt: f32) {
    let c = &mut s.caverns;
    c.warned -= dt;
    c.until -= dt;
    let pos: V3 = s.player.position().into();
    if s.sim.world.land < SINCE || !buried(&s.sim.world, pos) {
        return;
    }
    if c.until <= 0.0 {
        c.until = PAUSE;
        look(s, pos);
    }
    // Those that have arrived are heard.
    for at in core::mem::take(&mut s.renderer.spray.landed) {
        let [x, y, z] = cell(at);
        let wet = s.sim.world.get_block(x, y, z) == block::WATER;
        if let Some(a) = &mut s.sound {
            a.at(if wet { sounds::DRIP } else { sounds::DRIP_ON_STONE }, at, 0.5, 6.0);
        }
    }
    if s.caverns.warned <= 0.0 && s.sim.world.lines.stale(cell(add(pos, [0.0, 1.5, 0.0]))) {
        s.caverns.warned = WARNS;
        if s.inventory.count(block::TORCH) > 0 {
            crate::session::say(s, "", anyos_std::i18n::t("The flame gets smaller and goes out. The air is bad down here."));
        } else {
            crate::session::say(s, "", anyos_std::i18n::t("Your head hurts. The air is bad down here."));
        }
    }
}

/// Take some columns around the player, and let the stones there drip.
fn look(s: &mut GameState, pos: V3) {
    let [_, y, _] = cell(pos);
    for _ in 0..26 {
        let spray = &mut s.renderer.spray;
        let (dx, dz) = (spray.chance() * 2.0 - 1.0, spray.chance() * 2.0 - 1.0);
        let [x, _, z] = cell(add(pos, [dx * NEAR, 0.0, dz * NEAR]));
        let world = &s.sim.world;
        for up in y - 5..y + 9 {
            match world.get_block(x, up, z) {
                block::STALACTITE | block::ICICLE if !block::hangs(world.get_block(x, up - 1, z)) => {
                    s.renderer.spray.drip([x as f32 + 0.5, up as f32 + 0.05, z as f32 + 0.5]);
                    break;
                }
                block::CASCADE if world.get_block(x, up - 1, z) != block::CASCADE => {
                    let at = [x as f32 + 0.5, up as f32 + 0.1, z as f32 + 0.5];
                    s.renderer.spray.burst(at, 3, 1.7, &mut s.renderer.smoke);
                    break;
                }
                _ => {}
            }
        }
    }
}
