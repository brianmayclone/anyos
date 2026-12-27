//! Values of the running animations at this moment. A layout that happens
//! between two frames shows them instead of what the sheets say.

use super::{apply_timing, keyframes, JsRuntime};
use crate::css::{Declaration, KeyframeSet};
use alloc::{vec, vec::Vec};

impl JsRuntime {
    /// What the last frame set, without going on in time. Animations that
    /// ended are either among the completed ones or have no value any more.
    pub(crate) fn running_values(&self, sets: &[KeyframeSet], styles: &[crate::style::ComputedStyle]) -> Vec<(usize, Vec<Declaration>)> {
        let mut values = Vec::new();
        for anim in &self.active_animations {
            let duration = u64::from(anim.duration_ms);
            let delay = u64::from(anim.delay_ms);
            let Some(set) = sets.iter().find(|set| set.name == anim.keyframe_name) else { continue };
            if duration == 0 || anim.elapsed_ms < delay && !anim.fill_backwards {
                continue;
            }
            let elapsed = anim.elapsed_ms.saturating_sub(delay);
            let reverse = anim.reverse ^ (anim.alternate && elapsed / duration % 2 == 1);
            let progress = (elapsed % duration * 1000 / duration) as i32;
            let progress = if reverse { 1000 - progress } else { progress };
            values.push((anim.node_id, keyframes::values(set, anim.node_id, styles, anim.timing, progress)));
        }
        for change in &self.active_transitions {
            let elapsed = change.elapsed_ms.saturating_sub(u64::from(change.delay_ms));
            let progress = match change.duration_ms {
                0 => if change.elapsed_ms < u64::from(change.delay_ms) { 0 } else { 1000 },
                duration => (elapsed * 1000 / u64::from(duration)).min(1000) as i32,
            };
            let progress = apply_timing(change.timing, progress).clamp(0, 1000);
            values.extend(keyframes::between(change.from_decl.as_ref().unwrap_or(&change.to_decl), &change.to_decl, progress, None)
                .map(|value| (change.node_id, vec![value])));
        }
        values
    }
}
