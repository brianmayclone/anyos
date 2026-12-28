//! What the eye sees sharply. The far distance is always a little soft. Who
//! looks at something close sees everything behind it blurred, the more the
//! closer it is.

/// Up to this distance looking at something takes the sharpness from the rest.
const CLOSE: f32 = 7.0;
/// Seconds until the eye has got used to another distance.
const TIME: f32 = 0.35;

#[derive(Default)]
pub struct Focus {
    /// 0 for looking into the distance, 1 for something right before the eye.
    close: f32,
    /// How far away the last close thing is.
    away: f32,
    then: Option<u32>,
}

/// Blur grows from `start` on and reaches `most` after a way of `1 / rate`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ramp {
    pub start: f32,
    pub rate: f32,
    pub most: f32,
}

impl Ramp {
    #[allow(dead_code)] // Tests ask it.
    pub fn at(&self, z: f32) -> f32 {
        ((z - self.start) * self.rate).clamp(0.0, 1.0) * self.most
    }

}

impl Focus {
    /// Look at something in the distance `seen`, or at nothing close.
    pub fn look(&mut self, seen: Option<f32>, now: u32) {
        let passed = self.then.replace(now).map_or(1.0, |then| now.wrapping_sub(then) as f32 * 0.001);
        let part = (passed / TIME).clamp(0.0, 1.0);
        let goal = seen.map_or(0.0, |away| (1.0 - away / CLOSE).clamp(0.0, 1.0));
        if let Some(away) = seen {
            // Nothing to come from while the eye looks into the distance.
            let part = if self.close < 0.02 { 1.0 } else { part };
            self.away += (away - self.away) * part;
        }
        self.close += (goal - self.close) * part;
    }

    /// The soft distance, and what lies behind the thing in view.
    pub fn ramps(&self) -> [Ramp; 2] {
        [
            Ramp { start: 70.0, rate: 1.0 / 260.0, most: 0.6 },
            Ramp { start: self.away * 2.0 + 3.0, rate: 1.0 / (self.away * 5.0 + 10.0), most: self.close },
        ]
    }
}
