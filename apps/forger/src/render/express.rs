//! The electric train: smooth bodies of white lacquer with a dark band of
//! windows and a red line, a long nose, and an arm on the roof that reaches
//! for the wire.

use super::{Frame, EXPRESS, SALOON};
use crate::block::CABLE;
use crate::math::*;
use crate::physics::overhead::HIGH;
use crate::physics::rail::TOP;
use crate::physics::train::size;
use crate::textures::{DARK, FLAME, LAMP_LIT, METAL, RED};

/// One side of a cut through the body, from the skirt to the middle of the
/// roof, and what the piece above each point is made of.
const CUT: [(f32, f32); 10] = [(0.40, 0.2), (0.465, 0.5), (0.475, 0.64), (0.477, 0.71), (0.476, 1.0), (0.46, 1.42), (0.43, 1.6), (0.33, 1.76), (0.17, 1.84), (0.0, 1.86)];
const LACQUER: [u16; 9] = [DARK, EXPRESS, RED, EXPRESS, DARK, EXPRESS, EXPRESS, EXPRESS, EXPRESS];
const WINDOW: usize = 4;
/// The eye of the driver, see `seats` of trains.
const DRIVER: V3 = [0.0, 1.64, -0.72];
/// Length of the nose, and how finely it is bent.
const NOSE: f32 = 1.25;
const BENT: usize = 10;

/// How wide and how high the nose is at `t`, zero is its beginning.
fn nose(t: f32) -> (f32, f32) {
    let round = |v: f32| sqrt((1.0 - v * v).max(0.0));
    (0.30 + 0.70 * round(t * 0.98), 0.36 + 0.64 * (1.0 - t * t * (1.7 - 0.7 * t)))
}

