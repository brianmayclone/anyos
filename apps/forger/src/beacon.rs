//! Lighthouses: a lamp under power, high above the ground and close to wide
//! water, sends a beam around at night that is seen from far out.

use alloc::vec::Vec;

use crate::math::*;
use crate::physics::Cell;
use crate::render::smoke::Disc;
use crate::world::{World, SEA_LEVEL};

/// Blocks above the water, and above the ground it stands on.
pub const HIGH: i32 = 18;
const TOWER: i32 = 12;
/// Water has to be this close, in so many of sixteen directions.
const SHORE: [i32; 3] = [10, 20, 30];
const WET: usize = 3;
/// Seconds for one turn, and metres of the beam.
const TURN: f32 = 12.0;
const LONG: f32 = 90.0;
/// Pale lamp light, a mark of the smoke shader.
const PALE: f32 = 10.0;

#[derive(Default)]
pub struct Beacons {
    /// Lamps that are lighthouses, also in land that is not loaded now.
    pub all: Vec<Cell>,
    looked: u32,
}

pub fn is_beacon(world: &World, [x, y, z]: Cell) -> bool {
    if y < SEA_LEVEL + HIGH || y < world.height(x, z) + TOWER {
        return false;
    }
    let wet = |i: &usize| {
        let (s, c) = sin_cos(*i as f32 * core::f32::consts::PI / 8.0);
        SHORE.iter().any(|r| world.height(x + (c * *r as f32) as i32, z + (s * *r as f32) as i32) < SEA_LEVEL)
    };
    (0..16).filter(wet).count() >= WET
}

impl Beacons {
    pub fn look(&mut self, world: &World, now: u32) {
        if now.wrapping_sub(self.looked) < 1000 {
            return;
        }
        self.looked = now;
        self.all.retain(|c| !world.is_loaded(c[0], c[2]));
        self.all.extend(world.lamps.iter().filter(|c| world.is_loaded(c[0], c[2]) && is_beacon(world, **c)));
    }

    /// The closest one within `most` metres, measured along the ground.
    pub fn near(&self, at: V3, most: f32) -> Option<Cell> {
        let far = |c: &Cell| length([c[0] as f32 + 0.5 - at[0], 0.0, c[2] as f32 + 0.5 - at[2]]);
        self.all.iter().copied().filter(|c| far(c) < most).min_by(|a, b| far(a).total_cmp(&far(b)))
    }

    /// The beams at night: two, opposite to each other, and a flash for
    /// whoever they point at.
    pub fn beams(&self, eye: V3, hour: f32, now: u32) -> Vec<Disc> {
        let night = (sub_hours(hour) / 1.5).clamp(0.0, 1.0);
        if night <= 0.0 {
            return Vec::new();
        }
        let angle = (now % (TURN * 1000.0) as u32) as f32 / (TURN * 1000.0) * core::f32::consts::TAU;
        let (s, c) = sin_cos(angle);
        let mut out = Vec::new();
        for lamp in &self.all {
            let from = lamp.map(|v| v as f32 + 0.5);
            let way = sub(eye, from);
            let far = length(way).max(0.1);
            for side in [1.0, -1.0] {
                let ahead = [c * side, -0.02, s * side];
                let mut d = 1.6;
                while d < LONG && far < 900.0 {
                    let wide = 0.5 + d * 0.045;
                    let pos = add(from, scale(ahead, d));
                    let close = ((length(sub(eye, pos)) - wide) / 3.0).clamp(0.0, 1.0);
                    out.push(Disc { pos, wide: wide * 1.7, high: wide * 1.25, light: PALE, dense: 0.062 * (1.0 - d / LONG) * night * close });
                    d += wide * 0.8;
                }
                let aims = (dot(scale(way, 1.0 / far), ahead) - 0.965) / 0.035;
                if aims > 0.0 {
                    // It grows with the distance, so it stays a point of light far out.
                    let size = 1.2 + far * 0.02 * aims;
                    out.push(Disc { pos: add(from, scale(way, (1.0 / far).min(0.5))), wide: size, high: size, light: PALE, dense: 0.9 * aims * night });
                }
            }
        }
        out
    }
}

/// Hours since dusk or until dawn, whichever is less. Below zero by day.
fn sub_hours(hour: f32) -> f32 {
    if hour > 12.0 { hour - 18.0 } else { 6.0 - hour }
}
