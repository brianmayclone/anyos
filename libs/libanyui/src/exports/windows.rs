//! Windows: create, move, resize, title, dialogs in front of others, full screen
//! and what the desktop tells about the windows of other programs.

use alloc::vec::Vec;

use crate::{
    compositor, control, controls, event_loop, modal, motion, syscall, title_bar,
    transition, window_fit,
};
use crate::window_room::Origin;
use crate::control::{Callback, ControlId, ControlKind};
use crate::state::{
    AnyuiState, CompWindow, FULLSCREEN_FB_PTR, FULLSCREEN_INFO, mark_needs_layout, state,
};

/// Change the final SHM mask, keeping the complete backing pixels intact.
/// Zero scale restores the original window shape.
#[no_mangle]
pub extern "C" fn anyui_set_window_clip(id: u32, scale: u32, l: i32, t: i32, r: i32, b: i32) -> u32 {
    if scale != 0 && !(100..=300).contains(&scale) {
        return 0;
    }
    let st = state();
    let Some(i) = st.windows.iter().position(|w| *w == id) else {
        return 0;
    };
    let win = &mut st.comp_windows[i];
    let clip = (scale != 0).then_some(([l, t, r, b], scale));
    if win.clip != clip {
        win.clip = clip;
        win.present_pending = true;
        win.pending_present_rect = None;
    }
    1
}

/// Animate the next change of everything inside control `id`. Call it right
/// before replacing the contents. `kind` is one of the constants in
/// `transition`. Returns 0 if the change appears at once, for example because
/// animations are off or the window was not painted yet.
#[no_mangle]
pub extern "C" fn anyui_begin_transition(id: ControlId, kind: u32, duration_ms: u32) -> u32 {
    let st = state();
    let Some(control) = control::find_idx(&st.controls, id) else { return 0 };
    let (w, h) = {
        let b = st.controls[control].base();
        (b.w, b.h)
    };
    let (x, y) = control::abs_position(&st.controls, id);
    let mut root = control;
    while st.controls[root].parent_id() != 0 {
        let Some(parent) = control::find_idx(&st.controls, st.controls[root].parent_id()) else {
            return 0;
        };
        root = parent;
    }
    let root = st.controls[root].id();
    let Some(i) = st.windows.iter().position(|w| *w == root) else { return 0 };
    if kind != transition::FADE {
        window_fit::to_start(st, i);
    }
    // A scrolled page moves as a whole, up to the scroll bars.
    let area = window_fit::shown(st, i).unwrap_or((x, y, w, h));
    let win = &mut st.comp_windows[i];
    win.transition = None;
    // The first frame is complete once nothing asks for a full repaint.
    if !motion::enabled() || win.clip.is_some() || win.dirty && win.dirty_rect.is_none() {
        return 0;
    }
    win.transition = event_loop::damage::scale_and_clamp_rect(area, win.width, win.height)
        .and_then(|area| {
            transition::Transition::capture(&win.back_buffer, win.width, area, kind, duration_ms)
        });
    win.transition.is_some() as u32
}

