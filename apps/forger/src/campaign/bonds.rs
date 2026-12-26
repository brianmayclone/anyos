//! Friends give something to somebody who drops by without business.

use anyos_std::i18n::t;

use crate::session::say;
use crate::state::GameState;
use crate::story::{bonds, Who};

/// Seconds until a friend has put something aside again.
const AGAIN: f32 = 900.0;

pub struct Bonds {
    /// Seconds left for each of them.
    rest: [f32; Who::ALL.len()],
}

impl Default for Bonds {
    fn default() -> Self {
        // Nobody gets rich by loading a world again and again.
        Self { rest: [AGAIN * 0.5; Who::ALL.len()] }
    }
}

pub fn tick(s: &mut GameState, dt: f32) {
    let Some(c) = &mut s.campaign else { return };
    c.bonds.rest.iter_mut().for_each(|r| *r = (*r - dt).max(0.0));
    s.sim.life.village.fame = bonds::fame(&c.story);
}

/// A word with one of them. False when there is nothing beyond trading.
pub fn visit(s: &mut GameState, who: Who) -> bool {
    let Some(c) = &mut s.campaign else { return false };
    let trust = c.story.trust(who);
    if trust <= bonds::HURT {
        say(s, t(who.name()), t(bonds::cold(who)));
        return true;
    }
    let rest = &mut c.bonds.rest[who as usize];
    let Some((id, count)) = bonds::gift(who, trust).filter(|_| *rest <= 0.0) else { return false };
    *rest = AGAIN;
    (0..count).for_each(|_| drop(s.inventory.add_block(id)));
    if let Some(sound) = &mut s.sound {
        sound.near(crate::audio::sounds::PICK_UP, 0.9);
    }
    say(s, t(who.name()), t(bonds::words(who)));
    true
}
