//! Drag and drop, inside of a program and between programs.

use crate::{dnd, dnd_ipc, event_loop};
use crate::control::ControlId;
use crate::state::state;

#[no_mangle]
pub extern "C" fn anyui_set_draggable(id: ControlId, draggable: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        ctrl.base_mut().draggable = draggable != 0;
    }
}

#[no_mangle]
pub extern "C" fn anyui_set_drop_target(id: ControlId, drop_target: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        let base = ctrl.base_mut();
        base.drop_target = drop_target != 0;
        if base.drop_target && base.drop_formats == 0 {
            // Default policy: newly marked drop targets accept any format.
            // Callers can narrow this via anyui_set_drop_formats.
            base.drop_formats = dnd::DND_FORMAT_ACCEPT_ANY;
        }
    }
}

/// Restrict which payload formats this drop target accepts. The `mask`
/// is built client-side via `dnd::format_mask()` (or `DND_FORMAT_ACCEPT_ANY`
/// for "accept anything"). Only targets whose mask contains the current
/// drag payload's format receive DRAG_ENTER/DROP events.
#[no_mangle]
pub extern "C" fn anyui_set_drop_formats(id: ControlId, mask: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        ctrl.base_mut().drop_formats = mask;
    }
}

/// Install a binary payload for the active drag. Safe to call only from a
/// DRAG_START callback on the source control. `allowed_effects` is a bitmask
/// of `dnd::DND_EFFECT_*` describing which semantics the source permits.
///
/// On the first call (per drag), this also allocates a small SHM region,
/// writes the payload into it, and announces the drag to the compositor
/// (CMD_DRAG_BEGIN) so the cursor can cross window boundaries. Subsequent
/// calls update the SHM in place but do not re-announce.
#[no_mangle]
pub extern "C" fn anyui_drag_set_payload(
    format: u32,
    data: *const u8,
    len: u32,
    allowed_effects: u32,
) {
    let st = state();
    let source_id = match st.drag.as_ref() {
        Some(d) => d.source_id,
        None => return,
    };
    if let Some(drag) = st.drag.as_mut() {
        drag.format = format;
        drag.allowed_effects = allowed_effects;
        drag.data.clear();
        if !data.is_null() && len > 0 {
            let src = unsafe { core::slice::from_raw_parts(data, len as usize) };
            drag.data.extend_from_slice(src);
        }
    }
    // Ensure the cross-window bridge exists, then push the payload to the
    // compositor.
    let comp_win = dnd_ipc::comp_window_for_control(st, source_id);
    if comp_win != 0 {
        if dnd_ipc::ensure_bridge_shm(st, comp_win) {
            dnd_ipc::announce_drag(st);
        }
    }
}

/// Begin a drag from `id` now, for sources that decide themselves when a
/// movement becomes a drag. The left button has to be down on that control.
/// Returns 1 on success. Install the payload right afterwards; EVENT_DRAG_END
/// tells the result, and no mouse-up follows. DRAG_START is not sent.
#[no_mangle]
pub extern "C" fn anyui_drag_begin(id: ControlId) -> u32 {
    let st = state();
    if st.drag.is_some() || st.pressed != Some(id) || st.pressed_button & 1 == 0 {
        return 0;
    }
    let (x, y) = (st.press_mouse_x, st.press_mouse_y);
    event_loop::drag::begin_drag_session(st, id, x, y);
    1
}