/// Create a top-level window at position (x, y). Returns a ControlId (0 on failure).
/// x/y: pixel coordinates, or -1 for compositor auto-placement (CW_USEDEFAULT).
/// flags: window flags (borderless, shadow, etc.) — 0 for default decorated window.
#[no_mangle]
pub extern "C" fn anyui_create_window(
    title: *const u8,
    title_len: u32,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    flags: u32,
) -> ControlId {
    let st = state();
    let id = st.next_id;
    st.next_id += 1;

    // Copy title
    let mut len = (title_len as usize).min(256);
    let mut title_buf = [0u8; 256];
    if !title.is_null() && len > 0 {
        unsafe {
            core::ptr::copy_nonoverlapping(title, title_buf.as_mut_ptr(), len);
        }
        if let Err(e) = core::str::from_utf8(&title_buf[..len]) {
            len = e.valid_up_to();
        }
    }

    // Ensure we have the latest scale factor from the shared page before
    // computing physical dimensions (the event loop hasn't started yet on
    // the first window creation).
    crate::theme::refresh_scale_cache();

    let wanted = (w, h);
    let (mut x, mut y, mut w, mut h) = (x, y, w, h);
    if window_fit::applies(flags) {
        (w, h) = window_fit::size(wanted, flags);
        if (w, h) != wanted {
            (x, y) = window_fit::place((x, y), (w, h));
        }
    } else if x >= 0 && y >= 0 && window_fit::too_large(wanted, flags) {
        // The compositor fits windows that leave the place to it.
        (x, y) = (-1, -1);
    }

    // All coordinates from the app are LOGICAL pixels. Scale to physical.
    // x/y == -1 is the auto-placement sentinel (CW_USEDEFAULT = 0xFFFF) —
    // pass it through unscaled so the compositor detects it correctly.
    let phys_x = if x == -1 {
        -1
    } else {
        crate::theme::scale_i32(x)
    };
    let phys_y = if y == -1 {
        -1
    } else {
        crate::theme::scale_i32(y)
    };
    let phys_w = crate::theme::scale(w);
    let phys_h = crate::theme::scale(h);

    // Create compositor window via DLL — physical pixel dimensions.
    // Set WIN_FLAG_DPI_AWARE (0x200) so the compositor knows this window
    // renders at physical resolution and does not need content upscaling.
    let dpi_flags = flags | 0x200;
    let (window_id, shm_id, surface) = match compositor::create_window(
        st.channel_id,
        st.sub_id,
        phys_x,
        phys_y,
        phys_w,
        phys_h,
        dpi_flags,
    ) {
        Some(result) => result,
        None => return 0,
    };

    // Set title
    compositor::set_title(st.channel_id, window_id, &title_buf[..len]);

    // The Window control keeps logical dimensions (w, h) — the control tree
    // always works in logical coordinates.
    let ctrl = controls::create_control(ControlKind::Window, id, 0, 0, 0, w, h, &title_buf[..len]);
    st.controls.push(ctrl);
    st.windows.push(id);
    let pixel_count = (phys_w as usize)
        .saturating_mul(phys_h as usize)
        .min(16384 * 16384);
    // Resolve the spawn-time frame position. -1 sentinels mean the
    // compositor auto-placed the window; ask it where. The compositor
    // returns *content-area* coords (physical pixels including title
    // bar offset), which is exactly what `Window::get_position()` has
    // historically exposed via this same call from popup-positioning
    // call sites — keep the convention identical so existing callers
    // continue to work unchanged.
    let (initial_frame_x, initial_frame_y) =
        compositor::get_window_position(st.channel_id, st.sub_id, window_id);
    st.comp_windows.push(CompWindow {
        clip: None,
        transition: None,
        title_bar: title_bar::TitleBar::default(),
        flags,
        wanted,
        frame: None,
        window_id,
        shm_id,
        surface,
        width: phys_w,
        height: phys_h,
        logical_width: w,
        logical_height: h,
        frame_presented: false,
        present_pending: false,
        pending_present_rect: None,
        last_present_ms: 0,
        dirty: true,
        dirty_rect: None,
        back_buffer: alloc::vec![0u32; pixel_count],
        saved_logical_size_fs: None,
        origin: Origin::Content(initial_frame_x, initial_frame_y),
    });
    if (w, h) != wanted {
        window_fit::arrange(st, st.windows.len() - 1, (w, h), wanted);
    }
    id
}

/// Programmatically resize a window (SHM buffer, back buffer, control size).
/// Used by the dock (and similar borderless windows) to react to resolution changes.
///
/// `new_w`/`new_h` are **logical** pixels (what the app sees). The SHM surface
/// and back-buffer are allocated at the corresponding physical dimensions.
#[no_mangle]
pub extern "C" fn anyui_resize_window(win_id: ControlId, new_w: u32, new_h: u32) {
    let st = state();
    let wanted = (new_w, new_h);
    let (mut new_w, mut new_h) = wanted;
    let window = st.windows.iter().position(|&w| w == win_id);
    if let Some(cw) = window.map(|wi| &mut st.comp_windows[wi]) {
        cw.wanted = wanted;
        if window_fit::applies(cw.flags) {
            (new_w, new_h) = window_fit::size(wanted, cw.flags);
        }
    }
    // Convert logical → physical for the compositor surface.
    let phys_w = crate::theme::scale(new_w);
    let phys_h = crate::theme::scale(new_h);
    if let Some(wi) = st.windows.iter().position(|&w| w == win_id) {
        let cw = &mut st.comp_windows[wi];
        let same = cw.logical_width == new_w && cw.logical_height == new_h;
        if same && cw.frame.is_none() && (new_w, new_h) == wanted {
            return;
        }
        if !cw.replace_surface(st.channel_id, (phys_w, phys_h), (new_w, new_h)) {
            return;
        }
        window_fit::arrange(st, wi, (new_w, new_h), wanted);
        mark_needs_layout();
        return;
    }
    // Control tree uses logical dimensions.
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == win_id) {
        ctrl.set_size(new_w, new_h);
    }
    mark_needs_layout();
}