impl Frame<'_> {
    /// A cut at `z`, made smaller by `wide` and `high`.
    fn cut(z: f32, (wide, high): (f32, f32), i: usize, side: f32) -> V3 {
        let (x, y) = CUT[i];
        [x * wide * side, CUT[0].1 + (y - CUT[0].1) * high, z]
    }

    /// One strip of the skin between two cuts.
    fn skin(&mut self, a: (f32, (f32, f32)), b: (f32, (f32, f32)), i: usize, id: crate::block::Id) {
        for side in [-1.0, 1.0] {
            let p = [Self::cut(a.0, a.1, i, side), Self::cut(b.0, b.1, i, side), Self::cut(b.0, b.1, i + 1, side), Self::cut(a.0, a.1, i + 1, side)];
            let mut n = normalize(cross(sub(p[2], p[0]), sub(p[3], p[1])));
            // Outwards, away from the middle of the body.
            let from = [0.0, 0.9, (a.0 + b.0) * 0.5 + 0.3];
            if dot(n, sub(p[0], from)) < 0.0 {
                n = scale(n, -1.0);
            }
            self.face(p, [n; 4], 0.5, 0.5, id);
        }
    }

    /// The body between two ends, with windows along it.
    fn hull(&mut self, from: f32, to: f32, lit: bool) {
        let whole = (1.0, 1.0);
        for (i, id) in LACQUER.iter().enumerate() {
            if i != WINDOW {
                self.skin((from, whole), (to, whole), i, *id);
            }
        }
        // Panes of dark glass with narrow posts, warm light behind them.
        let panes = ((to - from) / 0.5) as usize;
        let wide = (to - from) / panes.max(1) as f32;
        for k in 0..panes {
            let z = from + k as f32 * wide;
            self.skin((z, whole), (z + 0.05, whole), WINDOW, DARK);
            self.skin((z + 0.05, whole), (z + wide, whole), WINDOW, if lit { LAMP_LIT } else { DARK });
        }
        for z in [from, to] {
            // The end walls.
            for side in [-1.0, 1.0] {
                for i in 0..CUT.len() - 1 {
                    let (p, q) = (Self::cut(z, whole, i, side), Self::cut(z, whole, i + 1, side));
                    let way = [0.0, 0.0, if z == from { -1.0 } else { 1.0 }];
                    self.face([p, [0.0, p[1], z], [0.0, q[1], z], q], [way; 4], 0.5, 0.2, DARK);
                }
            }
        }
    }

    /// An axle with plain wheels: behind the skirt only their rims show.
    fn disc(&mut self, z: f32, radius: f32) {
        for x in [-0.33, 0.33f32] {
            self.tube([x, radius, z], 0, radius, 0.034, METAL);
            self.tube([x - 0.036 * x.signum(), radius, z], 0, radius + 0.025, 0.008, METAL);
            self.tube([x, radius, z], 0, radius * 0.8, 0.04, DARK);
        }
        self.tube([0.0, radius, z], 0, 0.03, 0.31, DARK);
    }

    /// Frames below the floor with two axles each.
    fn bogies(&mut self, half: f32) {
        for z in [-half, half] {
            for axle in [z - 0.24, z + 0.24] {
                self.disc(axle, 0.19);
            }
            self.pair([0.4, 0.21, z], [0.025, 0.045, 0.42], DARK);
            for k in [-0.12, 0.12] {
                self.tube([0.41, 0.3, z + k], 1, 0.04, 0.06, METAL);
                self.tube([-0.41, 0.3, z + k], 1, 0.04, 0.06, METAL);
            }
        }
        self.part([0.0, 0.3, 0.0], [0.3, 0.09, half - 0.55], DARK);
    }

    /// A sheet on both sides that is only seen from outside, so that it is
    /// not in the way of somebody in the train.
    fn plate(&mut self, x: f32, [low, high]: [f32; 2], z: f32, half: f32, id: crate::block::Id) {
        for side in [-1.0, 1.0] {
            let at = |y: f32, z: f32| [x * side, y, z];
            self.face([at(low, z - half), at(low, z + half), at(high, z + half), at(high, z - half)], [[side, 0.0, 0.0]; 4], half * 2.0, high - low, id);
        }
    }

    /// A door on both sides, with a step and a line of light above it.
    fn doors(&mut self, z: f32) {
        self.plate(0.483, [0.53, 1.43], z, 0.15, METAL);
        self.plate(0.487, [0.92, 1.36], z, 0.09, DARK);
        self.plate(0.485, [0.48, 0.52], z, 0.16, DARK);
    }

    pub(super) fn saloon(&mut self) {
        let (half, over) = size(SALOON);
        let end = half + over - 0.03;
        self.bogies(half);
        self.hull(-end, end, self.at.steam > 0.05);
        self.doors(-end + 0.3);
        self.doors(end - 0.3);
        // Rubber to the next coach, and boxes of the air conditioning.
        for z in [-end - 0.03, end + 0.03] {
            self.part([0.0, 0.98, z], [0.34, 0.62, 0.05], DARK);
        }
        for z in [-0.7, 0.0, 0.7] {
            self.part([0.0, 1.87, z], [0.2, 0.03, 0.22], METAL);
        }
    }

    pub(super) fn express(&mut self) {
        let (half, over) = size(EXPRESS);
        let end = half + over - 0.03;
        let live = self.at.steam > 0.05;
        self.bogies(half);
        let start = -end + NOSE;
        self.hull(start, end, live);
        self.doors(end - 0.3);
        self.doors(start + 0.24);
        self.part([0.0, 0.98, end + 0.03], [0.34, 0.62, 0.05], DARK);
        let ahead = self.at.speed >= -0.1;
        let bent = if self.near { BENT } else { BENT / 2 };
        let at = |k: usize| {
            let t = k as f32 / bent as f32;
            (start - t * NOSE, nose(t))
        };
        for k in 0..bent {
            let t = (k as f32 + 0.5) / bent as f32;
            for (i, id) in LACQUER.iter().enumerate() {
                // The windscreen lies in the slope of the nose, the band of
                // windows runs out into it.
                let glass = i >= 6 && (0.12..0.5).contains(&t) || i == WINDOW && t < 0.42;
                // Lamps lie in the skin: white ahead, red behind.
                let lamp = i == 2 && live && (0.62..0.82).contains(&t);
                let id = if lamp { if ahead { FLAME } else { RED } } else if glass { DARK } else if i == WINDOW { EXPRESS } else { *id };
                self.skin(at(k), at(k + 1), i, id);
            }
        }
        // Tip, lights and the flap of the coupling.
        let (z, small) = at(bent);
        for side in [-1.0, 1.0] {
            for i in 0..CUT.len() - 1 {
                let (p, q) = (Self::cut(z, small, i, side), Self::cut(z, small, i + 1, side));
                self.face([p, [0.0, p[1], z], [0.0, q[1], z], q], [[0.0, 0.0, -1.0]; 4], 0.2, 0.1, EXPRESS);
            }
        }
        self.arm(0.35);
        if length(sub(self.out.eye, self.at.point(DRIVER))) < 0.4 {
            self.desk(live);
        }
    }

    /// What the driver sees of the own car: floor, desk and pillars.
    fn desk(&mut self, live: bool) {
        self.part([0.0, 0.5, -0.85], [0.44, 0.02, 0.75], DARK);
        self.part([0.0, 0.86, -1.27], [0.4, 0.2, 0.12], DARK);
        // Walls up to the windows, and a wall behind the seat.
        self.pair([0.43, 0.76, -0.85], [0.015, 0.28, 0.62], EXPRESS);
        self.part([0.0, 1.15, -0.08], [0.44, 0.65, 0.02], EXPRESS);
        self.tilted([0.0, 1.09, -1.23], [0.4, 0.015, 0.17], DARK, -0.35);
        for (x, wide) in [(-0.2, 0.09), (0.0, 0.07), (0.2, 0.09)] {
            self.tilted([x, 1.115, -1.225], [wide, 0.006, 0.07], if live { LAMP_LIT } else { METAL }, -0.35);
        }
        // The lever in the driver's hand.
        self.beam([0.32, 1.1, -1.16], [0.32, 1.2, -1.1], 0.012, METAL);
        self.tube([0.32, 1.21, -1.095], 0, 0.02, 0.035, RED);
        for x in [-0.36, 0.36] {
            self.beam([x, 1.05, -1.4], [x * 0.92, 1.8, -0.95], 0.022, DARK);
        }
    }

    /// The arm on the roof: up to the wire while there is one.
    fn arm(&mut self, z: f32) {
        self.part([0.0, 1.88, z], [0.24, 0.02, 0.34], DARK);
        for (x, k) in [(-0.18, -0.26), (0.18, -0.26), (-0.18, 0.26), (0.18, 0.26)] {
            self.tube([x, 1.93, z + k], 1, 0.03, 0.04, RED);
        }
        let wire = HIGH - TOP;
        let top = if self.at.burns { wire - 0.035 } else { 2.06 };
        let foot = [0.0, 1.97, z + 0.26];
        let knee = [0.0, 1.97 + (top - 1.97) * 0.45, z - 0.38];
        let head = [0.0, top - 0.03, z + 0.12];
        self.beam(foot, knee, 0.022, METAL);
        for x in [-0.1, 0.1] {
            self.beam([x * 0.4, knee[1], knee[2]], [x, head[1], head[2]], 0.013, METAL);
        }
        self.tube(knee, 0, 0.026, 0.06, DARK);
        for k in [-0.07, 0.07] {
            self.part([0.0, top, head[2] + k], [0.3, 0.014, 0.018], CABLE);
            for x in [-0.33, 0.33] {
                self.part([x, top - 0.03, head[2] + k], [0.04, 0.012, 0.016], DARK);
            }
        }
    }
}
