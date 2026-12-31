//! Which control gets the keys: focus, its order with the tab key and the
//! blinking text cursor.

use alloc::boxed::Box;
use alloc::vec::Vec;

use crate::control::{Control, ControlId, ControlKind, self};
use crate::event_loop::callbacks::{PendingCallback, fire_event_callback};
use crate::event_loop::damage::union_rect;

/// A stored focus or pointer capture can outlive the panel that owned it.
/// Walk the same enabled, visible path for keyboard, Tab and captured input.
/// Whether the focused control belongs to this window.
pub(crate) fn holds_focus(st: &crate::AnyuiState, window: ControlId) -> bool {
    st.focused.is_some_and(|id| accepts_input(&st.controls, window, id))
}

/// Show or hide the text cursor of the focused control when its time comes.
pub(crate) fn blink(st: &mut crate::AnyuiState, now: u32) {
    let owner = st.focused.filter(|&id| {
        control::find_idx(&st.controls, id).is_some_and(|i| st.controls[i].has_caret())
    });
    if !st.caret.update(now, owner) {
        return;
    }
    let Some(id) = owner else { return };
    let window = (0..st.windows.len())
        .find(|&i| accepts_input(&st.controls, st.windows[i], id));
    match (window, crate::caret::area()) {
        // Nothing else to paint: only the place of the cursor.
        (Some(i), Some((x, y, w, h))) if !st.needs_repaint => {
            let cw = &mut st.comp_windows[i];
            if !cw.dirty || cw.dirty_rect.is_some() {
                cw.dirty = true;
                cw.dirty_rect = Some(union_rect(cw.dirty_rect, x, y, w, h));
            }
        }
        (Some(_), _) => {
            if let Some(i) = control::find_idx(&st.controls, id) {
                st.controls[i].base_mut().mark_dirty();
                st.needs_repaint = true;
            }
        }
        _ => {}
    }
}

pub(crate) fn accepts_input(controls: &[Box<dyn Control>], window: ControlId, mut id: ControlId) -> bool {
    let mut child_x = None;
    for _ in 0..controls.len() {
        let Some(i) = control::find_idx(controls, id) else { break };
        let current = &controls[i];
        if !current.visible() || current.base().disabled {
            return false;
        }
        // A toolbar parks overflowed controls beyond its right edge so
        // they keep their application-defined visibility but leave Tab order.
        if current.kind() == ControlKind::Toolbar
            && child_x.is_some_and(|x| x >= current.base().w as i32)
        {
            return false;
        }
        child_x = Some(current.base().x);
        if current.id() == window {
            return true;
        }
        id = current.parent_id();
    }
    false
}

/// Build a cascaded tab sort key for a control: (parent_tab_index, own_tab_index, insertion_order).
/// This ensures controls are grouped by parent tab_index first, then sorted within the group.
fn tab_sort_key(
    controls: &[Box<dyn control::Control>],
    id: ControlId,
    insertion_idx: usize,
) -> (u32, u32, usize) {
    let own = control::find_idx(controls, id)
        .map(|i| controls[i].base().tab_index)
        .unwrap_or(0);
    let parent_id = control::find_idx(controls, id)
        .map(|i| controls[i].parent_id())
        .unwrap_or(0);
    let parent_tab = control::find_idx(controls, parent_id)
        .map(|i| controls[i].base().tab_index)
        .unwrap_or(0);
    (parent_tab, own, insertion_idx)
}

/// Cycle keyboard focus to the next focusable control within the window.
/// Controls are ordered by cascaded tab_index (parent tab_index, own tab_index, insertion order).
pub(crate) fn cycle_focus(
    st: &mut crate::AnyuiState,
    win_id: ControlId,
    pending: &mut Vec<PendingCallback>,
    reverse: bool,
) {
    // Collect all focusable controls that belong to this window (with insertion index for stable sort)
    let mut focusable: Vec<(ControlId, usize)> = Vec::new();
    for (ins_idx, c) in st.controls.iter().enumerate() {
        if c.id() != win_id && control::tab_stop(&st.controls, c.id()) && accepts_input(&st.controls, win_id, c.id()) {
            focusable.push((c.id(), ins_idx));
        }
    }

    if focusable.is_empty() {
        return;
    }

    // Sort by cascaded tab_index
    focusable.sort_by(|a, b| {
        let ka = tab_sort_key(&st.controls, a.0, a.1);
        let kb = tab_sort_key(&st.controls, b.0, b.1);
        ka.cmp(&kb)
    });

    let mut ids: Vec<ControlId> = focusable.iter().map(|f| f.0).collect();
    control::one_stop_per_group(&st.controls, &mut ids, st.focused);

    // Find current focused index
    let cur_idx = st
        .focused
        .and_then(|fid| ids.iter().position(|&id| id == fid));

    // Without a focus it begins at the first control.
    let next_idx = match (cur_idx, reverse) {
        (None | Some(0), true) => ids.len() - 1,
        (Some(i), true) => i - 1,
        (None, false) => 0,
        (Some(i), false) => (i + 1) % ids.len(),
    };
    move_focus(st, ids[next_idx], pending);
}

/// Take the focus from a control. A date field may correct its day then.
pub(super) fn blur(st: &mut crate::AnyuiState, id: ControlId, pending: &mut Vec<PendingCallback>) {
    let Some(idx) = control::find_idx(&st.controls, id) else { return };
    let before = st.controls[idx].state_val();
    st.controls[idx].handle_blur();
    st.controls[idx].base_mut().mark_dirty();
    if st.controls[idx].kind() == ControlKind::DateTimePicker && st.controls[idx].state_val() != before {
        fire_event_callback(&st.controls, id, control::EVENT_CHANGE, pending);
    }
    fire_event_callback(&st.controls, id, control::EVENT_BLUR, pending);
}

/// The keys give the focus to another control.
pub(crate) fn move_focus(st: &mut crate::AnyuiState, next_id: ControlId, pending: &mut Vec<PendingCallback>) {
    // Blur old
    if let Some(old_id) = st.focused {
        blur(st, old_id, pending);
    }

    // Focus new
    if let Some(idx) = control::find_idx(&st.controls, next_id) {
        control::set_focus_by_keys(true);
        st.controls[idx].handle_focus();
        st.controls[idx].base_mut().mark_dirty();
        st.focused = Some(next_id);
        st.deferred.keyboard_focus(next_id);
        fire_event_callback(&st.controls, next_id, control::EVENT_FOCUS, pending);
    }
    crate::window_fit::reveal(st, next_id);
}
