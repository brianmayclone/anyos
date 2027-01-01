//! Sunflowers know the way to the still lake. Whoever stands among them by day
//! without a step sees them turn there after a while. At night they always do.

use crate::math::{self, V3};

/// Milliseconds somebody has to stand still, a head turns, and points there.
pub const WAIT: f32 = 30_000.0;
pub const TURN: f32 = 6_000.0;
pub const POINT: f32 = 10_000.0;
/// Blocks to the closest sunflower, and how far a step begins.
pub const CLOSE: f32 = 6.0;
const STEP: f32 = 0.15;
/// Hours around night in which they turn there and back.
const DUSK: [f32; 2] = [17.6, 18.0];
const DAWN: [f32; 2] = [6.0, 6.4];

/// How far they have turned to the lake because of the hour.
pub fn night(hour: f32) -> f32 {
    let part = |[from, to]: [f32; 2]| ease((hour - from) / (to - from));
    if hour < 12.0 { 1.0 - part(DAWN) } else { part(DUSK) }
}

fn ease(k: f32) -> f32 {
    let k = k.clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

#[derive(Default)]
pub struct Beckon {
    at: Option<V3>,
    /// How long nobody has moved.
    still: f32,
    /// 0 to the sun, 1 to the lake.
    turned: f32,
    /// How long they have pointed there.
    held: f32,
    /// They did it for whoever stands here. The next time needs a step first.
    done: bool,
}

impl Beckon {
    /// Some milliseconds later. Returns how far they are turned.
    pub fn step(&mut self, feet: V3, close: bool, hour: f32, dt: f32) -> f32 {
        let night = night(hour);
        let moved = self.at.is_none_or(|at| math::length(math::sub(at, feet)) > STEP);
        if moved || !close || night > 0.0 {
            (self.at, self.still, self.held, self.done) = (Some(feet), 0.0, 0.0, false);
        } else if !self.done {
            self.still += dt;
        }
        let wants = self.still >= WAIT && !self.done;
        self.turned = (self.turned + (if wants { dt } else { -dt }) / TURN).clamp(0.0, 1.0);
        if wants && self.turned >= 1.0 {
            self.held += dt;
            self.done = self.held >= POINT;
        }
        ease(self.turned).max(night)
    }
}

/// How far around it is from one direction to another. The short way at first,
/// after that the same side again, though the sun goes on meanwhile.
pub fn around(from: V3, to: V3, last: Option<f32>) -> f32 {
    use core::f32::consts::{PI, TAU};
    let angle = |v: V3| math::atan2(v[0], v[2]);
    let (mut way, near) = (angle(to) - angle(from), last.unwrap_or(0.0));
    while way - near > PI {
        way -= TAU;
    }
    while way - near < -PI {
        way += TAU;
    }
    way
}

/// Where a head looks between two directions, `way` around.
pub fn between(from: V3, to: V3, way: f32, k: f32) -> V3 {
    use core::f32::consts::TAU;
    let (s, c) = math::sin_cos((math::atan2(from[0], from[2]) + way * k + 2.0 * TAU) % TAU);
    let rise = from[1] + (to[1] - from[1]) * k;
    let flat = math::sqrt((1.0 - rise * rise).max(0.0));
    [s * flat, rise, c * flat]
}
