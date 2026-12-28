//! Dragging controls inside of a program and what happens under the pointer.

use alloc::boxed::Box;
use alloc::vec::Vec;

use crate::control;
use crate::control::{Control, ControlId};
use crate::event_loop::callbacks::{PendingCallback, fire_event_callback};

/// Walk up the ancestor chain of `id`, returning the nearest control that
/// is enabled, visible, and marked as `draggable`. Lets a child (e.g. a
/// non-interactive Label inside a draggable Card) transparently trigger
/// the drag on its parent.
fn nearest_draggable(
    controls: &[Box<dyn Control>],
    mut id: Option<ControlId>,
) -> Option<ControlId> {
    while let Some(cur) = id {
        if let Some(idx) = control::find_idx(controls, cur) {
            let base = controls[idx].base();
            if base.draggable && base.visible && !base.disabled {
                return Some(cur);
            }
            id = if base.parent == 0 {
                None
            } else {
                Some(base.parent)
            };
        } else {
            return None;
        }
    }
    None
}

/// Walk up the ancestor chain of `id`, returning the nearest control that
/// is enabled, visible, and marked as a drop target whose `drop_formats`
/// mask accepts the current drag payload format.
fn nearest_drop_target(
    controls: &[Box<dyn Control>],
    mut id: Option<ControlId>,
    payload_format: u32,
) -> Option<ControlId> {
    while let Some(cur) = id {
        if let Some(idx) = control::find_idx(controls, cur) {
            let base = controls[idx].base();
            if base.drop_target
                && base.visible
                && !base.disabled
                && crate::dnd::format_mask_contains(base.drop_formats, payload_format)
            {
                return Some(cur);
            }
            id = if base.parent == 0 {
                None
            } else {
                Some(base.parent)
            };
        } else {
            return None;
        }
    }
    None
}

fn drop_target_at_point(
    controls: &[Box<dyn Control>],
    win_id: ControlId,
    mx: i32,
    my: i32,
    payload_format: u32,
) -> Option<ControlId> {
    let hovered = control::hit_test_any(controls, win_id, mx, my, 0, 0);
    nearest_drop_target(controls, hovered, payload_format)
}

/// Modifier bits as expected by `dnd::negotiate_effect`: bit 0 = Ctrl, bit 1 = Shift.
fn dnd_modifier_bits(st: &crate::AnyuiState) -> u32 {
    let mut bits = 0u32;
    if (st.last_modifiers & control::MOD_CTRL) != 0 {
        bits |= 1;
    }
    if (st.last_modifiers & control::MOD_SHIFT) != 0 {
        bits |= 2;
    }
    bits
}

pub(crate) fn set_drop_hover(controls: &mut [Box<dyn Control>], id: ControlId, hovered: bool) {
    if let Some(idx) = control::find_idx(&*controls, id) {
        let base = controls[idx].base_mut();
        if base.drop_hover != hovered {
            base.drop_hover = hovered;
            base.mark_dirty();
        }
    }
}

/// The source of a drag has no payload yet, so nobody else knows of it.
pub(crate) fn begin_drag_session(st: &mut crate::AnyuiState, source_id: ControlId, mx: i32, my: i32) {
    st.drag = Some(crate::DragSession {
        source_id,
        target_id: None,
        data: Vec::new(),
        // Default to text + copy|move. The source's DRAG_START callback can
        // override these via anyui_drag_set_payload / anyui_drag_set_text.
        format: crate::dnd::DND_FORMAT_TEXT,
        allowed_effects: crate::dnd::DND_EFFECT_COPY | crate::dnd::DND_EFFECT_MOVE,
        negotiated_effect: crate::dnd::DND_EFFECT_NONE,
        target_accepted: false,
        pointer_x: mx,
        pointer_y: my,
        modifiers: dnd_modifier_bits(st),
        bridge: None,
        accept_modifiers: 0,
    });
}

pub(crate) fn maybe_begin_drag(
    st: &mut crate::AnyuiState,
    win_id: ControlId,
    comp_window_id: u32,
    mx: i32,
    my: i32,
    pending: &mut Vec<PendingCallback>,
) {
    if st.drag.is_some() {
        return;
    }
    if (st.pressed_button & 0x01) == 0 {
        return;
    }
    let pressed_id = match st.pressed {
        Some(id) => id,
        None => {
            return;
        }
    };
    let dx = mx - st.press_mouse_x;
    let dy = my - st.press_mouse_y;
    if !crate::dnd::drag_threshold_exceeded(dx, dy) {
        return;
    }
    // Resolve the actual drag source: walk up from the pressed control
    // until we find a draggable ancestor. Lets a child widget (e.g. a
    // Label painted inside a draggable Card) initiate the drag on its
    // parent without having to be draggable itself.
    let source_id = match nearest_draggable(&st.controls, Some(pressed_id)) {
        Some(id) => id,
        None => {
            return;
        }
    };

    // The row that was grabbed counts, not the one the pointer has reached.
    if let Some(idx) = control::find_idx(&st.controls, source_id) {
        let (ax, ay) = control::abs_position(&st.controls, source_id);
        st.controls[idx].handle_mouse_move(st.press_mouse_x - ax, st.press_mouse_y - ay);
    }
    begin_drag_session(st, source_id, mx, my);
    fire_event_callback(&st.controls, source_id, control::EVENT_DRAG_START, pending);

    // Switch cursor to Move while dragging (see cursors::CursorShape::Move = 5).
    if st.current_cursor != 5 {
        st.current_cursor = 5;
        let cmd: [u32; 5] = [0x1018, comp_window_id, 5, 0, 0];
        crate::syscall::evt_chan_emit(st.channel_id, &cmd);
    }

    // Cross-window DnD: target detection is now driven by the compositor's
    // EVT_DRAG_ENTER / EVT_DRAG_OVER. No local hit-test here — the source's
    // DRAG_START callback (queued above) installs the payload via
    // anyui_drag_set_payload, which sends CMD_DRAG_BEGIN to the compositor.
    // Once the compositor sees the cursor over a target window, it dispatches
    // EVT_DRAG_ENTER, which our event-loop translates back into local
    // EVENT_DRAG_ENTER callbacks on the hit-tested control.
    let _ = (win_id, mx, my);
}

