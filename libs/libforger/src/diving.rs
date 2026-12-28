//! Breath below the surface: what the lungs hold, and gear with a bottle that
//! is worn on the back. Knows nothing of drawing or the network.

/// Seconds a breath lasts, and seconds of air in a full bottle.
pub const LUNGS: f32 = 12.0;
pub const BOTTLE: f32 = 240.0;
/// Seconds between two breaths out.
pub const RHYTHM: f32 = 3.4;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Breath {
    pub air: f32,
    pub bottle: f32,
    /// The gear is on the back and not in a bag.
    pub worn: bool,
}

impl Default for Breath {
    fn default() -> Self {
        Self { air: LUNGS, bottle: BOTTLE, worn: false }
    }
}

impl Breath {
    /// Returns whether there is nothing left to breathe.
    pub fn step(&mut self, submerged: bool, dt: f32) -> bool {
        if !submerged {
            self.air = (self.air + dt * 4.0).min(LUNGS);
            // A small pump fills the bottle again.
            self.bottle = (self.bottle + dt * 6.0).min(BOTTLE);
            return false;
        }
        if self.worn && self.bottle > 0.0 {
            self.bottle = (self.bottle - dt).max(0.0);
            self.air = (self.air + dt * 4.0).min(LUNGS);
        } else {
            self.air = (self.air - dt).max(0.0);
        }
        self.air == 0.0
    }

    /// 0 while all is well, 1 when the senses fade.
    pub fn faint(&self) -> f32 {
        (1.0 - self.air / (LUNGS * 0.45)).clamp(0.0, 1.0)
    }
}
