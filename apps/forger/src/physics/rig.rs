//! Cloth in the wind: how well a sail pulls on every course. Rules only.

use crate::math::*;

/// Blocks per second of a wind of strength 1.
pub const GALE: f32 = 11.0;
/// Cloth that moves one unit of weight as fast as it gets.
const PLENTY: f32 = 0.9;

/// Cloth of a craft, in blocks.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Rig {
    /// Spread across the course, as on tall ships.
    pub across: usize,
    /// Spread along the keel, which goes closer to the wind.
    pub along: usize,
}

/// Pull of cloth across the course, 1 before the wind. `with` is 1 with the
/// wind from behind and -1 with it right ahead, where the cloth slows down.
pub fn across(with: f32) -> f32 {
    if with < -0.3 { (with + 0.3) * 0.35 } else { (with + 0.3).min(1.0) }
}

/// Pull of cloth along the keel, best with the wind from the side.
pub fn along(with: f32) -> f32 {
    let beam = sqrt((1.0 - with * with).max(0.0));
    let close = ((with + 0.78) / 0.35).clamp(0.0, 1.0);
    (beam * close).max(with * 0.45).max(0.0)
}

impl Rig {
    pub fn is_bare(&self) -> bool {
        self.across + self.along == 0
    }

    /// Speed the wind alone gives a craft that looks along `ahead`, and how
    /// far it leans, to the right above zero.
    pub fn drive(&self, ahead: V3, wind: [f32; 2], mass: f32) -> (f32, f32) {
        let strength = length([wind[0], 0.0, wind[1]]);
        let all = (self.across + self.along) as f32;
        if all == 0.0 || strength < 0.01 {
            return (0.0, 0.0);
        }
        let with = ((ahead[0] * wind[0] + ahead[2] * wind[1]) / strength).clamp(-1.0, 1.0);
        let side = (wind[1] * ahead[0] - wind[0] * ahead[2]) / strength;
        let pull = (self.across as f32 * across(with) + self.along as f32 * along(with)) / all;
        let enough = (all * PLENTY / mass.max(0.1)).min(1.0);
        let lean = side * strength * enough * (0.06 + 0.12 * self.along as f32 / all);
        (pull * enough * strength * GALE, lean)
    }
}
