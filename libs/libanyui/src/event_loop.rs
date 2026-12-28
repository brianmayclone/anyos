//! Event loop — polls compositor events via DLL, dispatches via virtual methods, renders.
//!
//! Window management uses libcompositor.dlib (user-space compositor), NOT kernel syscalls.
//! Events are received via the compositor's IPC protocol (EVT_* = 0x3001-0x300A).
//! Rendering writes directly to the window's SHM surface, then calls present().
//!
//! # Event dispatch flow:
//!
//! 1. **MOUSE_MOVE**: Hit-test → update hovered control (fire MouseEnter/MouseLeave).
//!    If a control is pressed, dispatch handle_mouse_move for drag.
//! 2. **MOUSE_DOWN**: Hit-test → set pressed control, update focus (fire Focus/Blur),
//!    dispatch handle_mouse_down on the hit control.
//! 3. **MOUSE_UP**: If pressed control is still under cursor → dispatch handle_mouse_up,
//!    then handle_click. Check for double-click.
//! 4. **KEY_DOWN**: Dispatch to focused control via handle_key_down.
//! 5. **SCROLL**: Dispatch to control under cursor via handle_scroll.
//! 6. **WINDOW_CLOSE**: Fire close callback, queue window for removal.
//! 7. **WINDOW_RESIZE**: Update window size, fire resize callback.

mod callbacks;
pub(crate) mod damage;
pub(crate) mod drag;
mod drawing;
mod drops;
mod focus;
mod keys;
pub(crate) mod menus;
mod mouse;
mod painting;
mod pointer;
mod tooltip;
mod tree;
mod window_events;

use alloc::vec::Vec;

use crate::{compositor, control};
use crate::control::ControlId;
use crate::event_loop::callbacks::{InputSample, PendingCallback, fire_event_callback};
use crate::event_loop::damage::collect_damage;
use crate::event_loop::drawing::{advance_motion, draw_popup, draw_window, lay_out};
use crate::event_loop::drops::{
    drag_ended, drag_entered, drag_feedback, drag_left, drag_over, dropped,
};
use crate::event_loop::focus::{blink, cycle_focus};
use crate::event_loop::keys::{key_pressed, key_released};
use crate::event_loop::menus::{accept_popup, dismiss_popup};
use crate::event_loop::mouse::{button_pressed, button_released, pointer_moved, wheel_turned};
use crate::event_loop::pointer::captured_pointer;
use crate::event_loop::tooltip::show_tooltip;
use crate::event_loop::tree::{clear_tracking_for, mark_tree_dirty, remove_subtree};
use crate::event_loop::window_events::{
    close_requested, focus_gained, focus_lost, fullscreen_entered, fullscreen_left, menu_item,
    moved, resized, title_action,
};

/// The compositor publishes the current interval alongside the motion
/// flags. An older desktop leaves the high half zero. Never call ConfD here.
fn double_click_ms() -> u32 {
    let ms = unsafe { core::ptr::read_volatile(0x0400_001c as *const u32) } >> 16;
    if (100..=1000).contains(&ms) { ms } else { 400 }
}

const FRAME_ACK_TIMEOUT_MS: u32 = 100;

/// Run the event loop. Blocks until all windows are closed or quit is requested.
/// Event-driven: blocks on `evt_chan_wait` until the compositor delivers an event
/// or the next timer fires. VSync back-pressure uses a shorter timeout.
pub fn run() {
    loop {
        if run_once() == 0 {
            break;
        }

        // Compute time until next timer fires
        let st = crate::state();
        let now = crate::syscall::uptime_ms();
        let mut min_wait: u32 = 1000; // default: wake every 1s max
        for slot in &st.timers.slots {
            let elapsed_since_fire = now.wrapping_sub(slot.last_fired_ms);
            if elapsed_since_fire >= slot.interval_ms {
                min_wait = 0; // timer already overdue — don't block
                break;
            }
            let remaining = slot.interval_ms - elapsed_since_fire;
            if remaining < min_wait {
                min_wait = remaining;
            }
        }

        if crate::controls::scroll_view::has_active_kinetic_scrolls(&st.controls) {
            min_wait = min_wait.min(16);
        }

        if let Some(wait) = st.motion_clock.wait_ms(now) {
            min_wait = min_wait.min(wait);
        }
        if let Some(wait) = st.caret.wait_ms(now) {
            min_wait = min_wait.min(wait);
        }

        // Tooltip delay: wake up when tooltip should appear
        if st.tooltip_pending_id.is_some() {
            let elapsed = now.wrapping_sub(st.tooltip_hover_start);
            if elapsed >= 500 {
                min_wait = 0;
            } else {
                min_wait = min_wait.min(500 - elapsed);
            }
        }

        // VSync back-pressure: poll faster when a frame is pending ACK
        if st.comp_windows.iter().any(|cw| cw.frame_presented || cw.transition.is_some()) {
            min_wait = min_wait.min(8);
        }

        if min_wait > 0 {
            // Block until compositor sends event OR timer timeout
            crate::marshal::wait(st.reply_channel_id, st.sub_id, min_wait);
        }
    }
}

