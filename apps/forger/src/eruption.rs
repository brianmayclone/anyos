//! What an eruption looks, sounds and feels like. The rules are in
//! `sim::volcano`.

use alloc::vec::Vec;
use anyos_std::i18n::t;

use crate::audio::sounds;
use crate::math::*;
use crate::physics::Cell;
use crate::sim::volcano::{Awake, Stage};
use crate::state::GameState;

/// Blocks from which the ground trembles, and from which somebody is warned.
const FELT: f32 = 320.0;
const WARNED: f32 = 420.0;

/// The volcanoes as they were a step ago.
pub type Known = Vec<(Cell, Stage)>;

/// Smoke and glow over every crater that is awake.
pub fn show(s: &mut GameState, wind: [f32; 2]) {
    for a in &s.sim.volcanoes.awake {
        let mouth = a.mouth();
        s.renderer.smoke.eruption(mouth, a.force(), a.stage() == Stage::Erupts, wind);
        if a.stage() == Stage::Erupts {
            s.renderer.fires.push(add(mouth, [0.0, 3.0, 0.0]));
        }
    }
}

/// How much of it arrives here, 0 to 1.
fn felt(a: &Awake, me: V3) -> f32 {
    a.force() * (1.0 - length(sub(a.mouth(), me)) / FELT).max(0.0)
}

/// Trembling, thunder and a warning, once a step.
pub fn feel(s: &mut GameState, dt: f32) {
    let me = crate::session::place(s);
    let awake = core::mem::take(&mut s.sim.volcanoes.awake);
    let before = core::mem::take(&mut s.eruptions);
    for a in &awake {
        let was = before.iter().find(|k| k.0 == a.of.pos).map(|k| k.1);
        let (stage, mouth) = (a.stage(), a.mouth());
        s.eruptions.push((a.of.pos, stage));
        let force = felt(a, me);
        s.shake = s.shake.max(force * 0.55);
        if stage == Stage::Rumbles && was != Some(stage) && length(sub(mouth, me)) < WARNED {
            crate::session::say(s, "", t("The ground trembles. A volcano wakes up, stay away from its slopes!"));
        }
        let Some(sound) = &mut s.sound else { continue };
        if stage == Stage::Erupts && was == Some(Stage::Rumbles) {
            sound.at(sounds::EXPLOSION, mouth, 1.5, 200.0);
            s.shake = s.shake.max((force * 1.6).min(1.0));
        }
        if sound.random.unit() < dt * (0.25 + 0.5 * a.force()) {
            sound.at(sounds::RUMBLE, mouth, 0.4 + 0.8 * a.force(), 110.0);
        }
    }
    s.sim.volcanoes.awake = awake;
}
