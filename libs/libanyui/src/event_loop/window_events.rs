//! What the compositor tells about a window itself: focus, size, place, full
//! screen, its title and menu, and that a frame is on the screen.

use alloc::vec::Vec;

use crate::{compositor, control};
use crate::control::ControlId;
use crate::event_loop::callbacks::{InputSample, PendingCallback, fire_event_callback};
use crate::event_loop::focus::holds_focus;
use crate::state::AnyuiState;

/// The window gets the keys now.
pub(crate) fn focus_gained(
    st: &mut AnyuiState,
    win_id: ControlId,
    pending_cbs: &mut Vec<PendingCallback>,
) {
    if holds_focus(st, win_id) {
        st.caret.wake(crate::syscall::uptime_ms());
    }
    fire_event_callback(&st.controls, win_id, control::EVENT_FOCUS, pending_cbs);
}

/// Another window gets the keys now.
pub(crate) fn focus_lost(
    st: &mut AnyuiState,
    win_id: ControlId,
    pending_cbs: &mut Vec<PendingCallback>,
) {
    if holds_focus(st, win_id) {
        st.caret.leave();
    }
    // The other window gets to know when the keys are released.
    st.tracked_modifiers = 0;
    // The compositor drops a hidden cursor with the focus.
    if st.current_cursor == 0xFF {
        st.current_cursor = 0;
    }
    fire_event_callback(&st.controls, win_id, control::EVENT_BLUR, pending_cbs);
}

/// The user closes the window.
pub(crate) fn close_requested(
    st: &mut AnyuiState,
    win_id: ControlId,
    pending_cbs: &mut Vec<PendingCallback>,
    windows_to_close: &mut Vec<ControlId>,
) {
    // A client handling close requests may need its complete
    // control tree while asking whether to save changes.
    if control::find_idx(&st.controls, win_id)
        .and_then(|i| st.controls[i].get_event_callback(control::EVENT_CLOSE_REQUEST))
        .is_some()
    {
        fire_event_callback(
            &st.controls,
            win_id,
            control::EVENT_CLOSE_REQUEST,
            pending_cbs,
        );
        return;
    }
    fire_event_callback(
        &st.controls,
        win_id,
        control::EVENT_CLOSE,
        pending_cbs,
    );
    windows_to_close.push(win_id);
}

/// The window has a new size.
pub(crate) fn resized(
    st: &mut AnyuiState,
    wi: usize,
    win_id: ControlId,
    ev: &[u32; 5],
    pending_cbs: &mut Vec<PendingCallback>,
) {
    // arg1=new_w, arg2=new_h — physical pixels from compositor.
    let phys_w = ev[2];
    let phys_h = ev[3];
    // Convert to logical for the control tree.
    let logical_w = crate::theme::unscale_u32(phys_w);
    let logical_h = crate::theme::unscale_u32(phys_h);
    // Resize the SHM buffer at physical dimensions.
    if wi < st.comp_windows.len() {
        let cw = &mut st.comp_windows[wi];
        if !cw.replace_surface(st.channel_id, (phys_w, phys_h), (logical_w, logical_h)) {
            return;
        }
    }
    if let Some(idx) = control::find_idx(&st.controls, win_id) {
        // The content does not get smaller than the program
        // allows, it scrolls instead.
        let least = crate::window_fit::least(st, wi);
        crate::window_fit::arrange(st, wi, (logical_w, logical_h), least);
        // Run layout BEFORE the resize callback so that
        // children (e.g. DOCK_FILL canvas) already have
        // their updated sizes when app code queries them.
        crate::layout::perform_layout(&mut st.controls, win_id);
        fire_event_callback(
            &st.controls,
            win_id,
            control::EVENT_RESIZE,
            pending_cbs,
        );
    }
    st.needs_layout = true;
}

/// A button in the title bar was pressed.
pub(crate) fn title_action(
    st: &mut AnyuiState,
    win_id: ControlId,
    ev: &[u32; 5],
    pending_cbs: &mut Vec<PendingCallback>,
) {
    if let Some(slot) = control::find_idx(&st.controls, win_id)
        .and_then(|i| st.controls[i].get_event_callback(control::EVENT_TITLE_ACTION))
    {
        pending_cbs.push(PendingCallback {
            id: win_id,
            event_type: control::EVENT_TITLE_ACTION,
            sample: Some(InputSample::TitleAction(ev[2], ev[3])),
            cb: slot.cb,
            userdata: slot.userdata,
        });
    }
}