/// Process one frame of events + rendering. Returns 1 if windows remain, 0 if done.
pub fn run_once() -> u32 {
    let mut pending_cbs: Vec<PendingCallback> = Vec::new();
    let mut windows_to_close: Vec<ControlId> = Vec::new();

    // Refresh the cached DPI scale factor once per frame so all
    // scale()/unscale() calls within this iteration use a consistent value.
    crate::theme::refresh_scale_cache();

    let st = crate::state();
    // The user signed out or the desktop crashed. Nobody can see or close
    // the windows any more, so the program ends as if they had been closed.
    if st.desktop != 0 && anyos_std::process::desktop() != st.desktop {
        return 0;
    }
    if st.quit_requested || (st.windows.is_empty() && st.tray_callbacks.is_empty()) {
        return 0;
    }

    crate::marshal::drain(st);

    {
        let now = crate::syscall::uptime_ms();
        for slot in &mut st.timers.slots {
            if now.wrapping_sub(slot.last_fired_ms) >= slot.interval_ms {
                pending_cbs.push(PendingCallback {
                    sample: None,
                    id: slot.id,
                    event_type: 0,
                    cb: slot.callback,
                    userdata: slot.userdata,
                });
                slot.last_fired_ms = now;
            }
        }
    }

    {
        let now = crate::syscall::uptime_ms();
        let mut moved_scrolls: Vec<ControlId> = Vec::new();
        crate::controls::scroll_view::advance_kinetic_scrolls(
            &mut st.controls,
            now,
            &mut moved_scrolls,
        );
        for id in moved_scrolls {
            fire_event_callback(&st.controls, id, control::EVENT_SCROLL, &mut pending_cbs);
            fire_event_callback(&st.controls, id, control::EVENT_CHANGE, &mut pending_cbs);
        }
    }

    {
        const TOOLTIP_DELAY_MS: u32 = 500;
        if let Some(pending_id) = st.tooltip_pending_id {
            let now = crate::syscall::uptime_ms();
            if now.wrapping_sub(st.tooltip_hover_start) >= TOOLTIP_DELAY_MS {
                // Still hovering the same control?
                if st.hovered == Some(pending_id) {
                    st.tooltip_pending_id = None;
                    show_tooltip(st, pending_id);
                } else {
                    st.tooltip_pending_id = None;
                }
            }
        }
    }

    // Drain the pending and live events once, then dispatch per window.
    let mut all_events: Vec<[u32; 5]> = Vec::new();
    {
        let mut tmp = [0u32; 5];
        while compositor::poll_any_event(st.channel_id, st.sub_id, &mut tmp) {
            // The compositor acknowledges an explicit exit with a reply.
            // Route it through the same window and surface restore as Alt+Enter.
            if tmp[0] == compositor::RESP_FULLSCREEN_EXITED {
                tmp[0] = compositor::EVT_FULLSCREEN_EXIT;
            }
            all_events.push(tmp);
            tmp = [0u32; 5];
        }
    }

    // Scale changes may arrive together with a physical resize. A new
    // surface must be ready before dispatching input or exposing it to apps.
    if all_events.iter().any(|e| e[0] == 0x0052) {
        crate::theme::refresh_scale_cache();
    }
    let scale = crate::theme::scale_factor();
    if st.applied_scale != scale {
        st.applied_scale = scale;
        dismiss_popup(st);
        st.tooltip_pending_id = None;
        for wi in 0..st.comp_windows.len() {
            let cw = &mut st.comp_windows[wi];
            if all_events.iter().any(|e| e[0] == compositor::EVT_RESIZE && e[1] == cw.window_id) {
                continue;
            }
            let win_id = st.windows[wi];
            let fixed = crate::window_fit::applies(cw.flags);
            let logical = if fixed {
                crate::window_fit::size(cw.wanted, cw.flags)
            } else {
                (cw.logical_width, cw.logical_height)
            };
            let physical = (crate::theme::scale(logical.0), crate::theme::scale(logical.1));
            if cw.saved_logical_size_fs.is_some() ||
                !cw.replace_surface(st.channel_id, physical, logical) {
                // Keep fullscreen at the output resolution. A failed
                // allocation must keep the original mapping and stride.
                cw.logical_width = crate::theme::unscale_u32(cw.width).max(1);
                cw.logical_height = crate::theme::unscale_u32(cw.height).max(1);
            }
            cw.dirty = true;
            cw.dirty_rect = None;
            let view = (cw.logical_width, cw.logical_height);
            let wanted = if fixed { cw.wanted } else { view };
            crate::window_fit::arrange(st, wi, view, wanted);
            if let Some(idx) = control::find_idx(&st.controls, win_id) {
                mark_tree_dirty(&mut st.controls, idx);
                crate::layout::perform_layout(&mut st.controls, win_id);
                fire_event_callback(&st.controls, win_id, control::EVENT_RESIZE, &mut pending_cbs);
            }
        }
        for control in &mut st.controls {
            crate::controls::icon_button::redraw_symbol(control);
        }
        st.needs_layout = true;
    }

    // ev[1] is a window ID (zero for windowless clients). The icon ID
    // is the first argument in both delivery paths.
    for ev in all_events.iter_mut() {
        if ev[0] == compositor::EVT_STATUS_ICON_SECONDARY {
            crate::tray::secondary(st, ev);
            ev[0] = 0;
        } else if ev[0] == compositor::EVT_STATUS_ICON_CLICK {
            let icon_id = ev[2];
            if let Some((cb, ud)) = crate::tray::clicked(st, ev) {
                pending_cbs.push(PendingCallback {
                    sample: None,
                    id: icon_id,
                    event_type: compositor::EVT_STATUS_ICON_CLICK,
                    cb,
                    userdata: ud,
                });
            }
            ev[0] = 0; // consume
        }
    }

    // Context menu popups are separate compositor windows. Their events must
    // be handled before normal window events to ensure dismiss-on-outside-click.
    {
        let popup_wid = st.popup.as_ref().map(|p| p.window_id);
        if let Some(popup_window_id) = popup_wid {
            for ev in all_events.iter_mut() {
                // Handle events for the popup window
                if ev[0] >= 0x3000 && ev[1] == popup_window_id {
                    match ev[0] {
                        compositor::EVT_MOUSE_MOVE => {
                            // Physical pixels from compositor — convert to logical
                            // so bounds checks align with the menu control's logical dimensions.
                            let mx = crate::theme::unscale_pointer(ev[2] as i32);
                            let my = crate::theme::unscale_pointer(ev[3] as i32);
                            // Extract popup data to release borrow before accessing controls
                            let popup_data = st.popup.as_ref().map(|p| (p.margin, p.menu_id));
                            if let Some((margin, menu_id)) = popup_data {
                                if let Some(idx) = control::find_idx(&st.controls, menu_id) {
                                    // The popup has its own damage flag. Redraw it only when
                                    // crossing rows, not for each pixel of mouse movement.
                                    st.controls[idx].base_mut().dirty = false;
                                    let mw = st.controls[idx].base().w;
                                    let mh = st.controls[idx].base().h;
                                    if mx >= margin
                                        && my >= margin
                                        && mx < margin + mw as i32
                                        && my < margin + mh as i32
                                    {
                                        // Inside menu bounds → dispatch move
                                        let local_x = mx - margin;
                                        let local_y = my - margin;
                                        st.controls[idx].handle_mouse_move(local_x, local_y);
                                    } else {
                                        // In margin area → de-highlight
                                        st.controls[idx].handle_mouse_leave();
                                    }
                                    if let Some(ref mut p) = st.popup {
                                        p.dirty |= st.controls[idx].base().dirty;
                                    }
                                }
                            }
                        }
                        compositor::EVT_MOUSE_DOWN => {
                            // Physical pixels from compositor — convert to logical.
                            let mx = crate::theme::unscale_pointer(ev[2] as i32);
                            let my = crate::theme::unscale_pointer(ev[3] as i32);
                            let popup_data = st.popup.as_ref().map(|p| (p.margin, p.menu_id));
                            if let Some((margin, menu_id)) = popup_data {
                                if let Some(idx) = control::find_idx(&st.controls, menu_id) {
                                    let mw = st.controls[idx].base().w;
                                    let mh = st.controls[idx].base().h;
                                    if mx >= margin
                                        && my >= margin
                                        && mx < margin + mw as i32
                                        && my < margin + mh as i32
                                    {
                                        st.pressed = Some(menu_id);
                                        st.pressed_button = ev[4] & 0xFF;
                                    } else {
                                        // Click outside menu area in popup → dismiss
                                        dismiss_popup(st);
                                    }
                                }
                            }
                        }
                        compositor::EVT_MOUSE_UP => {
                            // Physical pixels from compositor — convert to logical.
                            let mx = crate::theme::unscale_pointer(ev[2] as i32);
                            let my = crate::theme::unscale_pointer(ev[3] as i32);
                            if let Some(menu_id) = st.pressed.take() {
                                let margin = st.popup.as_ref().map(|p| p.margin).unwrap_or(0);
                                if let Some(idx) = control::find_idx(&st.controls, menu_id) {
                                    let (ax, ay) =
                                        (st.controls[idx].base().x, st.controls[idx].base().y);
                                    let local_x = mx - margin - ax;
                                    let local_y = my - margin - ay;
                                    let click_resp =
                                        st.controls[idx].handle_click(local_x, local_y, 0x01);

                                    if click_resp.fire_click {
                                        accept_popup(st, idx, false, &mut pending_cbs);
                                    }
                                }
                            }
                        }
                        compositor::EVT_MOUSE_SCROLL => {
                            let menu_id = st.popup.as_ref().map(|p| p.menu_id);
                            if let Some(idx) =
                                menu_id.and_then(|id| control::find_idx(&st.controls, id))
                            {
                                st.controls[idx].handle_scroll(ev[2] as i32);
                                if let Some(ref mut p) = st.popup {
                                    p.dirty = true;
                                }
                            }
                        }
                        compositor::EVT_FOCUS_LOST => {
                            // Another window gained focus → dismiss popup
                            // But NOT for AutoComplete popups — they intentionally
                            // keep focus on the main window's text field.
                            let is_ac = st
                                .popup
                                .as_ref()
                                .map(|p| p.owner_autocomplete.is_some())
                                .unwrap_or(false);
                            if !is_ac {
                                dismiss_popup(st);
                            }
                        }
                        // Alt+F4 while a list is open closes the list.
                        compositor::EVT_WINDOW_CLOSE => dismiss_popup(st),
                        compositor::EVT_KEY_DOWN => {
                            let keycode = ev[2];
                            if keycode == control::KEY_ESCAPE {
                                dismiss_popup(st);
                            } else if keycode == control::KEY_TAB {
                                // The list closes and the focus moves on from its control.
                                let window = st.popup.as_ref().and_then(|p| st.windows.get(p.owner_win_idx)).copied();
                                dismiss_popup(st);
                                if let Some(window) = window {
                                    let reverse = (ev[4] | st.tracked_modifiers) & control::MOD_SHIFT != 0;
                                    cycle_focus(st, window, &mut pending_cbs, reverse);
                                }
                            } else {
                                let menu_id = st.popup.as_ref().map(|p| p.menu_id);
                                let owner_ac = st.popup.as_ref().and_then(|p| p.owner_autocomplete);
                                if owner_ac.is_none() {
                                    if let Some(menu_id) = menu_id {
                                        if let Some(idx) = control::find_idx(&st.controls, menu_id)
                                        {
                                            let resp =
                                                st.controls[idx].handle_key_down(keycode, ev[3], 0);
                                            st.controls[idx].base_mut().mark_dirty();
                                            if let Some(ref mut popup) = st.popup {
                                                popup.dirty = true;
                                            }
                                            if resp.fire_click {
                                                accept_popup(st, idx, true, &mut pending_cbs);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                    // Mark event as consumed so per-window loop skips it
                    ev[0] = 0;
                }
            }

            // Check if any MOUSE_DOWN for a non-popup window while popup is active → dismiss
            if st.popup.is_some() {
                for ev in all_events.iter_mut() {
                    if ev[0] == compositor::EVT_MOUSE_DOWN && ev[1] != popup_window_id {
                        dismiss_popup(st);
                        break;
                    }
                }
            }
        }
    }

    for ev in all_events.iter() {
        if ev[0] == 0 {
            continue;
        }
        match ev[0] {
            // EVT_THEME_CHANGED (0x0050): mark all windows dirty so every
            // control re-renders with the new theme palette.
            0x0050 => {
                if let Some(change) = crate::theme::take_change() {
                    for ctrl in st.controls.iter_mut() {
                        control::apply_palette(ctrl.as_mut(), &change);
                    }
                }
                for &win_id in &st.windows {
                    if let Some(idx) = crate::control::find_idx(&st.controls, win_id) {
                        mark_tree_dirty(&mut st.controls, idx);
                        fire_event_callback(
                            &st.controls,
                            win_id,
                            control::EVENT_THEME_CHANGED,
                            &mut pending_cbs,
                        );
                    }
                }
            }
            // EVT_FONT_SMOOTHING_CHANGED (0x0051): mark all windows dirty
            // so text re-renders with the new smoothing mode.
            0x0051 => {
                for &win_id in &st.windows {
                    if let Some(idx) = crate::control::find_idx(&st.controls, win_id) {
                        mark_tree_dirty(&mut st.controls, idx);
                    }
                }
            }
            // The scale snapshot above also handles coalesced or lost broadcasts.
            0x0052 => {}
            0x0060 => {
                // EVT_WINDOW_OPENED: ev[1] = app_tid
                if let Some((cb, ud)) = st.on_window_opened {
                    pending_cbs.push(PendingCallback {
                        sample: None,
                        id: ev[1],
                        event_type: 0x0060,
                        cb,
                        userdata: ud,
                    });
                }
            }
            0x0061 => {
                // EVT_WINDOW_CLOSED: ev[1] = app_tid
                if let Some((cb, ud)) = st.on_window_closed {
                    pending_cbs.push(PendingCallback {
                        sample: None,
                        id: ev[1],
                        event_type: 0x0061,
                        cb,
                        userdata: ud,
                    });
                }
            }
            0x0064 => {
                // EVT_WINDOW_LIST_ENTRY: ev[1] = app_tid
                st.window_list_buffer.push(ev[1]);
            }
            0x0065 => {
                // EVT_WINDOW_LIST_END: ev[1] = count
                if let Some((cb, ud)) = st.on_window_list {
                    pending_cbs.push(PendingCallback {
                        sample: None,
                        id: ev[1], // count
                        event_type: 0x0065,
                        cb,
                        userdata: ud,
                    });
                }
                // Buffer is cleared on next request_window_list() call
            }
            _ => {}
        }
    }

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
                compositor::EVT_FOCUS_GAINED => focus_gained(st, win_id, &mut pending_cbs),
                compositor::EVT_FOCUS_LOST => focus_lost(st, win_id, &mut pending_cbs),
                compositor::EVT_WINDOW_CLOSE => {
                    close_requested(st, win_id, &mut pending_cbs, &mut windows_to_close)
                }

                compositor::EVT_MOUSE_MOVE => {
                    pointer_moved(st, win_id, comp_window_id, ev, &mut pending_cbs)
                }

                compositor::EVT_MOUSE_DOWN => button_pressed(st, win_id, ev, &mut pending_cbs),

                compositor::EVT_MOUSE_UP => {
                    button_released(st, wi, comp_window_id, ev, &mut pending_cbs)
                }

                compositor::EVT_KEY_DOWN => key_pressed(st, wi, win_id, ev, &mut pending_cbs),

                compositor::EVT_KEY_UP => key_released(st, win_id, ev, &mut pending_cbs),

                compositor::EVT_MOUSE_SCROLL => wheel_turned(st, win_id, ev, &mut pending_cbs),

                compositor::EVT_RESIZE => resized(st, wi, win_id, ev, &mut pending_cbs),

                crate::title_actions::EVT_TITLE_ACTION => {
                    title_action(st, win_id, ev, &mut pending_cbs)
                }

                compositor::EVT_WINDOW_MOVED => moved(st, wi, ev),

                compositor::EVT_WINDOW_MAXIMIZED => {
                    let event = if ev[2] != 0 { control::EVENT_MAXIMIZED } else { control::EVENT_RESTORED };
                    fire_event_callback(&st.controls, win_id, event, &mut pending_cbs);
                }

                compositor::EVT_FULLSCREEN_ENTER => {
                    fullscreen_entered(st, wi, win_id, comp_window_id, ev, &mut pending_cbs)
                }

                compositor::EVT_FULLSCREEN_EXIT => {
                    fullscreen_left(st, wi, win_id, &mut pending_cbs)
                }

                compositor::EVT_FRAME_ACK => {
                    // VSync callback: compositor has composited our frame to screen.
                    // Clear back-pressure so we can present the next frame.
                    if wi < st.comp_windows.len() {
                        st.comp_windows[wi].frame_presented = false;
                    }
                }

                compositor::EVT_MENU_ITEM => menu_item(st, win_id, ev, &mut pending_cbs),

                compositor::EVT_DRAG_ENTER => drag_entered(st, win_id, comp_window_id, ev),

                compositor::EVT_DRAG_OVER => drag_over(st, win_id, ev, &mut pending_cbs),

                compositor::EVT_DRAG_LEAVE => drag_left(st, &mut pending_cbs),

                compositor::EVT_DROP => dropped(st, ev, &mut pending_cbs),

                compositor::EVT_DRAG_FEEDBACK => drag_feedback(st, comp_window_id, ev),

                compositor::EVT_DRAG_END => drag_ended(st, comp_window_id, ev, &mut pending_cbs),

                _ => {}
            }
        }
    }

    let channel_id = st.channel_id;
    for win_id in &windows_to_close {
        if let Some(wi) = st.windows.iter().position(|&w| w == *win_id) {
            let cw = &st.comp_windows[wi];
            compositor::destroy_window(channel_id, cw.window_id, cw.shm_id);
            st.comp_windows.remove(wi);
            st.windows.remove(wi);
        }
        clear_tracking_for(st, *win_id);
        remove_subtree(&mut st.controls, *win_id);
    }

    let mut semantic_requests = alloc::vec::Vec::new();
    {
        let st = crate::state();
        let mut acc_events: alloc::vec::Vec<(crate::control::ControlId, u32)> =
            alloc::vec::Vec::new();
        // Temporarily take `acc` out of `st` to satisfy the borrow checker:
        // poll_and_handle needs &mut AccState (from st.acc) AND &mut AnyuiState.
        if let Some(mut acc) = st.acc.take() {
            crate::accessibility::poll_and_handle(
                &mut acc, st, &mut acc_events, &mut semantic_requests,
            );
            st.acc = Some(acc);
        }
        // Fire each queued event (CLICK, SUBMIT, …) through the normal callback path.
        for (id, event_type) in acc_events {
            fire_event_callback(&st.controls, id, event_type, &mut pending_cbs);
        }
    }

    // A context menu tells that it is gone, after its choice if there was one.
    {
        let st = crate::state();
        let open = st.popup.as_ref().map_or(0, |p| p.menu_id);
        let before = core::mem::replace(&mut st.popup_seen, open);
        if before != open {
            fire_event_callback(&st.controls, before, control::EVENT_CLOSE, &mut pending_cbs);
        }
    }

    for pcb in pending_cbs {
        // A batch can include down, several deltas and up. Restore the
        // sample for each callback without holding a borrow across the FFI.
        match pcb.sample {
            Some(InputSample::TitleAction(action, generation)) => {
                // A previous callback in this same batch may have replaced
                // the entire bar (or closed the window).
                let st = crate::state();
                let Some(i) = st.windows.iter().position(|w| *w == pcb.id) else { continue };
                if st.comp_windows[i].title_bar.generation == generation {
                    (pcb.cb)(pcb.id, action, pcb.userdata);
                }
                continue;
            }
            Some(InputSample::Key([key, ch, mods])) => {
                let st = crate::state();
                st.last_keycode = key;
                st.last_char_code = ch;
                st.last_modifiers = mods;
            }
            Some(sample) => {
                let st = crate::state();
                let Some(i) = control::find_idx(&st.controls, pcb.id) else { continue };
                let Some(canvas) = control::cast_mut::<crate::controls::canvas::Canvas>(
                    &mut st.controls[i], control::ControlKind::Canvas,
                ) else { continue };
                match sample {
                    InputSample::Pointer(x, y, button) => {
                        canvas.last_mouse_x = x;
                        canvas.last_mouse_y = y;
                        canvas.mouse_button = button;
                    }
                    InputSample::Wheel(dz) => canvas.last_wheel_dz = dz,
                    InputSample::Key(_) | InputSample::TitleAction(..) => unreachable!(),
                }
            }
            None => {}
        }
        (pcb.cb)(pcb.id, pcb.event_type, pcb.userdata);
    }

    // Resolve each semantic action against the live tree. Its callback may
    // rebuild the controls or open a modal before the next request.
    for request in semantic_requests {
        crate::accessibility::semantic::dispatch(&request);
    }

    // Tear down a finished drag session now that DROP / DRAG_END callbacks
    // had a chance to read the payload via anyui_drag_get_payload.
    {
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

    // Re-acquire state (callbacks may have modified it)
    let st = crate::state();
    if st.quit_requested || (st.windows.is_empty() && st.tray_callbacks.is_empty()) {
        return 0;
    }

    lay_out(st);

    // Sample all transitions on the same clock. A normal repaint visits only
    // newly dirty controls here. Idle windows pay no control scan.
    let now = crate::syscall::uptime_ms();
    advance_motion(st, now);

    blink(st, now);

    // Push-based: only scan when mark_dirty() was called since last render.
    // On idle frames (no events, no timers), this entire phase is skipped.
    // Walks the control tree to compute absolute positions and union dirty
    // rects — enabling selective rendering in Phase 4 (only controls that
    // intersect the dirty rect are re-rendered).
    collect_damage(st);

    // Incremental rendering: only re-render controls that intersect the dirty
    // rect, copy only the dirty region to SHM, and tell the compositor which
    // rect changed. For typical interactions (hover, click, typing) this is
    // 50-500x faster than a full-window redraw.
    for wi in 0..st.windows.len() {
        draw_window(st, wi);
    }

    draw_popup(st);

    1
}

/// Programmatically resize a window. `window_id` is the compositor window ID,
/// `logical_w` / `logical_h` are in logical (unscaled) pixels.
/// Mirrors the EVT_RESIZE path in run_once() but without a compositor event.
pub(crate) fn external_resize(
    st: &mut crate::AnyuiState,
    comp_window_id: u32,
    logical_w: u32,
    logical_h: u32,
) {
    let phys_w = crate::theme::scale(logical_w);
    let phys_h = crate::theme::scale(logical_h);

    // Find the comp_window index.
    let wi = match st
        .comp_windows
        .iter()
        .position(|cw| cw.window_id == comp_window_id)
    {
        Some(i) => i,
        None => return,
    };

    if !st.comp_windows[wi].replace_surface(st.channel_id, (phys_w, phys_h), (logical_w, logical_h)) {
        return;
    }

    // Update the Window control and re-layout.
    let win_id = if wi < st.windows.len() {
        st.windows[wi]
    } else {
        return;
    };
    if let Some(idx) = control::find_idx(&st.controls, win_id) {
        let least = crate::window_fit::least(st, wi);
        crate::window_fit::arrange(st, wi, (logical_w, logical_h), least);
        crate::layout::perform_layout(&mut st.controls, win_id);
    }
    st.needs_layout = true;
}
