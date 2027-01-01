//! Snow does not stay on trees: wet snow slides off the boughs and its water
//! drips, a strong wind blows powder from them, and a blow at the trunk brings
//! all of it down.

use alloc::vec::Vec;

use crate::audio::sounds;
use crate::block;
use crate::life::spider::buried;
use crate::math::*;
use crate::state::GameState;

/// From this much on snow lies on the boughs.
const LIES: f32 = 0.28;
/// How far around the player it drips and slides.
const DRIPS: f32 = 13.0;
const SLIDES: f32 = 26.0;
const PAUSE: f32 = 0.25;
/// Wind that takes snow along, a gale is 1.
const STRONG: f32 = 0.62;
/// Seconds until a struck tree carries snow again.
const BARE: f32 = 90.0;

#[derive(Default)]
pub struct Treesnow {
    until: f32,
    met: u32,
    /// Trunks that were struck, and how long ago.
    bare: Vec<([i32; 2], f32)>,
}

/// For every picture, after `caverns::step`.
pub fn step(s: &mut GameState, dt: f32) {
    let w = &s.sim.weather;
    let (snow, wet, wind) = (w.snow, w.thaws(), w.wind());
    s.renderer.spray.wind = wind;
    let t = &mut s.treesnow;
    t.bare.iter_mut().for_each(|b| b.1 += dt);
    t.bare.retain(|b| b.1 < BARE);
    let grasp = &s.renderer.movers.grasp;
    let struck = core::mem::replace(&mut t.met, grasp.swing.met) != grasp.swing.met && grasp.id == block::WOOD_LOG;
    let trunk = grasp.cell;
    if !s.settings.weather || snow < 0.05 {
        return;
    }
    let pos: V3 = s.player.position().into();
    if struck && snow > LIES && !t.bare.iter().any(|b| b.0 == [trunk[0], trunk[2]]) {
        shake(s, trunk);
    }
    for at in core::mem::take(&mut s.renderer.spray.thumps) {
        if let Some(a) = &mut s.sound {
            a.at(sounds::SNOWY, at, 0.6, 7.0);
        }
    }
    s.treesnow.until -= dt;
    if s.treesnow.until > 0.0 || buried(&s.sim.world, pos) {
        return;
    }
    s.treesnow.until = PAUSE;
    let world = &s.sim.world;
    let spray = &mut s.renderer.spray;
    if wet {
        // The water of the snow comes down everywhere, more while much of it
        // lies.
        for _ in 0..(4.0 + snow * 14.0) as i32 {
            let [x, z] = near(spray, pos, DRIPS);
            if let Some(y) = world.drips(x, z) {
                let [a, b] = [spray.chance(), spray.chance()];
                spray.drip([x as f32 + a, y as f32 + 0.1, z as f32 + b]);
            }
        }
    }
    let blows = length([wind[0], 0.0, wind[1]]);
    let often = if wet { 0.5 } else { ((blows - STRONG) * 1.6).clamp(0.0, 0.7) };
    if snow < LIES || spray.chance() > often {
        return;
    }
    for _ in 0..6 {
        let [x, z] = near(spray, pos, SLIDES);
        let empty = s.treesnow.bare.iter().any(|b| (b.0[0] - x).abs() <= 3 && (b.0[1] - z).abs() <= 3);
        if let Some(y) = world.laden(x, z).filter(|_| !empty) {
            let lumps = if wet { 9 } else { 2 };
            spray.slide([x as f32 + 0.5, y as f32 + 0.7, z as f32 + 0.5], lumps, if wet { 9 } else { 14 });
            break;
        }
    }
}

/// A column somewhere around a place.
fn near(spray: &mut crate::render::spray::Spray, pos: V3, far: f32) -> [i32; 2] {
    let [a, b] = [spray.chance(), spray.chance()].map(|c| (c * 2.0 - 1.0) * far);
    [floor(pos[0] + a), floor(pos[2] + b)]
}

/// The first blow shakes the whole tree.
pub fn shake(s: &mut GameState, trunk: [i32; 3]) {
    let crown = s.sim.world.shaken(trunk);
    if crown.is_empty() {
        return;
    }
    s.treesnow.bare.push(([trunk[0], trunk[2]], 0.0));
    let spray = &mut s.renderer.spray;
    // Everywhere a little, not one corner alone.
    let every = (crown.len() / 14).max(1);
    for [x, z] in crown.into_iter().step_by(every) {
        if let Some(y) = s.sim.world.laden(x, z) {
            spray.slide([x as f32 + 0.5, y as f32 + 0.6, z as f32 + 0.5], 8, 9);
        }
    }
}
