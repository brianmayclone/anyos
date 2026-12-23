//! How a scrolled view runs out after a notch of the wheel. The way depends
//! only on the notches, not on how often the view is painted.

/// Speed that one notch adds, and the most that it can add up to, in pixels
/// per second.
const NOTCH: i64 = 1300;
const FASTEST: i64 = 9000;
/// Below this speed the view stands still.
const SLOWEST: i64 = 28;
/// The speed falls to about a third within this time in milliseconds.
const DECAY: i64 = 106;
/// A longer break between two frames does not count, so that a view does not
/// jump after a hang.
const LONGEST_FRAME: u32 = 250;
/// Speeds and ways are kept in fractions of a pixel.
const ONE: i64 = 1 << 16;

#[derive(Clone, Copy, Default)]
pub struct Glide {
    speed: i64,
    way: i64,
    last_ms: u32,
}

impl Glide {
    /// Add notches of the wheel. Positive values move down. A notch against
    /// the movement ends it first.
    pub fn push(&mut self, notches: i32, now_ms: u32) {
        let speed = notches as i64 * NOTCH * ONE;
        if self.speed == 0 || (self.speed > 0) != (speed > 0) {
            *self = Self { last_ms: now_ms, ..Self::default() };
        }
        self.speed = (self.speed + speed).clamp(-FASTEST * ONE, FASTEST * ONE);
    }

    pub fn active(&self) -> bool {
        self.speed != 0
    }

    /// The whole pixels to move since the last call.
    pub fn advance(&mut self, now_ms: u32) -> i32 {
        let elapsed = now_ms.wrapping_sub(self.last_ms).min(LONGEST_FRAME);
        self.last_ms = now_ms;
        for _ in 0..elapsed {
            self.way += self.speed / 1000;
            self.speed -= self.speed / DECAY;
        }
        if self.speed.abs() < SLOWEST * ONE {
            self.speed = 0;
        }
        let pixels = self.way / ONE;
        self.way -= pixels * ONE;
        pixels as i32
    }
}