/// Mark a window as fullscreen-capable.
/// auto_enter: bit 0 enters fullscreen immediately, bit 1 keeps Escape for the window.
#[no_mangle]
pub extern "C" fn anyui_set_fullscreen_capable(win_id: ControlId, auto_enter: u32) {
    let st = state();
    if let Some(wi) = st.windows.iter().position(|&w| w == win_id) {
        let comp_win_id = st.comp_windows[wi].window_id;
        compositor::set_fullscreen_capable(st.channel_id, comp_win_id, auto_enter);
    }
}

/// Ask the compositor to restore this window's saved bounds.
#[no_mangle]
pub extern "C" fn anyui_exit_fullscreen(win_id: ControlId) {
    let st = state();
    if let Some(wi) = st.windows.iter().position(|&w| w == win_id) {
        compositor::exit_fullscreen(st.channel_id, st.comp_windows[wi].window_id);
    }
}

/// Get fullscreen info from the last EVT_FULLSCREEN_ENTER event.
/// Returns: out[0] = width, out[1] = height, out[2] = stride, out[3] = fb_ptr.
/// Returns 1 if in fullscreen, 0 if not.
#[no_mangle]
pub extern "C" fn anyui_get_fullscreen_info(out: *mut u32) -> u32 {
    let info = FULLSCREEN_INFO.load(core::sync::atomic::Ordering::Relaxed);
    if info == 0 {
        return 0;
    }
    let packed_size = info as u32;
    let stride = (info >> 32) as u32;
    let fb_ptr = FULLSCREEN_FB_PTR.load(core::sync::atomic::Ordering::Relaxed);
    if !out.is_null() {
        unsafe {
            *out = packed_size >> 16; // width
            *out.add(1) = packed_size & 0xFFFF; // height
            *out.add(2) = stride;
            *out.add(3) = fb_ptr;
        }
    }
    1
}

/// Hide or show the mouse cursor for a window.
/// visible=0 hides the cursor, visible=1 shows it.
/// Uses cursor shape 0xFF (hidden) via CMD_SET_CURSOR.
#[no_mangle]
pub extern "C" fn anyui_set_cursor_visible(win_id: ControlId, visible: u32) {
    let st = state();
    if let Some(wi) = st.windows.iter().position(|&w| w == win_id) {
        let comp_win_id = st.comp_windows[wi].window_id;
        // A software cursor keeps absolute input. Hidden requests pointer lock.
        let shape = match visible { 0 => 0xFF, 2 => 0xFE, _ => 0 };
        let cmd: [u32; 5] = [0x1018, comp_win_id, shape, 0, 0];
        crate::syscall::evt_chan_emit(st.channel_id, &cmd);
        // A custom canvas reports the standard arrow on mouse motion.
        // Preserve the override while that same client area is hovered.
        st.current_cursor = if shape == 0xFE { 0 } else { shape };
    }
}

/// Flush a region of the display after direct framebuffer writes.
///
/// When a fullscreen app has been granted direct framebuffer access (fb_ptr != 0
/// in the FULLSCREEN_ENTER event), it writes pixels directly to GPU VRAM. The GPU
/// display controller (SVGA) requires an explicit update command to refresh the
/// changed region on screen. This function sends CMD_FLUSH_DISPLAY to the compositor,
/// which issues the GPU update command.
///
/// # Parameters
/// - `x`, `y`: Top-left corner of the dirty region (in pixels).
/// - `w`, `h`: Width and height of the dirty region (in pixels).
///
/// Pass (0, 0, screen_width, screen_height) to flush the entire screen.
/// Has no effect if the app does not have direct framebuffer access.
#[no_mangle]
pub extern "C" fn anyui_flush_display(x: u32, y: u32, w: u32, h: u32) {
    let st = state();
    let cmd: [u32; 5] = [0x1033, x, y, w, h];
    crate::syscall::evt_chan_emit(st.channel_id, &cmd);
}

/// Minimize a window (move off-screen, compositor saves bounds for later restore).
#[no_mangle]
pub extern "C" fn anyui_minimize_window(win_id: ControlId) {
    let st = state();
    if let Some(wi) = st.windows.iter().position(|&w| w == win_id) {
        let comp_win_id = st.comp_windows[wi].window_id;
        compositor::minimize_window(st.channel_id, comp_win_id);
    }
}

/// Physical origin of the window's content, independent of how it was positioned.
#[no_mangle]
pub extern "C" fn anyui_window_content_position(id: ControlId, x: *mut i32, y: *mut i32) {
    let st = state();
    let Some(i) = st.windows.iter().position(|&w| w == id) else { return };
    let win = &st.comp_windows[i];
    let title = crate::theme::scale(window_fit::title_height(win.flags));
    let (left, top) = win.origin.content(title as i32);
    unsafe {
        if !x.is_null() { *x = left; }
        if !y.is_null() { *y = top; }
    }
}

