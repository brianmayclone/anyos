//! The lantern at the still lake. It is lit as long as the sun is down.

use super::flesh::Stand;
use super::movers::Movers;
use crate::block;
use crate::math::*;
use crate::textures::{DARK, FLAME, METAL};

/// Length of the cord.
const CORD: f32 = 0.62;

pub fn lit(hour: f32) -> bool {
    !(6.4..17.4).contains(&hour)
}

impl Movers {
    /// Draw it with the air moving it a little. Hands back where its light is.
    pub fn lantern(&mut self, at: V3, lit: bool, now: u32) -> V3 {
        let t = (now % 3_600_000) as f32 * 0.001;
        let strong = 0.02 + 0.03 * length([self.wind[0], 0.0, self.wind[1]]).min(2.0);
        let (a, b) = (sin_cos(t * 1.7).0 * strong, sin_cos(t * 1.3 + 0.8).0 * strong * 0.6);
        let up = normalize([a, 1.0, b]);
        let right = normalize(cross(up, [0.0, 0.0, 1.0]));
        let hook = add(at, [0.0, CORD, 0.0]);
        let middle = sub(hook, scale(up, CORD));
        let on = Stand { pos: middle, turn: Turn([right, up, cross(right, up)]), size: 1.0, hurt: false, sides: 10 };
        self.mark(super::motion::Whose::Group(6));
        self.tube(&on, &[([0.0, 0.2, 0.0], 0.007, 0.007), ([0.0, CORD, 0.0], 0.007, 0.007)], DARK, 0.0);
        self.tube(&on, &[([0.0, -0.17, 0.0], 0.075, 0.075), ([0.0, -0.14, 0.0], 0.08, 0.08), ([0.0, -0.125, 0.0], 0.06, 0.06)], METAL, 0.0);
        self.tube(&on, &[([0.0, 0.1, 0.0], 0.085, 0.085), ([0.0, 0.125, 0.0], 0.08, 0.08), ([0.0, 0.2, 0.0], 0.02, 0.02)], METAL, 0.0);
        for (x, z) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            self.tube(&on, &[([x * 0.068, -0.13, z * 0.068], 0.005, 0.005), ([x * 0.068, 0.11, z * 0.068], 0.005, 0.005)], DARK, 0.0);
        }
        if lit {
            self.cuboid(middle, &on.turn, [0.034, 0.075, 0.034], FLAME, 1.0, 0x3F);
        } else {
            self.tube(&on, &[([0.0, -0.13, 0.0], 0.02, 0.02), ([0.0, -0.02, 0.0], 0.02, 0.02)], block::WOOL, 0.0);
        }
        middle
    }
}
