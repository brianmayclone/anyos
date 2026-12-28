//! Lighthouses: a lamp under power, high above the ground and close to wide
//! water, sends a beam around at night that is seen from far out. Here is where
//! they stand; `render::lighthouse` draws the beams.

use alloc::vec::Vec;

use crate::math::*;
use crate::physics::Cell;
use crate::world::{World, SEA_LEVEL};

/// Blocks above the water, and above the ground it stands on.
pub const HIGH: i32 = 18;
const TOWER: i32 = 12;
/// Water has to be this close, in so many of sixteen directions.
const SHORE: [i32; 3] = [10, 20, 30];
const WET: usize = 3;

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
}
