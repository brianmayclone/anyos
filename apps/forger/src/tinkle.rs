//! Lets the crystals of a cave be heard and seen, see `chimes.rs`.

use alloc::vec::Vec;

use crate::block;
use crate::chimes::*;
use crate::math::*;
use crate::state::GameState;

pub fn around(s: &GameState, at: V3, far: i32) -> Vec<Cell> {
    let [x, y, z] = cell(at);
    let all = (-far..=far).flat_map(|a| (-far..=far).flat_map(move |b| (-far..=far).map(move |c| [x + a, y + b, z + c])));
    all.filter(|c| s.sim.world.get_block(c[0], c[1], c[2]) == block::CRYSTAL).collect()
}

/// For every picture.
pub fn step(s: &mut GameState, dt: f32) {
    let (x, y, z) = s.player.position();
    let body = [x, y + 1.0, z];
    let near = around(s, body, 2);
    let rings = s.chimes.step(&near, body, dt);
    if s.chimes.sung() {
        let all = around(s, body, ANSWERS);
        s.chimes.reply(all);
    }
    for c in rings {
        let at = middle(c);
        if let Some(a) = &mut s.sound {
            a.note(crate::audio::sounds::CHIME, at, 0.55, 9.0, pitch(note(c)));
        }
        let eye = s.renderer.movers.eye;
        s.renderer.fireworks.glitter(at, eye);
    }
}
