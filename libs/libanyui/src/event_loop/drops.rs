//! Drag and drop as the compositor reports it. The other side may be a window of
//! another program.

use alloc::vec::Vec;

use crate::control;
use crate::control::ControlId;
use crate::event_loop::callbacks::{PendingCallback, fire_event_callback};
use crate::event_loop::drag::{dispatch_drag_over, set_drop_hover};
use crate::state::AnyuiState;

/// Something is dragged into the window.
pub(crate) fn drag_entered(
    st: &mut AnyuiState,
    win_id: ControlId,
    comp_window_id: u32,
    ev: &[u32; 5],
) {
    // [EVT, target_window_id, format, payload_shm_id, packed_meta]
    let format = ev[2];
    let payload_shm_id = ev[3];
    let packed_meta = ev[4];
    let allowed_effects = packed_meta & 0xFF;
    let source_tid = (packed_meta >> 8) & 0x00FF_FFFF;
    // A LEAVE and re-entry may be batched in one dispatch.
    // Unmap the previous target once before replacing it.
    st.incoming_release_pending = false;
    if let Some(previous) = st.incoming_drag.take() {
        if previous.payload_addr != 0 {
            crate::syscall::shm_unmap(previous.payload_shm_id);
        }
    }
    // Map the payload SHM read-only into our address space.
    let addr = crate::syscall::shm_map(payload_shm_id) as u32;
    st.incoming_drag = Some(crate::IncomingDrag {
        window_id: win_id,
        comp_window_id,
        payload_shm_id,
        payload_addr: addr,
        payload_len: 0, // updated on first OVER
        format,
        allowed_effects,
        source_tid,
        target_control: None,
        target_accepted: false,
        negotiated_effect: 0,
        pointer_x: 0,
        pointer_y: 0,
        modifiers: 0,
        accept_modifiers: 0,
    });
}

/// It is moved inside of the window.
pub(crate) fn drag_over(
    st: &mut AnyuiState,
    win_id: ControlId,
    ev: &[u32; 5],
    pending_cbs: &mut Vec<PendingCallback>,
) {
    // Wire: [type, target_window_id, payload_len, packed_xy, packed_mod_eff]
    let payload_len = ev[2];
    let packed_xy = ev[3];
    let packed_mod_eff = ev[4];
    let lx = crate::theme::unscale_pointer((packed_xy >> 16) as i32);
    let ly = crate::theme::unscale_pointer((packed_xy & 0xFFFF) as i32);
    let modifiers = packed_mod_eff & 0xFF;
    if let Some(inc) = st.incoming_drag.as_mut() {
        inc.payload_len = payload_len;
    }
    dispatch_drag_over(st, win_id, lx, ly, modifiers, pending_cbs);
}

/// It left the window again.
pub(crate) fn drag_left(st: &mut AnyuiState, pending_cbs: &mut Vec<PendingCallback>) {
    if let Some(target_id) =
        st.incoming_drag.as_ref().and_then(|i| i.target_control)
    {
        set_drop_hover(&mut st.controls, target_id, false);
        fire_event_callback(
            &st.controls,
            target_id,
            control::EVENT_DRAG_LEAVE,
            pending_cbs,
        );
    }
    if let Some(inc) = st.incoming_drag.as_mut() {
        inc.target_control = None;
        inc.target_accepted = false;
        inc.negotiated_effect = 0;
    }
    // Other processes never receive source-side DRAG_END.
    // Keep the mapping only until the LEAVE callback returns.
    st.incoming_release_pending = true;
}

/// It was dropped.
pub(crate) fn dropped(st: &mut AnyuiState, ev: &[u32; 5], pending_cbs: &mut Vec<PendingCallback>) {
    // [EVT, target_window_id, packed_xy, negotiated_effect, source_tid]
    let packed_xy = ev[2];
    let negotiated_effect = ev[3];
    let lx = crate::theme::unscale_pointer((packed_xy >> 16) as i32);
    let ly = crate::theme::unscale_pointer((packed_xy & 0xFFFF) as i32);
    let target_control = st.incoming_drag.as_ref().and_then(|i| i.target_control);
    if let Some(inc) = st.incoming_drag.as_mut() {
        inc.pointer_x = lx;
        inc.pointer_y = ly;
        inc.negotiated_effect = negotiated_effect;
        inc.target_accepted = negotiated_effect != 0;
    }
    if let Some(target_id) = target_control {
        set_drop_hover(&mut st.controls, target_id, false);
        if negotiated_effect != 0 {
            fire_event_callback(
                &st.controls,
                target_id,
                control::EVENT_DROP,
                pending_cbs,
            );
        }
        fire_event_callback(
            &st.controls,
            target_id,
            control::EVENT_DRAG_LEAVE,
            pending_cbs,
        );
    }
    // Defer SHM unmap + state teardown until the callbacks have run,
    // so the DROP callback can read the payload.
    st.incoming_release_pending = true;
}

/// What the window under the pointer would do with the dragged content.
pub(crate) fn drag_feedback(st: &mut AnyuiState, comp_window_id: u32, ev: &[u32; 5]) {
    // Source-side: [EVT, src_window_id, target_present, negotiated_effect, 0]
    // Adjust the cursor shape to mirror the negotiated effect.
    let target_present = ev[2] != 0;
    let effect = ev[3];
    let new_shape: u32 = if !target_present {
        // Cursor over no drop target — show No-Drop badge.
        8
    } else if effect & 0x02 != 0 {
        5 // Move
    } else if effect & 0x01 != 0 {
        6 // Copy
    } else if effect & 0x04 != 0 {
        7 // Link
    } else {
        // Target present but acceptance not yet negotiated
        // (transient — accept callback queued in pending_cbs
        // but hasn't fired yet). Keep showing Move so we
        // don't flicker the cursor every time the target
        // changes; if the target eventually rejects we'll
        // get FEEDBACK[present=0] and switch to NoDrop.
        5
    };
    if st.current_cursor != new_shape {
        st.current_cursor = new_shape;
        let cmd: [u32; 5] = [0x1018, comp_window_id, new_shape, 0, 0];
        crate::syscall::evt_chan_emit(st.channel_id, &cmd);
    }
}

/// The drag that began here is over.
pub(crate) fn drag_ended(
    st: &mut AnyuiState,
    comp_window_id: u32,
    ev: &[u32; 5],
    pending_cbs: &mut Vec<PendingCallback>,
) {
    // Source-side: [EVT, src_window_id, completed, negotiated_effect, 0]
    // The drag ended (either by drop or cancel). Tear down
    // the source-side session and the SHM bridge.
    if let Some(drag) = st.drag.as_mut() {
        let source_id = drag.source_id;
        // `anyui_drag_get_effect` tells the source what came of it.
        drag.negotiated_effect = if ev[2] != 0 { ev[3] } else { 0 };
        fire_event_callback(
            &st.controls,
            source_id,
            control::EVENT_DRAG_END,
            pending_cbs,
        );
    }
    if st.current_cursor != 0 {
        st.current_cursor = 0;
        let cmd: [u32; 5] = [0x1018, comp_window_id, 0, 0, 0];
        crate::syscall::evt_chan_emit(st.channel_id, &cmd);
    }
    st.pressed = None;
    st.pressed_button = 0;
    // Defer drag teardown until after callbacks fire.
    st.drag_release_pending = true;
}
