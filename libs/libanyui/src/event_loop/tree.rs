//! Work on a control together with everything in it.

use alloc::boxed::Box;
use alloc::vec::Vec;

use crate::{compositor, control};
use crate::control::{Control, ControlId, ControlKind};
use crate::state::AnyuiState;

/// Walk up the parent chain to find the top-level window control.
pub(crate) fn find_top_window(controls: &[Box<dyn control::Control>], id: ControlId) -> Option<ControlId> {
    let mut cur = id;
    loop {
        let parent = control::find_idx(controls, cur).map(|i| controls[i].base().parent)?;
        if parent == 0 || parent == cur {
            return Some(cur);
        }
        cur = parent;
    }
}

pub(crate) fn clear_tracking_for(st: &mut crate::AnyuiState, id: ControlId) {
    if st.focused == Some(id) {
        st.focused = None;
    }
    if st.pressed == Some(id) {
        st.pressed = None;
    }
    if st.hovered == Some(id) {
        st.hovered = None;
    }

    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) {
        let children: Vec<ControlId> = ctrl.children().to_vec();
        for &child in &children {
            clear_tracking_for(st, child);
        }
    }
}

/// Clear dirty flags and reset prev_x/y/w/h for all controls in the subtree rooted at `id`.
/// The tree is stable during painting, so copy one child ID at a time.
pub(crate) fn clear_dirty(controls: &mut [Box<dyn Control>], id: ControlId) {
    let idx = match control::find_idx(controls, id) {
        Some(i) => i,
        None => return,
    };
    let b = controls[idx].base_mut();
    b.dirty = false;
    b.prev_x = b.x;
    b.prev_y = b.y;
    b.prev_w = b.w;
    b.prev_h = b.h;
    if let Some(canvas) = control::cast_mut::<crate::controls::canvas::Canvas>(&mut controls[idx], ControlKind::Canvas) {
        canvas.drawn();
    }
    if let Some(bar) = control::cast_mut::<crate::controls::tabbar::TabBar>(&mut controls[idx], ControlKind::TabBar) {
        bar.busy.painted();
    }
    for child in 0..controls[idx].children().len() {
        let cid = controls[idx].children()[child];
        clear_dirty(controls, cid);
    }
}

/// Recursively mark a control and all its descendants as dirty.
pub(crate) fn mark_tree_dirty(controls: &mut [Box<dyn Control>], idx: usize) {
    controls[idx].base_mut().mark_dirty();
    let children: Vec<u32> = controls[idx].children().to_vec();
    for &cid in &children {
        if let Some(ci) = control::find_idx(controls, cid) {
            mark_tree_dirty(controls, ci);
        }
    }
}

pub(crate) fn remove_subtree(controls: &mut Vec<Box<dyn Control>>, id: ControlId) {
    let mut to_remove = Vec::new();
    collect_descendants(controls, id, &mut to_remove);
    to_remove.push(id);

    if let Some(idx) = control::find_idx(controls, id) {
        let parent = controls[idx].parent_id();
        if let Some(pi) = control::find_idx(controls, parent) {
            controls[pi].remove_child(id);
        }
    }

    controls.retain(|c| !to_remove.contains(&c.id()));
}

fn collect_descendants(controls: &[Box<dyn Control>], id: ControlId, out: &mut Vec<ControlId>) {
    if let Some(idx) = control::find_idx(controls, id) {
        let children: Vec<ControlId> = controls[idx].children().to_vec();
        for &child in &children {
            out.push(child);
            collect_descendants(controls, child, out);
        }
    }
}

/// Closes windows and removes their controls.
pub(crate) fn close_windows(
    st: &mut AnyuiState,
    roots: &[ControlId],
    pending: &mut Vec<super::callbacks::PendingCallback>,
) {
    if roots.is_empty() {
        return;
    }
    let channel_id = st.channel_id;
    let closed = crate::modal::closing(&mut st.modal_stack, roots);
    for win_id in closed.iter().rev() {
        // Explicit closes already have their own notification policy. Owned
        // dialogs that lose their owner must still get one final close event.
        if !roots.contains(win_id) {
            super::callbacks::fire_event_callback(&st.controls, *win_id, control::EVENT_CLOSE, pending);
        }
        if let Some(wi) = st.windows.iter().position(|&w| w == *win_id) {
            let cw = &st.comp_windows[wi];
            compositor::destroy_window(channel_id, cw.window_id, cw.shm_id);
            st.comp_windows.remove(wi);
            st.windows.remove(wi);
        }
        clear_tracking_for(st, *win_id);
        remove_subtree(&mut st.controls, *win_id);
    }
}
