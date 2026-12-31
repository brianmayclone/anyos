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

mod broadcasts;
mod callbacks;
pub(crate) mod deferred;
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
pub(crate) mod tree;
mod window_events;

use alloc::vec::Vec;

use crate::{compositor, control};
use crate::control::ControlId;
use crate::event_loop::broadcasts::{broadcasts, scale_changed, status_icon_events};
use crate::event_loop::callbacks::{
    PendingCallback, collect_timers, fire_event_callback, run_callbacks,
};
use crate::event_loop::damage::collect_damage;
use crate::event_loop::drag::finish_drag;
use crate::event_loop::drawing::{advance_motion, draw_popup, draw_window, lay_out, scrolled_lists};
pub(crate) use focus::accepts_input;
use crate::event_loop::focus::blink;
use crate::event_loop::menus::menu_events;
use crate::event_loop::mouse::continue_scrolling;
use crate::event_loop::tooltip::show_due_tooltip;
use crate::event_loop::tree::close_windows;
use crate::event_loop::window_events::window_events;

/// The compositor publishes the current interval alongside the motion
/// flags. An older desktop leaves the high half zero. Never call ConfD here.
fn double_click_ms() -> u32 {
    let ms = unsafe { core::ptr::read_volatile(0x0400_001c as *const u32) } >> 16;
    if (100..=1000).contains(&ms) { ms } else { 400 }
}

const FRAME_ACK_TIMEOUT_MS: u32 = 100;

/// A programmatic destroy does not notify the caller again. Detach all
/// descendants before their close handlers can re-enter the library.
pub(crate) fn destroy_window(id: ControlId) {
    let mut pending = Vec::new();
    close_windows(crate::state(), &[id], &mut pending);
    run_callbacks(pending);
}

/// Run the event loop. Blocks until all windows are closed or quit is requested.
/// Event-driven: blocks on `evt_chan_wait` until the compositor delivers an event
/// or the next timer fires. VSync back-pressure uses a shorter timeout.
pub fn run() {
    loop {
        let mut resume = false;
        if run_frame(&mut resume) == 0 {
            break;
        }

        // libcompositor may already hold the next key outside the IPC queue.
        if resume || crate::state().deferred.ready() {
            continue;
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
    run_frame(&mut false)
}

fn run_frame(resume: &mut bool) -> u32 {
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

    collect_timers(st, &mut pending_cbs);

    continue_scrolling(st, &mut pending_cbs);

    show_due_tooltip(st);

    // Drain the pending and live events once, then dispatch per window.
    let mut all_events: Vec<[u32; 5]> = Vec::new();
    deferred::start_frame(st);
    if let Some(key) = deferred::take(st) {
        all_events.push(key);
        *resume = true;
    } else {
        let mut tmp = [0u32; 5];
        while compositor::poll_any_event(st.channel_id, st.sub_id, &mut tmp) {
            if deferred::hold(st, &tmp) {
                tmp = [0; 5];
                continue;
            }
            // The compositor acknowledges an explicit exit with a reply.
            // Route it through the same window and surface restore as Alt+Enter.
            if tmp[0] == compositor::RESP_FULLSCREEN_EXITED {
                tmp[0] = compositor::EVT_FULLSCREEN_EXIT;
            }
            // Let callbacks choose the focus before reading the next key.
            let boundary = keys::boundary(st, &all_events, &tmp);
            all_events.push(tmp);
            if boundary {
                *resume = true;
                break;
            }
            tmp = [0u32; 5];
        }
    }

    // Scale changes may arrive together with a physical resize. A new
    // surface must be ready before dispatching input or exposing it to apps.
    if all_events.iter().any(|e| e[0] == 0x0052) {
        crate::theme::refresh_scale_cache();
    }
    scale_changed(st, &all_events, &mut pending_cbs);

    // ev[1] is a window ID (zero for windowless clients). The icon ID
    // is the first argument in both delivery paths.
    status_icon_events(st, &mut all_events, &mut pending_cbs);

    // Context menu popups are separate compositor windows. Their events must
    // be handled before normal window events to ensure dismiss-on-outside-click.
    menu_events(st, &mut all_events, &mut pending_cbs);

    broadcasts(st, &all_events, &mut pending_cbs);

    window_events(st, &all_events, &mut pending_cbs, &mut windows_to_close);

    close_windows(st, &windows_to_close, &mut pending_cbs);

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

    run_callbacks(pending_cbs);
    mouse::open_asked_menu(crate::state());

    // Resolve each semantic action against the live tree. Its callback may
    // rebuild the controls or open a modal before the next request.
    for request in semantic_requests {
        crate::accessibility::semantic::dispatch(&request);
    }

    // Tear down a finished drag session now that DROP / DRAG_END callbacks
    // had a chance to read the payload via anyui_drag_get_payload.
    finish_drag();

    // Re-acquire state (callbacks may have modified it)
    let st = crate::state();
    if st.quit_requested || (st.windows.is_empty() && st.tray_callbacks.is_empty()) {
        return 0;
    }

    lay_out(st);

    let scrolled = scrolled_lists(st);
    if !scrolled.is_empty() {
        run_callbacks(scrolled);
        let st = crate::state();
        if st.quit_requested || (st.windows.is_empty() && st.tray_callbacks.is_empty()) {
            return 0;
        }
        lay_out(st);
    }
    let st = crate::state();

    // Sample all transitions on the same clock. A normal repaint visits only
    // newly dirty controls here. Idle windows pay no control scan.
    let now = crate::syscall::uptime_ms();
    advance_motion(st, now);

    blink(st, now);

    // Push-based: only scan when mark_dirty() was called since last render.
    // On idle frames (no events, no timers), this entire phase is skipped.
    // Walks the control tree to compute absolute positions and union dirty
    // rects — enabling selective rendering (only controls that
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
