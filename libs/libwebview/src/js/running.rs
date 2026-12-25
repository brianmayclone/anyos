//! Values of the running animations at this moment. A layout that happens
//! between two frames shows them instead of what the sheets say.

use super::{apply_timing, interpolate_decl, interpolate_keyframe, JsRuntime};
use crate::css::{Declaration, KeyframeSet};
use alloc::{vec, vec::Vec};

impl JsRuntime {
    /// What the last frame set, without going on in time. Animations that
    /// ended are either among the completed ones or have no value any more.
    pub(crate) fn running_values(&self, sets: &[KeyframeSet]) -> Vec<(usize, Vec<Declaration>)> {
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
            values.push((anim.node_id, interpolate_keyframe(set, apply_timing(anim.timing, progress).clamp(0, 1000))));
        }
        for change in &self.active_transitions {
            let elapsed = change.elapsed_ms.saturating_sub(u64::from(change.delay_ms));
            let progress = (elapsed * 1000 / u64::from(change.duration_ms.max(1))).min(1000) as i32;
            let progress = apply_timing(change.timing, progress).clamp(0, 1000);
            values.extend(interpolate_decl(change.from_decl.as_ref(), &change.to_decl, progress)
                .map(|value| (change.node_id, vec![value])));
        }
        values
    }
}
