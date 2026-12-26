//! Sleeping: the eyes fall shut, the night passes, and they open again.
//! Rules only.

/// Milliseconds until the eyes are shut, how long they stay so, and until
/// they are open again.
const SHUTS: u32 = 1500;
const STAYS: u32 = 900;
const OPENS: u32 = 1900;

#[derive(Default)]
pub struct Rest {
    since: Option<u32>,
    passed: bool,
}

impl Rest {
    pub fn begin(&mut self, now: u32) {
        *self = Self { since: Some(now), passed: false };
    }

    pub fn sleeps(&self) -> bool {
        self.since.is_some()
    }

    /// True once: now nobody sees how the night is left out.
    pub fn morning(&mut self, now: u32) -> bool {
        let Some(since) = self.since else { return false };
        let t = now.wrapping_sub(since);
        if t >= SHUTS + STAYS + OPENS {
            self.since = None;
        }
        t >= SHUTS && !core::mem::replace(&mut self.passed, t >= SHUTS)
    }

    /// How far the eyes are shut, 0 to 1.
    pub fn lids(&self, now: u32) -> f32 {
        let Some(since) = self.since else { return 0.0 };
        let t = now.wrapping_sub(since) as f32;
        let (shut, open) = (SHUTS as f32, (SHUTS + STAYS) as f32);
        let k = if t < shut { t / shut } else { 1.0 - (t - open).max(0.0) / OPENS as f32 }.clamp(0.0, 1.0);
        k * k * (3.0 - 2.0 * k)
    }
}
