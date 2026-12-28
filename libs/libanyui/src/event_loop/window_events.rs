//! What the compositor tells about a window itself: focus, size, place, full
//! screen, its title and menu, and that a frame is on the screen.

use alloc::vec::Vec;

use crate::{compositor, control};
use crate::control::ControlId;
use crate::event_loop::callbacks::{InputSample, PendingCallback, fire_event_callback};
use crate::event_loop::drops::{
    drag_ended, drag_entered, drag_feedback, drag_left, drag_over, dropped,
};
use crate::event_loop::focus::holds_focus;
use crate::event_loop::keys::{key_pressed, key_released};
use crate::event_loop::mouse::{button_pressed, button_released, pointer_moved, wheel_turned};
use crate::event_loop::pointer::captured_pointer;
use crate::state::AnyuiState;

/// Hands the events to the windows they belong to, window by window.
pub(crate) fn window_events(
    st: &mut AnyuiState,
    all_events: &[[u32; 5]],
    pending_cbs: &mut Vec<PendingCallback>,
    windows_to_close: &mut Vec<ControlId>,
) {
    let modal_blocks: Vec<bool> =
        st.windows.iter().map(|&w| crate::modal::blocks(&st.modal_stack, st.owners_only, w)).collect();
    let win_count = st.windows.len();
    for wi in 0..win_count {
        if wi >= st.windows.len() {
            break;
        }
        let win_id = st.windows[wi];
        let comp_window_id = st.comp_windows[wi].window_id;

        // Modal event filtering: skip input events for non-modal windows.
        // Allow EVT_WINDOW_CLOSE (0x3007) and EVT_FRAME_ACK (0x300B) through
        // so that windows can still be closed and rendering continues.
        if modal_blocks[wi] {
            // Still process non-input events for this window
            for ev in all_events.iter() {
                if ev[0] == 0 {
                    continue;
                }
                if ev[0] >= 0x3000 && ev[1] != comp_window_id {
                    continue;
                }
                match ev[0] {
                    compositor::EVT_WINDOW_CLOSE => {
                        close_requested(st, win_id, pending_cbs, windows_to_close)
                    }
                    compositor::EVT_FRAME_ACK => {
                        if let Some(cw) = st.comp_windows.get_mut(wi) {
                            cw.frame_presented = false;
                        }
                    }
                    _ => {} // Discard all other events for blocked windows
                }
            }
            continue;
        }

        // Process events that belong to this window
        // Buffer layout: [event_type, window_id, arg1, arg2, arg3]
        for ev in all_events.iter() {
            // Skip consumed popup events
            if ev[0] == 0 {
                continue;
            }
            // Window-specific events (0x3000+): filter by window_id
            if ev[0] >= 0x3000 && ev[1] != comp_window_id {
                continue;
            }
            // Broadcast events (<0x1000): only process on first window
            if ev[0] < 0x1000 && wi > 0 {
                continue;
            }
            // Skip unknown range
            if ev[0] >= 0x1000 && ev[0] < 0x3000 {
                continue;
            }

            if ev[4] & compositor::POINTER_LOCKED != 0
                && matches!(ev[0], compositor::EVT_MOUSE_MOVE | compositor::EVT_MOUSE_DOWN
                    | compositor::EVT_MOUSE_UP | compositor::EVT_MOUSE_SCROLL)
            {
                if let Some(callback) = captured_pointer(&st.controls, win_id, ev) {
                    pending_cbs.push(callback);
                }
                continue;
            }

            match ev[0] {
                compositor::EVT_FOCUS_GAINED => focus_gained(st, win_id, pending_cbs),
                compositor::EVT_FOCUS_LOST => focus_lost(st, win_id, pending_cbs),
                compositor::EVT_WINDOW_CLOSE => {
                    close_requested(st, win_id, pending_cbs, windows_to_close)
                }

                compositor::EVT_MOUSE_MOVE => {
                    pointer_moved(st, win_id, comp_window_id, ev, pending_cbs)
                }

                compositor::EVT_MOUSE_DOWN => button_pressed(st, win_id, ev, pending_cbs),

                compositor::EVT_MOUSE_UP => {
                    button_released(st, wi, comp_window_id, ev, pending_cbs)
                }

                compositor::EVT_KEY_DOWN => key_pressed(st, wi, win_id, ev, pending_cbs),

                compositor::EVT_KEY_UP => key_released(st, win_id, ev, pending_cbs),

                compositor::EVT_MOUSE_SCROLL => wheel_turned(st, win_id, ev, pending_cbs),

                compositor::EVT_RESIZE => resized(st, wi, win_id, ev, pending_cbs),

                crate::title_actions::EVT_TITLE_ACTION => {
                    title_action(st, win_id, ev, pending_cbs)
                }

                compositor::EVT_WINDOW_MOVED => moved(st, wi, ev),

                compositor::EVT_WINDOW_MAXIMIZED => {
                    let event = if ev[2] != 0 { control::EVENT_MAXIMIZED } else { control::EVENT_RESTORED };
                    fire_event_callback(&st.controls, win_id, event, pending_cbs);
                }

                compositor::EVT_FULLSCREEN_ENTER => {
                    fullscreen_entered(st, wi, win_id, comp_window_id, ev, pending_cbs)
                }

                compositor::EVT_FULLSCREEN_EXIT => {
                    fullscreen_left(st, wi, win_id, pending_cbs)
                }

                compositor::EVT_FRAME_ACK => {
                    // VSync callback: compositor has composited our frame to screen.
                    // Clear back-pressure so we can present the next frame.
                    if wi < st.comp_windows.len() {
                        st.comp_windows[wi].frame_presented = false;
                    }
                }

                compositor::EVT_MENU_ITEM => menu_item(st, win_id, ev, pending_cbs),

                compositor::EVT_DRAG_ENTER => drag_entered(st, win_id, comp_window_id, ev),

                compositor::EVT_DRAG_OVER => drag_over(st, win_id, ev, pending_cbs),

                compositor::EVT_DRAG_LEAVE => drag_left(st, pending_cbs),

                compositor::EVT_DROP => dropped(st, ev, pending_cbs),

                compositor::EVT_DRAG_FEEDBACK => drag_feedback(st, comp_window_id, ev),

                compositor::EVT_DRAG_END => drag_ended(st, comp_window_id, ev, pending_cbs),

                _ => {}
            }
        }
    }
}

/// The window gets the keys now.
fn focus_gained(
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
fn focus_lost(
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
fn close_requested(
    st: &mut AnyuiState,
    win_id: ControlId,
    pending_cbs: &mut Vec<PendingCallback>,
    windows_to_close: &mut Vec<ControlId>,
) {
    if windows_to_close.contains(&win_id) {
        return;
    }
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
fn resized(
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
fn title_action(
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
fn moved(st: &mut AnyuiState, wi: usize, ev: &[u32; 5]) {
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
fn fullscreen_entered(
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
fn fullscreen_left(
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
fn menu_item(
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
