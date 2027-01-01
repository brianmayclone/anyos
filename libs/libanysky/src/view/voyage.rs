//! What is to be seen between two isles: the ship that the camera follows
//! and the clouds it flies through.

use alloc::vec::Vec;

use super::scene::{Craft, Painter};
use super::ship;
use super::shape::{Shape, FIRE};
use super::sprites::{Face, Sprites};
use crate::math::*;

pub struct Passage {
    pub craft: Craft,
    /// The way, a place on it beside the isle, and how far beyond the ship is.
    pub dir: V3,
    pub base: V3,
    pub along: f32,
    /// The isle lies ahead, not behind.
    pub before: bool,
    pub clouds: bool,
    /// Runs even when the time of the world stands still.
    pub time: f32,
}

/// Clouds begin so far from the isle and are thick from there on.
const EDGE: [f32; 2] = [26.0, 78.0];
/// Fields between two of them, and how far ahead they are drawn.
const GAP: f32 = 1.5;
const AHEAD: f32 = 95.0;

impl Painter {
    pub(super) fn voyage(&self, eye: V3, s: &mut Shape, [smoke, signals]: [&mut Sprites; 2], crafts: &mut Vec<(Craft, V3, f32)>, face: Face, signs: bool, light: V3) {
        let Some(v) = &self.passage else { return };
        let sway = 0.12 * sin(v.time * 1.3);
        let p = add(add(v.base, scale(v.dir, v.along)), [0.0, sway, 0.0]);
        s.dot = 0.0;
        if v.craft == Craft::Rocket {
            crafts.push((v.craft, p, v.time * 0.4));
            // On the way down it brakes only close to the isle.
            if v.dir[1] > 0.0 || v.before {
                let long = 1.5 + 0.35 * sin(v.time * 40.0);
                s.paint(FIRE).tube(p, [p[0], p[1] - long, p[2]], 0.19, 0.02, 8).paint([1.0, 0.95, 0.75, 1.95]).tube(p, [p[0], p[1] - long * 0.6, p[2]], 0.10, 0.01, 8);
            }
        } else {
            let look = if let Craft::Ship(look) = v.craft { look } else { 0 };
            let turn = atan2(-v.dir[2], v.dir[0]);
            crafts.push((v.craft, p, turn));
            let m = mul(&moved(p), &turned(1, turn));
            s.within(m, |s| ship::propellers(s, look, v.time * 2.0));
            if !signs && !self.simple {
                // The wind of the flight lays the smoke down behind it.
                let from = point(&m, ship::vent(look));
                for i in 0..14u32 {
                    let age = fract(v.time * 0.9 + i as f32 / 14.0);
                    let q = add(sub(from, scale(v.dir, age * 9.0)), [0.0, 0.5 * age, 0.0]);
                    let c = scale(light, 0.5);
                    smoke.puff(face, q, 0.3 + age * 1.5, i, [c[0], c[1], c[2], 0.6 * (1.0 - age) * smooth(0.0, 0.1, age)]);
                }
            }
        }
        // Without a graphics card the veil in front has to do.
        if !v.clouds || self.simple || (signs && self.hide_green) {
            return;
        }
        let across = normalize(cross(v.dir, if v.dir[1].abs() > 0.5 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
        let over = cross(across, v.dir);
        let here = dot(sub(eye, v.base), v.dir);
        let first = floor(here / GAP) as i32;
        // The farthest first, the nearer ones cover them.
        for n in (first..first + (AHEAD / GAP) as i32).rev() {
            let at = n as f32 * GAP;
            let thick = smooth(EDGE[0], EDGE[1], if v.before { -at } else { at });
            if thick <= 0.0 {
                continue;
            }
            let h = hash(n as u32 ^ 0x5A17);
            let (a, r) = (unit(h) * TAU, 3.0 + 17.0 * unit(hash(h ^ 1)));
            let q = add(add(add(v.base, scale(v.dir, at)), scale(across, cos(a) * r)), scale(over, sin(a) * r));
            // None pops up in the distance or bursts in the eye.
            let far = length(sub(q, eye));
            let clear = smooth(3.0, 11.0, far) * (1.0 - smooth(AHEAD * 0.7, AHEAD, far));
            let much = thick * clear;
            if signs {
                for k in 0..5u32 {
                    let d = scale(v.dir, k as f32 * 1.1);
                    signals.sign(face, add(q, d), 0.9, h ^ (k * 19), [0.25, 1.0, 0.5, 0.8 * much * (1.0 - k as f32 / 5.0)]);
                }
            } else {
                smoke.puff(face, q, 9.0 + 9.0 * unit(hash(h ^ 2)), h, [light[0], light[1], light[2], 0.62 * much]);
            }
        }
    }
}