/// Read the current drag payload's raw bytes into `buf`. Returns the total
/// length (not the number copied — use `min(return, cap)` to know the
/// copied slice). Writes the payload's format to `*format_out` when
/// `format_out` is non-null.
///
/// Reads from the incoming-drag SHM mapping when called from a
/// DRAG_ENTER/DRAG/DROP callback (target side); falls back to the local
/// source payload when called from a DRAG_START callback (source side).
#[no_mangle]
pub extern "C" fn anyui_drag_get_payload(buf: *mut u8, cap: u32, format_out: *mut u32) -> u32 {
    let st = state();
    // Target-side read (cross-process payload SHM).
    if let Some(inc) = st.incoming_drag.as_ref() {
        if !format_out.is_null() {
            unsafe {
                *format_out = inc.format;
            }
        }
        let total = inc.payload_len as usize;
        let n = core::cmp::min(total, cap as usize);
        if !buf.is_null() && n > 0 && inc.payload_addr != 0 {
            unsafe {
                core::ptr::copy_nonoverlapping(inc.payload_addr as *const u8, buf, n);
            }
        }
        return total as u32;
    }
    // Source-side read (local payload Vec, before any cross-process target
    // has mapped the SHM yet).
    let drag = match st.drag.as_ref() {
        Some(d) => d,
        None => return 0,
    };
    if !format_out.is_null() {
        unsafe {
            *format_out = drag.format;
        }
    }
    let n = core::cmp::min(drag.data.len(), cap as usize);
    if !buf.is_null() && n > 0 {
        unsafe {
            core::ptr::copy_nonoverlapping(drag.data.as_ptr(), buf, n);
        }
    }
    drag.data.len() as u32
}

#[no_mangle]
pub extern "C" fn anyui_drag_get_format() -> u32 {
    let st = state();
    if let Some(incoming) = st.incoming_drag.as_ref() {
        return incoming.format;
    }
    st.drag
        .as_ref()
        .map(|d| d.format)
        .unwrap_or(dnd::DND_FORMAT_NONE)
}

#[no_mangle]
pub extern "C" fn anyui_drag_get_allowed_effects() -> u32 {
    let st = state();
    if let Some(incoming) = st.incoming_drag.as_ref() {
        return incoming.allowed_effects;
    }
    st.drag
        .as_ref()
        .map(|d| d.allowed_effects)
        .unwrap_or(dnd::DND_EFFECT_NONE)
}

/// Drop target opt-in. Call from a DRAG_ENTER or DRAG (over) callback.
/// `requested_effects` is a bitmask of effects this target is willing to
/// perform; the framework negotiates against the source's allowed effects
/// and current modifier keys (Ctrl = Copy, Shift = Move, Ctrl+Shift = Link).
/// Returns the negotiated effect (also stored for `anyui_drag_get_effect`),
/// or `DND_EFFECT_NONE` when no overlap exists (effectively a rejection).
#[no_mangle]
pub extern "C" fn anyui_drag_accept(requested_effects: u32) -> u32 {
    let st = state();
    // Target side: incoming cross-process drag.
    if let Some(inc) = st.incoming_drag.as_ref() {
        let allowed = inc.allowed_effects;
        let mods = inc.modifiers;
        let effect = dnd::negotiate_effect(allowed, requested_effects, mods);
        if let Some(inc) = st.incoming_drag.as_mut() {
            inc.negotiated_effect = effect;
            inc.target_accepted = effect != dnd::DND_EFFECT_NONE;
            inc.accept_modifiers = mods;
        }
        // Mirror to the compositor so the source learns about the
        // negotiated effect via EVT_DRAG_FEEDBACK.
        if effect != dnd::DND_EFFECT_NONE {
            dnd_ipc::send_accept(st, effect);
        } else {
            dnd_ipc::send_reject(st);
        }
        return effect;
    }
    // Source-only context (DRAG_START before payload has been announced):
    // no target to negotiate with yet.
    dnd::DND_EFFECT_NONE
}

/// Explicitly reject the current drag from a drop-target callback. Not
/// required (the default is rejected) but useful for clarity when a target
/// opts out after a conditional check.
#[no_mangle]
pub extern "C" fn anyui_drag_reject() {
    let st = state();
    if let Some(inc) = st.incoming_drag.as_mut() {
        inc.target_accepted = false;
        inc.negotiated_effect = dnd::DND_EFFECT_NONE;
    }
    dnd_ipc::send_reject(st);
}

