//! How far legs and arms swing. Whoever stops puts the feet down softly
//! instead of standing with one leg in the air.

use alloc::collections::BTreeMap;

/// Milliseconds between two pictures of somebody who has stopped.
const STANDS: u32 = 90;
/// How fast a step begins and ends, as a part of the full swing in a second.
const EASES: f32 = 6.0;
/// Milliseconds after which somebody who was not drawn is forgotten.
const GONE: u32 = 3000;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Walker {
    Creature(u32),
    Person(u32),
}

struct Step {
    stride: f32,
    moved: u32,
    drawn: u32,
    share: f32,
}

#[derive(Default)]
pub struct Footing {
    steps: BTreeMap<Walker, Step>,
}

impl Footing {
    /// Part of the full swing, 0 for somebody who stands.
    pub fn swing(&mut self, who: Walker, stride: f32, now: u32) -> f32 {
        let step = self.steps.entry(who).or_insert(Step { stride, moved: now.wrapping_sub(STANDS), drawn: now, share: 0.0 });
        if (stride - step.stride).abs() > 0.002 {
            (step.stride, step.moved) = (stride, now);
        }
        let goal = (now.wrapping_sub(step.moved) < STANDS) as u8 as f32;
        let most = now.wrapping_sub(step.drawn) as f32 * 0.001 * EASES;
        step.share += (goal - step.share).clamp(-most, most);
        step.drawn = now;
        step.share
    }

    /// Forget everybody who is not drawn any more.
    pub fn sweep(&mut self, now: u32) {
        self.steps.retain(|_, s| now.wrapping_sub(s.drawn) < GONE);
    }
}
