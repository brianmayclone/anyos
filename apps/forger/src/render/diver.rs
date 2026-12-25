//! Diving gear on the body of somebody: bottle, straps, hose and mask.

use super::flesh::Stand;
use super::movers::Movers;
use crate::block;
use crate::math::*;
use crate::textures::{DARK, METAL, SHIRT, TROUSERS};

impl Movers {
    /// `nod` turns the head like in `figures.rs`.
    pub(super) fn diving_gear(&mut self, on: &Stand, nod: f32) {
        let yellow = SHIRT + 2;
        self.tube(on, &[
            ([0.0, 0.84, 0.215], 0.05, 0.05),
            ([0.0, 0.88, 0.215], 0.086, 0.086),
            ([0.0, 1.3, 0.215], 0.086, 0.086),
            ([0.0, 1.38, 0.215], 0.045, 0.045),
        ], yellow, 0.0);
        self.tube(on, &[([0.0, 1.37, 0.215], 0.024, 0.024), ([0.0, 1.45, 0.215], 0.024, 0.024)], METAL, 0.0);
        self.bead(on, [0.0, 1.45, 0.215], [0.05, 0.02, 0.02], DARK);
        for y in [0.97, 1.22] {
            self.tube(on, &[([0.0, y, 0.215], 0.091, 0.091), ([0.0, y + 0.03, 0.215], 0.091, 0.091)], DARK, 0.0);
        }
        // Straps around the chest.
        self.tube(on, &[([0.0, 0.99, 0.0], 0.19, 0.138), ([0.0, 1.03, 0.0], 0.19, 0.138)], DARK, 0.0);
        let (s, c) = sin_cos(nod);
        let head = |x: f32, y: f32, z: f32| [x, 1.46 + y * c - z * s, y * s + z * c];
        // The mask, its glass and the band around the head.
        self.bead(on, head(0.0, 0.195, -0.128), [0.088, 0.05, 0.03], DARK);
        self.bead(on, head(0.0, 0.197, -0.146), [0.072, 0.036, 0.02], TROUSERS);
        self.bead(on, head(-0.03, 0.212, -0.162), [0.014, 0.007, 0.006], block::SNOW);
        self.tube(on, &[(head(0.0, 0.185, 0.008), 0.133, 0.142), (head(0.0, 0.205, 0.008), 0.133, 0.142)], DARK, 0.0);
        self.bead(on, head(0.0, 0.1, -0.135), [0.034, 0.024, 0.03], DARK);
        // The hose runs over the shoulder.
        let way = [head(0.03, 0.1, -0.135), [0.17, 1.5, -0.08], [0.17, 1.52, 0.08], [0.05, 1.45, 0.215]];
        for w in way.windows(2) {
            let place = |p: V3| add(on.pos, on.turn.apply(p));
            crate::mesh::beam(&mut self.vertices, place(w[0]), place(w[1]), 0.012, 0.024, DARK);
        }
    }
}
