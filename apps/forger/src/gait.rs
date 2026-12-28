//! Walking and running: the forward key is tapped twice and held. Rules only.

/// How high the eyes are above the feet.
pub const EYE_HEIGHT: f32 = 1.62;

/// Milliseconds between the two taps at most.
const TWICE: u32 = 320;
/// How much faster than walking, on the ground and in the air.
pub const RUNS: f32 = 1.65;
pub const RUSHES: f32 = 2.0;
/// How much wider the view gets, and how fast.
const WIDER: f32 = 0.09;
const EASES: f32 = 6.0;

#[derive(Default)]
pub struct Gait {
    pub fast: bool,
    tapped: Option<u32>,
    /// 0 walking, 1 running, for the eye.
    share: f32,
}

impl Gait {
    /// The key goes down. A held key says so again and again, `held` tells.
    pub fn press(&mut self, held: bool, now: u32) {
        if held {
            return;
        }
        self.fast = self.tapped.is_some_and(|t| now.wrapping_sub(t) <= TWICE);
        self.tapped = Some(now);
    }

    pub fn release(&mut self) {
        self.fast = false;
    }

    /// All keys were let go, as for a menu.
    pub fn stop(&mut self) {
        self.fast = false;
        self.tapped = None;
    }

    /// `moves` is whether somebody really runs now.
    pub fn step(&mut self, moves: bool, dt: f32) {
        let goal = moves as u8 as f32;
        self.share += (goal - self.share) * (dt * EASES).min(1.0);
    }

    /// The field of view, compared to walking.
    pub fn view(&self) -> f32 {
        1.0 + WIDER * self.share
    }
}
