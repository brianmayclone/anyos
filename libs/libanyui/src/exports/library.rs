//! Start and end of the library, its event loop and timers.

use alloc::vec::Vec;

use crate::{caret, compositor, control, event_loop, motion, syscall, theme, timer};
use crate::state::{AnyuiState, STATE, make_compositor_reply_channel_name, state};

/// Initialize the anyui framework. Must be called before any other function.
/// Connects to the compositor via libcompositor.dlib. Returns 1 on success.
#[no_mangle]
pub extern "C" fn anyui_init() -> u32 {
    let already_initialized = unsafe { (*core::ptr::addr_of!(STATE)).is_some() };
    if already_initialized {
        return 1;
    }

    // A text boot omits the fixed-address compositor library.
    let desktop = anyos_std::process::desktop();
    if desktop == 0 {
        return 0;
    }
    let mut sub_id: u32 = 0;
    let channel_id = compositor::init(&mut sub_id);
    if channel_id == 0 {
        return 0;
    }
    let (reply_name, reply_len) = make_compositor_reply_channel_name(syscall::get_tid());
    let reply_channel_id = syscall::evt_chan_create(reply_name.as_ptr(), reply_len);
    if reply_channel_id == 0 {
        return 0;
    }

    // Load theme palettes from /System/compositor/themes/{dark,light}.conf.
    // Falls back to built-in defaults for missing files / keys.
    // Sandboxed GUI apps can use the built-in palettes without requesting
    // file access solely for optional theme files.
    const CAP_FILESYSTEM: u32 = 1;
    let caps = anyos_std::process::get_capabilities();
    if caps != u32::MAX && caps & CAP_FILESYSTEM != 0 {
        theme::load_from_disk();
    }

    // Later theme changes are measured against this palette.
    let _ = theme::take_change();

    // Read the current DPI scale factor from the shared page so that
    // scale()/scale_i32() return correct values from the very first call
    // (before the event loop starts refreshing the cache every frame).
    theme::refresh_scale_cache();

    unsafe {
        STATE = Some(AnyuiState {
            controls: Vec::new(),
            next_id: 1,
            windows: Vec::new(),
            comp_windows: Vec::new(),
            applied_scale: theme::scale_factor(),
            quit_requested: false,
            desktop,
            channel_id,
            reply_channel_id,
            sub_id,
            focused: None,
            pressed: None,
            hovered: None,
            last_click_id: None,
            last_click_tick: 0,
            click_count: 0,
            pressed_button: 0,
            last_mouse_x: 0,
            last_mouse_y: 0,
            press_mouse_x: 0,
            press_mouse_y: 0,
            active_tooltip: None,
            tooltip_pending_id: None,
            tooltip_hover_start: 0,
            popup: None,
            asked_menu: None,
            popup_seen: 0,
            drag: None,
            drag_release_pending: false,
            incoming_drag: None,
            incoming_release_pending: false,
            timers: timer::TimerState::new(),
            motion_clock: motion::Clock::default(),
            caret: caret::Clock::default(),
            needs_repaint: true,
            needs_layout: true,
            last_keycode: 0,
            last_char_code: 0,
            last_modifiers: 0,
            tracked_modifiers: 0,
            deferred: Default::default(),
            current_cursor: 0,
            on_window_opened: None,
            on_window_closed: None,
            on_window_list: None,
            window_list_buffer: Vec::new(),
            modal_stack: Vec::new(),
            owners_only: false,
            tray_callbacks: Vec::new(),
            tray: Default::default(),
            menu_callbacks: Vec::new(),
            acc: {
                let pid = libsyscall::get_tid();
                if pid != 0 {
                    Some(crate::accessibility::AccState::new(pid))
                } else {
                    None
                }
            },
        });
    }
    1
}

/// Shut down the anyui framework and destroy all windows.
#[no_mangle]
pub extern "C" fn anyui_shutdown() {
    let st = state();
    let channel_id = st.channel_id;
    // Destroy popup window if active
    if let Some(popup) = st.popup.take() {
        compositor::destroy_window(channel_id, popup.window_id, popup.shm_id);
    }
    for cw in &st.comp_windows {
        compositor::destroy_window(channel_id, cw.window_id, cw.shm_id);
    }
    unsafe {
        STATE = None;
    }
}

#[no_mangle]
pub extern "C" fn anyui_run() {
    event_loop::run();
}

#[no_mangle]
pub extern "C" fn anyui_run_once() -> u32 {
    event_loop::run_once()
}

#[no_mangle]
pub extern "C" fn anyui_quit() {
    state().quit_requested = true;
}

/// Register a periodic timer. Returns a timer ID (>0).
/// The callback fires on the UI thread during run_once(), at approximately
/// the given interval. Receives (timer_id, 0, userdata).
#[no_mangle]
pub extern "C" fn anyui_set_timer(interval_ms: u32, cb: control::Callback, userdata: u64) -> u32 {
    state().timers.set_timer(interval_ms, cb, userdata)
}

/// Remove a timer by ID. No-op if the timer ID is invalid.
#[no_mangle]
pub extern "C" fn anyui_kill_timer(timer_id: u32) {
    state().timers.kill_timer(timer_id);
}