/// The window is at a new place.
pub(crate) fn moved(st: &mut AnyuiState, wi: usize, ev: &[u32; 5]) {
    // Compositor moved the window's frame (drag-end, "move
    // to other monitor" menubar button, maximize/restore,
    // tile, snap, …). Cache the new frame position on the
    // CompWindow so libanyui_client's
    // `Window::get_position()` returns the truth instead
    // of the stale spawn coords.
    //
    // IMPORTANT: do NOT write into `controls[Window].base().x/y`.
    // `abs_position` walks up the parent chain and adds
    // those coords to every descendant control, so a
    // non-zero Window x/y would shift all hit-tests and
    // child layout origins by that offset (visible as
    // wrongly-positioned panels until the next full
    // relayout). Frame position is purely a compositor-
    // owned property; the control tree stays at (0,0).
    let phys_x = ev[2] as i32;
    let phys_y = ev[3] as i32;
    if wi < st.comp_windows.len() {
        st.comp_windows[wi].frame_x = phys_x;
        st.comp_windows[wi].frame_y = phys_y;
    }
}

/// The window fills the screen now.
pub(crate) fn fullscreen_entered(
    st: &mut AnyuiState,
    wi: usize,
    win_id: ControlId,
    comp_window_id: u32,
    ev: &[u32; 5],
    pending_cbs: &mut Vec<PendingCallback>,
) {
    // Fullscreen entered: ev[2] = (width<<16)|height, ev[3] = stride, ev[4] = fb_ptr
    crate::FULLSCREEN_INFO.store(
        ev[2] as u64 | ((ev[3] as u64) << 32),
        core::sync::atomic::Ordering::Relaxed,
    );
    crate::FULLSCREEN_FB_PTR.store(ev[4], core::sync::atomic::Ordering::Relaxed);

    // Resize window SHM to fullscreen dimensions
    let fs_w = (ev[2] >> 16) & 0xFFFF;
    let fs_h = ev[2] & 0xFFFF;
    if wi < st.comp_windows.len() && fs_w > 0 && fs_h > 0 {
        let cw = &mut st.comp_windows[wi];
        // Save original logical size for restore on exit
        cw.saved_logical_size_fs = Some((cw.logical_width, cw.logical_height));
        let logical_w = crate::theme::unscale_u32(fs_w);
        let logical_h = crate::theme::unscale_u32(fs_h);
        if !cw.replace_surface(st.channel_id, (fs_w, fs_h), (logical_w, logical_h)) {
            cw.saved_logical_size_fs = None;
            crate::FULLSCREEN_INFO.store(0, core::sync::atomic::Ordering::Relaxed);
            crate::FULLSCREEN_FB_PTR.store(0, core::sync::atomic::Ordering::Relaxed);
            compositor::exit_fullscreen(st.channel_id, comp_window_id);
            return;
        }
        // Update control tree size and re-layout. Content that
        // scrolled in the small window fits now.
        let least = crate::window_fit::least(st, wi);
        crate::window_fit::arrange(st, wi, (logical_w, logical_h), least);
        crate::layout::perform_layout(&mut st.controls, win_id);
    }

    fire_event_callback(
        &st.controls,
        win_id,
        control::EVENT_FULLSCREEN_ENTER,
        pending_cbs,
    );
}

/// The window goes back to the size it had before.
pub(crate) fn fullscreen_left(
    st: &mut AnyuiState,
    wi: usize,
    win_id: ControlId,
    pending_cbs: &mut Vec<PendingCallback>,
) {
    crate::FULLSCREEN_INFO.store(0, core::sync::atomic::Ordering::Relaxed);
    crate::FULLSCREEN_FB_PTR.store(0, core::sync::atomic::Ordering::Relaxed);

    // Restore window SHM to original size
    if wi < st.comp_windows.len() {
        let cw = &mut st.comp_windows[wi];
        if let Some((orig_lw, orig_lh)) = cw.saved_logical_size_fs.take() {
            let phys_w = crate::theme::scale(orig_lw);
            let phys_h = crate::theme::scale(orig_lh);
            if !cw.replace_surface(st.channel_id, (phys_w, phys_h), (orig_lw, orig_lh)) {
                return;
            }
            // Update control tree size and re-layout
            let least = crate::window_fit::least(st, wi);
            crate::window_fit::arrange(st, wi, (orig_lw, orig_lh), least);
            crate::layout::perform_layout(&mut st.controls, win_id);
        }
    }

    fire_event_callback(
        &st.controls,
        win_id,
        control::EVENT_FULLSCREEN_EXIT,
        pending_cbs,
    );
}

/// An entry of the menu bar was chosen.
pub(crate) fn menu_item(
    st: &mut AnyuiState,
    win_id: ControlId,
    ev: &[u32; 5],
    pending_cbs: &mut Vec<PendingCallback>,
) {
    // ev[2] = menu_index, ev[3] = item_id
    let item_id = ev[3];
    if let Some(&(_, cb, ud)) = st.menu_callbacks.iter().find(|e| e.0 == win_id) {
        pending_cbs.push(PendingCallback {
            sample: None,
            id: item_id,
            event_type: compositor::EVT_MENU_ITEM,
            cb,
            userdata: ud,
        });
    }
}