#[no_mangle]
pub extern "C" fn anyui_drag_get_effect() -> u32 {
    let st = state();
    if let Some(incoming) = st.incoming_drag.as_ref() {
        return incoming.negotiated_effect;
    }
    st.drag
        .as_ref()
        .map(|d| d.negotiated_effect)
        .unwrap_or(dnd::DND_EFFECT_NONE)
}

/// Report the current pointer position (logical, window-relative) via out
/// parameters. Returns 1 when a drag is active and coords were written,
/// 0 otherwise.
#[no_mangle]
pub extern "C" fn anyui_drag_get_pos(x_out: *mut i32, y_out: *mut i32) -> u32 {
    let st = state();
    // A receiving window has no local source. Even for a drag within
    // the same window, its last motion event predates compositor capture.
    let position = st.incoming_drag.as_ref()
        .map(|d| (d.pointer_x, d.pointer_y))
        .or_else(|| st.drag.as_ref().map(|d| (d.pointer_x, d.pointer_y)));
    let Some((x, y)) = position else { return 0 };
    if !x_out.is_null() { unsafe { *x_out = x; } }
    if !y_out.is_null() { unsafe { *y_out = y; } }
    1
}

#[no_mangle]
pub extern "C" fn anyui_drag_is_active() -> u32 {
    let st = state();
    (st.drag.is_some() || st.incoming_drag.is_some()) as u32
}

#[no_mangle]
pub extern "C" fn anyui_drag_get_source() -> u32 {
    state().drag.as_ref().map(|d| d.source_id).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn anyui_drag_get_target() -> u32 {
    let st = state();
    st.incoming_drag.as_ref().and_then(|d| d.target_control)
        .or_else(|| st.drag.as_ref().and_then(|d| d.target_id)).unwrap_or(0)
}

/// Attach a drag-image (ghost) to the active drag. Pixels are ARGB8888,
/// `w` × `h`, top-left origin. The hot-spot is the offset within the image
/// that should track the cursor (e.g. (0,0) for "image follows cursor's
/// top-left", or `(w/2, h/2)` for "image centred on cursor").
///
/// Must be called after `anyui_drag_set_payload` (which announces the drag
/// to the compositor). Replaces any previously-set image.
#[no_mangle]
pub extern "C" fn anyui_drag_set_image(
    pixels: *const u32,
    w: u32,
    h: u32,
    hot_x: i32,
    hot_y: i32,
) -> u32 {
    if pixels.is_null() || w == 0 || h == 0 {
        return 0;
    }
    let total = (w as usize) * (h as usize);
    let st = state();
    let slice = unsafe { core::slice::from_raw_parts(pixels, total) };
    if dnd_ipc::install_drag_image(st, slice, w, h, hot_x, hot_y) {
        1
    } else {
        0
    }
}

#[no_mangle]
pub extern "C" fn anyui_drag_set_text(text: *const u8, len: u32) {
    let st = state();
    let source_id = match st.drag.as_ref() {
        Some(d) => d.source_id,
        None => return,
    };
    if let Some(drag) = st.drag.as_mut() {
        drag.format = dnd::DND_FORMAT_TEXT;
        drag.data.clear();
        if !text.is_null() && len > 0 {
            let src = unsafe { core::slice::from_raw_parts(text, len as usize) };
            drag.data.extend_from_slice(src);
        }
    }
    let comp_win = dnd_ipc::comp_window_for_control(st, source_id);
    if comp_win != 0 && dnd_ipc::ensure_bridge_shm(st, comp_win) {
        dnd_ipc::announce_drag(st);
    }
}

#[no_mangle]
pub extern "C" fn anyui_drag_get_text(buf: *mut u8, cap: u32) -> u32 {
    let st = state();
    let data = match st.drag.as_ref() {
        Some(d) => &d.data,
        None => return 0,
    };
    let n = core::cmp::min(data.len(), cap as usize);
    if !buf.is_null() && n > 0 {
        unsafe {
            core::ptr::copy_nonoverlapping(data.as_ptr(), buf, n);
        }
    }
    data.len() as u32
}
