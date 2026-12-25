//! What moves on a laboratory: the liquid in the flask with its colour.

use super::flesh::Stand;
use super::movers::Movers;
use crate::block;
use crate::lab::{Vessel, ROOM};
use crate::math::*;
use crate::physics::Cell;
use crate::textures::{DARK, FLAME, RED, SHIRT, SKIN, TROUSERS};

/// Middle of the flask and top of the burner in a cell.
pub const FLASK: V3 = [0.4, 1.3, 0.5];
pub const BURNER: V3 = [0.4, 1.0, 0.5];
const RADIUS: f32 = 0.13;

/// Material that has the colour of the liquid.
fn juice(v: &Vessel) -> block::Id {
    match v.ph() {
        None if v.heat > 500.0 => FLAME,
        None => DARK,
        Some(p) if p < 3.0 => RED,
        Some(p) if p < 5.5 => SKIN,
        Some(p) if p < 6.6 => SHIRT + 4,
        Some(p) if p < 7.6 => TROUSERS,
        Some(p) if p < 10.0 => SHIRT + 1,
        _ => SHIRT + 2,
    }
}

impl Movers {
    pub fn flask(&mut self, at: Cell, v: &Vessel, now: u32) {
        let pos = add(at.map(|k| k as f32), FLASK);
        let far = length(sub(pos, self.eye));
        let on = Stand { pos, turn: Turn::NONE, size: 1.0, hurt: false, sides: if far < 6.0 { 14 } else { 8 } };
        let ball = |k: f32| (([0.0, -RADIUS * (1.0 - k * 2.0), 0.0]), RADIUS * 2.0 * sqrt((k * (1.0 - k)).max(0.004)));
        let fill = (v.full() / ROOM).clamp(0.0, 0.94);
        if fill > 0.02 {
            let wave = sin_cos((now % 6283) as f32 * 0.012).0 * 0.012 * v.fizz;
            let rings: [_; 6] = core::array::from_fn(|i| {
                let (at, r) = ball(0.02 + (fill + wave - 0.02).max(0.02) * i as f32 / 5.0);
                (at, r * 0.95, r * 0.95)
            });
            self.tube(&on, &rings, juice(v), 0.0);
            // Bubbles break at the surface.
            for i in 0..(v.fizz * 6.0) as u32 {
                let (s, c) = sin_cos(i as f32 * 2.4 + (now / 160) as f32);
                let (top, r) = ball(fill);
                self.bead(&on, add(top, [s * r * 0.6, 0.006, c * r * 0.6]), [0.012; 3], block::SNOW);
            }
        }
        // Light on the edges of the glass.
        for (k, turn) in [(0.0f32, 0.6f32), (2.09, 0.6), (4.19, 0.6)] {
            let (s, c) = sin_cos(k + turn);
            for w in 0..8 {
                let point = |i: i32| {
                    let (at, r) = ball(0.04 + i as f32 * 0.11);
                    add(add(pos, at), [s * r * 1.01, 0.0, c * r * 1.01])
                };
                crate::mesh::beam(&mut self.vertices, point(w), point(w + 1), 0.0022, 0.0044, block::SNOW);
            }
        }
        for (y, r) in [(0.13, 0.045), (0.24, 0.045), (0.25, 0.056)] {
            self.tube(&on, &[([0.0, y - 0.004, 0.0], r, r), ([0.0, y + 0.004, 0.0], r, r)], block::SNOW, 0.0);
        }
    }
}
