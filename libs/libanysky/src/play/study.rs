//! Moving the plan of all research.

use super::panels::research;
use super::session::Session;
use crate::rules::research::{topic, TOPICS};

impl Session {
    /// Begin where something happens: at the running research, else at the
    /// cheapest one that can be started.
    pub(super) fn show_research(&mut self) {
        let w = &self.world;
        let open = || (0..TOPICS.len() as u8).filter_map(topic).filter(|t| !w.knows(*t) && TOPICS[*t as usize].after.is_none_or(|t| w.knows(t)));
        let first = w.studying.map(|s| s.0).or_else(|| open().min_by_key(|t| TOPICS[*t as usize].crowns));
        self.slides = false;
        self.plan_at = first.map_or([0.0; 2], |t| research::around(t, self.cam.size, self.scale));
    }

    /// Move the plan by this many pixels.
    pub(super) fn slide(&mut self, by: [f32; 2]) {
        let at = research::held(self.plan_at, self.cam.size, self.scale);
        self.plan_at = research::held([0, 1].map(|i| at[i] + by[i] / self.scale), self.cam.size, self.scale);
    }

    /// One notch of the wheel.
    pub(super) fn roll(&mut self, by: f32) {
        let way = by * 64.0 * self.scale;
        self.slide(if research::lies(self.cam.size, self.scale) { [way, 0.0] } else { [0.0, way] });
    }
}