/// Move a window to a new screen position.
#[no_mangle]
pub extern "C" fn anyui_move_window(win_id: ControlId, x: i32, y: i32) {
    let st = state();
    if let Some(wi) = st.windows.iter().position(|&w| w == win_id) {
        let comp_win_id = st.comp_windows[wi].window_id;
        // Convert logical position to physical screen coordinates.
        let phys_x = crate::theme::scale_i32(x);
        let phys_y = crate::theme::scale_i32(y);
        compositor::move_window(st.channel_id, comp_win_id, phys_x, phys_y);
        // CMD_MOVE_WINDOW does not echo EVT_WINDOW_MOVED. Keep the physical
        // frame origin current for clients translating captured pointer input.
        st.comp_windows[wi].origin = Origin::Frame(phys_x, phys_y);
    }
}

#[no_mangle]
pub extern "C" fn anyui_destroy_window(win_id: ControlId) {
    // Clear modal relationship before destroying
    anyui_clear_modal(win_id);

    event_loop::destroy_window(win_id);
}

/// Mark a window as a modal child of another window.
/// The modal window will block input to the owner and stay on top.
#[no_mangle]
pub extern "C" fn anyui_set_modal(modal_id: ControlId, owner_id: ControlId) {
    let st = state();
    // The owner can also be named by a control in it.
    let owner_id = crate::event_loop::tree::find_top_window(&st.controls, owner_id).unwrap_or(owner_id);

    let modal_win_idx = st.windows.iter().position(|&w| w == modal_id);
    let owner_win_idx = st.windows.iter().position(|&w| w == owner_id);

    if let (Some(mi), Some(oi)) = (modal_win_idx, owner_win_idx) {
        let modal_comp_wid = st.comp_windows[mi].window_id;
        let owner_comp_wid = st.comp_windows[oi].window_id;

        // Tell compositor about the modal relationship
        compositor::set_modal_owner(st.channel_id, modal_comp_wid, owner_comp_wid);

        // A shortcut can open the modal before its modifier key-up reaches
        // the owner. Blocked owners discard input, including that release.
        st.tracked_modifiers = 0;
        // A dialog can move to another owner, it still counts once.
        st.modal_stack.retain(|e| e.modal_win_id != modal_id);
        st.modal_stack.push(modal::ModalEntry {
            modal_win_id: modal_id,
            owner_win_id: owner_id,
            overlay_id: 0, // separate-window modal, no in-window overlay
        });
    }
}

/// Let modal windows block their owner only, not every window of the program.
/// For programs that decide themselves which windows take input.
#[no_mangle]
pub extern "C" fn anyui_block_owners_only(on: u32) {
    state().owners_only = on != 0;
}

/// Fill the work area as with the green button, or return to the size before.
/// The callbacks for maximizing and resizing follow when it has happened.
#[no_mangle]
pub extern "C" fn anyui_set_maximized(id: ControlId, on: u32) {
    let st = state();
    if let Some(index) = st.windows.iter().position(|&w| w == id) {
        compositor::set_maximized(st.channel_id, st.comp_windows[index].window_id, on != 0);
    }
}

/// Keep a window directly above another window of this program and open it
/// over its middle. Both windows stay usable. Call it before the first frame.
#[no_mangle]
pub extern "C" fn anyui_keep_above(id: ControlId, owner_id: ControlId) {
    let st = state();
    let native = |id| {
        let index = st.windows.iter().position(|&w| w == id)?;
        Some((index, st.comp_windows[index].window_id))
    };
    if let (Some((index, window)), Some((_, owner))) = (native(id), native(owner_id)) {
        compositor::keep_above(st.channel_id, window, owner);
        let (x, y) = compositor::get_window_position(st.channel_id, st.sub_id, window);
        st.comp_windows[index].origin = Origin::Content(x, y);
    }
}

/// Clear the modal relationship for a window.
/// Called automatically by anyui_destroy_window.
#[no_mangle]
pub extern "C" fn anyui_clear_modal(modal_id: ControlId) {
    let st = state();

    // Find and remove from modal stack
    if let Some(pos) = st
        .modal_stack
        .iter()
        .position(|e| e.modal_win_id == modal_id)
    {
        st.modal_stack.remove(pos);

        // Tell compositor to clear the relationship
        if let Some(idx) = st.windows.iter().position(|&w| w == modal_id) {
            let modal_comp_wid = st.comp_windows[idx].window_id;
            compositor::set_modal_owner(st.channel_id, modal_comp_wid, 0);
        }
    }
}