/// Drive target hit-testing for an incoming cross-process drag based on
/// pointer coordinates from `EVT_DRAG_OVER`. Replaces the old mouse_move-
/// driven local target detection.
pub(crate) fn dispatch_drag_over(
    st: &mut crate::AnyuiState,
    win_id: ControlId,
    mx: i32,
    my: i32,
    modifiers: u32,
    pending: &mut Vec<PendingCallback>,
) {
    let payload_format = match st.incoming_drag.as_ref() {
        Some(i) => i.format,
        None => return,
    };
    if let Some(inc) = st.incoming_drag.as_mut() {
        inc.pointer_x = mx;
        inc.pointer_y = my;
        inc.modifiers = modifiers;
    }
    let new_target = drop_target_at_point(&st.controls, win_id, mx, my, payload_format);
    let old_target = st.incoming_drag.as_ref().and_then(|i| i.target_control);

    if new_target != old_target {
        if let Some(old_id) = old_target {
            set_drop_hover(&mut st.controls, old_id, false);
            fire_event_callback(&st.controls, old_id, control::EVENT_DRAG_LEAVE, pending);
        }
        if let Some(inc) = st.incoming_drag.as_mut() {
            inc.target_control = new_target;
            inc.target_accepted = false;
            inc.negotiated_effect = 0;
        }
        if let Some(new_id) = new_target {
            set_drop_hover(&mut st.controls, new_id, true);
            fire_event_callback(&st.controls, new_id, control::EVENT_DRAG_ENTER, pending);
        }
    } else if let Some(target_id) = new_target {
        // Same control: reset acceptance only on modifier change so modifier-
        // aware targets can re-evaluate the negotiated effect.
        if let Some(inc) = st.incoming_drag.as_mut() {
            if inc.modifiers != inc.accept_modifiers {
                inc.target_accepted = false;
                inc.negotiated_effect = 0;
            }
        }
        fire_event_callback(&st.controls, target_id, control::EVENT_DRAG, pending);
    }

    drag_autoscroll(st, mx, my);
}

/// Walk up from the current drop target and apply scroll to the nearest
/// ancestor whose control opts in as a drag-autoscroll target. Quiet when
/// no drag is active or no scrollable ancestor exists.
fn drag_autoscroll(st: &mut crate::AnyuiState, mx: i32, my: i32) {
    let mut cur = st
        .incoming_drag
        .as_ref()
        .and_then(|i| i.target_control)
        .or(st.hovered);
    while let Some(id) = cur {
        let idx = match control::find_idx(&st.controls, id) {
            Some(i) => i,
            None => break,
        };
        let parent = st.controls[idx].base().parent;
        if st.controls[idx].is_drag_autoscroll_target() {
            let (ax, ay) = control::abs_position(&st.controls, id);
            let local_y = my - ay;
            let local_x = mx - ax;
            let h = st.controls[idx].base().h as i32;
            let w = st.controls[idx].base().w as i32;
            let dx = crate::dnd::autoscroll_delta(local_x, w);
            let dy = crate::dnd::autoscroll_delta(local_y, h);
            if dx != 0 || dy != 0 {
                st.controls[idx].drag_autoscroll(dx, dy);
            }
            break;
        }
        cur = if parent == 0 { None } else { Some(parent) };
    }
}

/// Ends a finished drag after its callbacks had the chance to read the content.
pub(crate) fn finish_drag() {
    let st = crate::state();
    if st.incoming_release_pending {
        if let Some(inc) = st.incoming_drag.take() {
            if inc.payload_addr != 0 {
                crate::syscall::shm_unmap(inc.payload_shm_id);
            }
        }
        st.incoming_release_pending = false;
    }
    if st.drag_release_pending {
        // Source-side: release the bridge SHM (unmap + destroy).
        crate::dnd_ipc::release_bridge(st);
        st.drag = None;
        st.drag_release_pending = false;
    }
}
