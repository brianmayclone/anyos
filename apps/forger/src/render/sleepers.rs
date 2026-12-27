//! Somebody in bed: on the back, below a blanket.

use super::flesh::Stand;
use super::movers::Movers;
use crate::math::*;
use crate::sim::beds::Berth;
use crate::textures::{RED, WOOL};

/// Turned from upright onto the back.
pub fn on_the_back(on: Stand, berth: &Berth) -> Stand {
    let back = [0.0, -1.0, 0.0];
    let up = berth.up;
    let side = [up[1] * back[2] - up[2] * back[1], up[2] * back[0] - up[0] * back[2], up[0] * back[1] - up[1] * back[0]];
    Stand { pos: add(berth.feet, [0.0, 0.14, 0.0]), turn: Turn([side, up, back]), ..on }
}

impl Movers {
    /// The blanket follows the body and rises with the breath.
    pub fn blanket(&mut self, on: &Stand, now: u32, id: u32) {
        let breath = sin_cos((now % 1_000_000) as f32 * 0.0014 + id as f32).0 * 0.012;
        self.tube(on, &[
            // Tucked in at the feet: the end is closed.
            ([0.0, -0.05, -0.04], 0.02, 0.01),
            ([0.0, -0.04, -0.04], 0.31, 0.1),
            ([0.0, 0.03, -0.05], 0.36, 0.16),
            ([0.0, 0.14, -0.05], 0.37, 0.18),
            ([0.0, 0.7, -0.01], 0.37, 0.16),
            ([0.0, 1.05, -0.01], 0.38, 0.17 + breath),
            ([0.0, 1.22, -0.01], 0.37, 0.17 + breath),
        ], RED, 0.0);
        self.tube(on, &[([0.0, 1.2, -0.012], 0.375, 0.178 + breath), ([0.0, 1.31, -0.01], 0.36, 0.165 + breath), ([0.0, 1.33, 0.02], 0.2, 0.1)], WOOL, 0.0);
    }
}
