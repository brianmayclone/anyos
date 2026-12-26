//! A protective suit on the body of somebody: hood, window, filter and the
//! bag on the back. Its cloth is the shirt and the trousers of `human`.

use super::flesh::Stand;
use super::movers::Movers;
use crate::block;
use crate::math::*;
use crate::textures::{DARK, METAL, SHIRT, TROUSERS};

impl Movers {
    /// `nod` turns the head like in `figures.rs`.
    pub(super) fn suit(&mut self, on: &Stand, nod: f32) {
        let cloth = SHIRT + 2;
        let (s, c) = sin_cos(nod);
        let head = |x: f32, y: f32, z: f32| [x, 1.46 + y * c - z * s, y * s + z * c];
        // The hood falls onto the shoulders.
        self.tube(on, &[
            ([0.0, 1.36, 0.0], 0.225, 0.155),
            ([0.0, 1.45, 0.0], 0.175, 0.145),
            (head(0.0, 0.1, 0.0), 0.152, 0.165),
            (head(0.0, 0.22, 0.005), 0.162, 0.178),
            (head(0.0, 0.33, 0.01), 0.128, 0.142),
            (head(0.0, 0.385, 0.012), 0.05, 0.055),
        ], cloth, 0.02);
        // A window in a dark frame, with a streak of light on it.
        self.bead(on, head(0.0, 0.2, -0.135), [0.118, 0.082, 0.05], DARK);
        self.bead(on, head(0.0, 0.203, -0.158), [0.1, 0.064, 0.036], TROUSERS);
        self.bead(on, head(-0.045, 0.232, -0.186), [0.026, 0.009, 0.007], block::SNOW);
        // The filter in front of the mouth.
        self.bead(on, head(0.0, 0.085, -0.165), [0.05, 0.046, 0.045], DARK);
        self.bead(on, head(0.0, 0.08, -0.205), [0.036, 0.034, 0.018], METAL);
        // A bag on the back, a belt, and tight cuffs above the boots.
        self.tube(on, &[([0.0, 0.98, 0.17], 0.12, 0.06), ([0.0, 1.0, 0.175], 0.14, 0.075), ([0.0, 1.27, 0.175], 0.14, 0.075), ([0.0, 1.3, 0.17], 0.1, 0.05)], DARK, 0.0);
        self.tube(on, &[([0.0, 0.98, 0.0], 0.196, 0.142), ([0.0, 1.01, 0.0], 0.196, 0.142)], DARK, 0.0);
    }
}
