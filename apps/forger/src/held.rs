//! The name of what was just chosen from the bar, shown for a moment.
//! Rules only.

use crate::block::Id;

/// Milliseconds it stays, and how long it fades at the end.
const STAYS: u32 = 1900;
const FADES: u32 = 450;

#[derive(Default)]
pub struct Held {
    last: Option<(usize, Option<Id>)>,
    since: Option<u32>,
}

impl Held {
    /// What is chosen now: the slot, and what lies in it.
    pub fn watch(&mut self, slot: usize, id: Option<Id>, now: u32) {
        let what = Some((slot, id));
        // The last piece of something is no choice.
        if self.last.is_some_and(|l| Some(l) != what) && id.is_some() {
            self.since = Some(now);
        }
        self.last = what;
    }

    /// How clearly the name is seen, 0 to 1.
    pub fn seen(&self, now: u32) -> f32 {
        let Some(since) = self.since else { return 0.0 };
        let left = (STAYS + FADES).saturating_sub(now.wrapping_sub(since));
        (left as f32 / FADES as f32).min(1.0)
    }
}