pub(crate) fn collect_descendants(st: &AnyuiState, id: ControlId, out: &mut Vec<ControlId>) {
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) {
        let children: Vec<ControlId> = ctrl.children().to_vec();
        for &child in &children {
            out.push(child);
            collect_descendants(st, child, out);
        }
    }
}

/// Enable or disable blur-behind on a window.
/// radius=0 disables, radius>0 enables with given kernel radius.
#[no_mangle]
pub extern "C" fn anyui_set_blur_behind(id: ControlId, radius: u32) {
    let st = state();
    if let Some(idx) = st.windows.iter().position(|&w| w == id) {
        compositor::set_blur_behind(st.channel_id, st.comp_windows[idx].window_id, radius);
    }
}

/// Request a glass material for a local rounded rectangle. Compositors
/// without the feature ignore this command and retain the existing blur.
#[no_mangle]
pub extern "C" fn anyui_set_glass(id: ControlId, xy: u32, wh: u32) {
    let st = state();
    if let Some(idx) = st.windows.iter().position(|&w| w == id) {
        let cmd = [0x103B, st.comp_windows[idx].window_id, syscall::get_tid(), xy, wh];
        syscall::evt_chan_emit(st.channel_id, &cmd);
    }
}

/// Set the title of a window after creation.
#[no_mangle]
pub extern "C" fn anyui_set_title(id: ControlId, title: *const u8, title_len: u32) {
    let st = state();
    if let Some(idx) = st.windows.iter().position(|&w| w == id) {
        let text = if !title.is_null() && title_len > 0 {
            unsafe { core::slice::from_raw_parts(title, title_len as usize) }
        } else {
            &[]
        };
        compositor::set_title(st.channel_id, st.comp_windows[idx].window_id, text);
        // Also update the control's text
        if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
            ctrl.set_text(text);
        }
    }
}

/// Return the compositor event channel ID for direct IPC commands.
#[no_mangle]
pub extern "C" fn anyui_get_compositor_channel() -> u32 {
    state().channel_id
}

/// Register a callback for EVT_WINDOW_OPENED (0x0060).
/// Callback receives (app_tid, 0x0060, userdata).
#[no_mangle]
pub extern "C" fn anyui_on_window_opened(cb: Callback, userdata: u64) {
    state().on_window_opened = Some((cb, userdata));
}

/// Register a callback for EVT_WINDOW_CLOSED (0x0061).
/// Callback receives (app_tid, 0x0061, userdata).
#[no_mangle]
pub extern "C" fn anyui_on_window_closed(cb: Callback, userdata: u64) {
    state().on_window_closed = Some((cb, userdata));
}

/// Register a callback for the window list response.
/// Callback receives (count, 0x0065, userdata) when the list is complete.
/// Use `anyui_get_window_list_buffer()` to read the collected TIDs.
#[no_mangle]
pub extern "C" fn anyui_on_window_list(cb: Callback, userdata: u64) {
    state().on_window_list = Some((cb, userdata));
}

/// Send CMD_LIST_WINDOW_TIDS to the compositor.
/// The response arrives asynchronously via the on_window_list callback.
#[no_mangle]
pub extern "C" fn anyui_request_window_list() {
    let st = state();
    let channel_id = st.channel_id;
    if channel_id == 0 {
        return;
    }
    st.window_list_buffer.clear();
    let my_tid = syscall::get_tid();
    let cmd: [u32; 5] = [0x1034, my_tid, 0, 0, 0]; // CMD_LIST_WINDOW_TIDS
    syscall::evt_chan_emit(channel_id, &cmd);
}

/// Get a pointer to the window list buffer and its length.
/// Valid only inside the on_window_list callback. Returns (ptr, count).
#[no_mangle]
pub extern "C" fn anyui_get_window_list_buffer(out_count: *mut u32) -> *const u32 {
    let st = state();
    if !out_count.is_null() {
        unsafe {
            *out_count = st.window_list_buffer.len() as u32;
        }
    }
    st.window_list_buffer.as_ptr()
}

/// Send CMD_FOCUS_BY_TID to the compositor to bring a window to the front.
#[no_mangle]
pub extern "C" fn anyui_focus_by_tid(tid: u32) {
    let channel_id = state().channel_id;
    if channel_id == 0 {
        return;
    }
    let cmd: [u32; 5] = [0x100A, tid, 0, 0, 0]; // CMD_FOCUS_BY_TID
    syscall::evt_chan_emit(channel_id, &cmd);
}
