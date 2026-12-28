//! What somebody hears and feels of ice and icy water.

use crate::audio::sounds;
use crate::math::{length, sub};
use crate::state::GameState;
use crate::survival::{Cause, STEP};
use crate::world::ice::Hole;
use anyos_std::i18n::t;

/// Health icy water takes in a second.
const CHILL: f32 = 2.5;
/// From here on water is that cold.
const ICY: f32 = 0.4;

/// What was heard of the ice already.
#[derive(Default)]
pub struct Watch {
    cracks: i32,
    breaks: Option<u32>,
    warned: bool,
    chilled: bool,
}

/// Whether water takes the warmth of somebody. A diving suit keeps it.
pub fn chills(cold: f32, wet: bool, geared: bool) -> bool {
    wet && !geared && cold > ICY
}

/// `wet` is whether the player swims.
pub fn step(s: &mut GameState, wet: bool) {
    let cold = s.sim.weather.cold();
    let icy = chills(cold, wet, s.vitals.breath.worn);
    if icy && s.vitals.survival {
        s.vitals.hurt(CHILL * STEP, Cause::Cold);
        s.vitals.recovering = s.vitals.recovering.max(2.0);
    }
    if icy && !core::mem::replace(&mut s.frost.chilled, true) {
        crate::session::say(s, "", t("The water is icy. Get out of it before you freeze!"));
    }
    s.frost.chilled &= cold > 0.0;
    listen(s);
}

fn listen(s: &mut GameState) {
    let me = crate::session::own(s);
    let ice = &s.sim.world.ice;
    let by = ice.strains.iter().find(|c| c.person == me).map_or(0.0, |c| c.by);
    let now = (by * 5.0) as i32;
    let more = now > s.frost.cracks;
    s.frost.cracks = now;
    let level = s.sim.world.level();
    let broken: Option<Hole> = ice.holes.last().copied().filter(|_| s.frost.breaks.is_some_and(|b| b != ice.breaks));
    s.frost.breaks = Some(ice.breaks);
    if let Some(sound) = &mut s.sound {
        if more {
            sound.near(sounds::CRACKS, 0.35 + by * 0.5);
        }
        if let Some(hole) = broken {
            sound.at(sounds::ICE, [hole.at[0], level, hole.at[1]], 1.0, 14.0);
        }
    }
    if let Some(hole) = broken {
        let (x, y, z) = s.player.position();
        if length(sub([x, y, z], [hole.at[0], level, hole.at[1]])) < 1.6 && hole.wide > 1.0 {
            s.shake = s.shake.max(0.35);
        }
    }
    if more && !core::mem::replace(&mut s.frost.warned, true) {
        crate::session::say(s, "", t("The ice cracks! Keep moving, back to where it is thicker."));
    }
}
