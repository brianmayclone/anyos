//! Notices when a graphics card cannot keep up for a while, so that "Auto"
//! can draw fewer points.

/// Pictures per second below which the game does not feel smooth.
const SLOW: f32 = 40.0;
/// Seconds of that until something happens. Loading takes shorter.
const PATIENCE: u8 = 8;
/// How often it can get cheaper.
const STEPS: u8 = 3;

/// What a rate says about the card if the game or the monitor allows `most`,
/// 0 for no limit. A card that reaches it could do more.
pub fn felt(fps: f32, most: u32) -> f32 {
    if most > 0 && fps >= most as f32 * 0.9 { fps.max(60.0) } else { fps }
}

#[derive(Clone, Copy, Default)]
pub struct Strain {
    seconds: u8,
    /// 0 for a card that keeps up. It never goes back by itself, or the
    /// picture would change to and fro.
    pub step: u8,
}

impl Strain {
    /// A second is over. True if the step has changed.
    pub fn second(&mut self, fps: f32) -> bool {
        self.seconds = if fps < SLOW { self.seconds + 1 } else { self.seconds.saturating_sub(2) };
        let on = self.seconds >= PATIENCE;
        if on {
            self.seconds = 0;
        }
        let more = on && self.step < STEPS;
        self.step += more as u8;
        more
    }
}
