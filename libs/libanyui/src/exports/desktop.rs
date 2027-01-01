//! What belongs to the whole desktop: screen, theme, scale, notifications,
//! status icons, menu bar, clipboard and the measure of text.

use crate::{compositor, draw, syscall, theme, tray};
use crate::control::Callback;
use crate::state::{AnyuiState, state};

/// Get screen dimensions. Returns (width, height) via out pointers.
#[no_mangle]
pub extern "C" fn anyui_screen_size(out_w: *mut u32, out_h: *mut u32) {
    crate::theme::refresh_scale_cache();
    let (w, h) = compositor::screen_size();
    // Return logical screen dimensions so apps work entirely in logical space.
    let lw = crate::theme::unscale_u32(w);
    let lh = crate::theme::unscale_u32(h);
    if !out_w.is_null() {
        unsafe {
            *out_w = lw;
        }
    }
    if !out_h.is_null() {
        unsafe {
            *out_h = lh;
        }
    }
}

/// Show a notification banner via the compositor.
///
/// `title_ptr`/`title_len`: notification title (UTF-8, max 64 bytes).
/// `msg_ptr`/`msg_len`: notification message (UTF-8, max 128 bytes).
/// `icon_ptr`: optional 16x16 ARGB pixel data (256 u32s), null for no icon.
/// `timeout_ms`: auto-dismiss timeout (0 = default 5s).
#[no_mangle]
pub extern "C" fn anyui_show_notification(
    title_ptr: *const u8,
    title_len: u32,
    msg_ptr: *const u8,
    msg_len: u32,
    icon_ptr: *const u32,
    timeout_ms: u32,
) {
    anyui_show_notification_numbered(title_ptr, title_len, msg_ptr, msg_len, icon_ptr, timeout_ms, 0);
}

/// The same. If the user clicks on it, the compositor channel carries
/// `EVT_NOTIFICATION_CLICK` with `number` (24 bits, not 0) and the sender.
#[no_mangle]
pub extern "C" fn anyui_show_notification_numbered(
    title_ptr: *const u8,
    title_len: u32,
    msg_ptr: *const u8,
    msg_len: u32,
    icon_ptr: *const u32,
    timeout_ms: u32,
    number: u32,
) {
    let st = state();
    let title = if !title_ptr.is_null() && title_len > 0 {
        unsafe { core::slice::from_raw_parts(title_ptr, title_len as usize) }
    } else {
        b""
    };
    let message = if !msg_ptr.is_null() && msg_len > 0 {
        unsafe { core::slice::from_raw_parts(msg_ptr, msg_len as usize) }
    } else {
        b""
    };
    compositor::show_notification(st.channel_id, title, message, icon_ptr, timeout_ms, number);
}

/// Set the system theme.
///
/// Updates the local fallback AND sends CMD_SET_THEME (0x100D) to the
/// compositor, which writes to the shared uisys DLIB page so all apps
/// pick up the new theme and persists the choice to `compositor.conf`.
#[no_mangle]
pub extern "C" fn anyui_set_theme(light: u32) {
    let val = light.min(1);
    theme::set_theme(val != 0);
    // Notify the compositor so it updates the shared page + persists.
    let channel_id = state().channel_id;
    if channel_id != 0 {
        let cmd: [u32; 5] = [0x100D, val, 0, 0, 0]; // CMD_SET_THEME
        syscall::evt_chan_emit(channel_id, &cmd);
    }
}

#[no_mangle]
pub extern "C" fn anyui_get_theme() -> u32 {
    theme::get_theme()
}

/// Return a pointer to the live theme palette.
///
/// Client code in the same address space can dereference this directly
/// instead of duplicating the color data.
#[no_mangle]
pub extern "C" fn anyui_get_theme_colors_ptr() -> *const theme::ThemeColors {
    theme::colors_ptr()
}

/// Apply accent style overrides to both dark and light palettes.
#[no_mangle]
pub extern "C" fn anyui_apply_accent_style(
    dark_accent: u32,
    dark_hover: u32,
    light_accent: u32,
    light_hover: u32,
) {
    theme::apply_accent_style(dark_accent, dark_hover, light_accent, light_hover);
}

/// Set the font smoothing mode system-wide.
///
/// Sends CMD_SET_FONT_SMOOTHING (0x1016) to the compositor, which writes
/// to the shared uisys DLIB page and persists the choice to `compositor.conf`.
/// mode: 0 = no smoothing, 1 = greyscale AA, 2 = subpixel LCD.
#[no_mangle]
pub extern "C" fn anyui_set_font_smoothing(mode: u32) {
    let val = mode.min(2);
    let channel_id = state().channel_id;
    if channel_id != 0 {
        let cmd: [u32; 5] = [0x1016, val, 0, 0, 0]; // CMD_SET_FONT_SMOOTHING
        syscall::evt_chan_emit(channel_id, &cmd);
    }
}

/// Get the current font smoothing mode from the shared uisys page.
///
/// Returns: 0 = no smoothing, 1 = greyscale AA, 2 = subpixel LCD.
#[no_mangle]
pub extern "C" fn anyui_get_font_smoothing() -> u32 {
    unsafe { core::ptr::read_volatile(0x0400_0010 as *const u32) }
}

/// Set the DPI scale factor system-wide (100–300 in 25% steps).
///
/// Sends CMD_SET_SCALE to the compositor, which writes to the shared page
/// and persists the setting.
#[no_mangle]
pub extern "C" fn anyui_set_scale_factor(percent: u32) {
    let clamped = percent.max(100).min(300);
    let rounded = ((clamped + 12) / 25) * 25;
    let channel_id = state().channel_id;
    if channel_id != 0 {
        let cmd: [u32; 5] = [0x1017, rounded, 0, 0, 0]; // CMD_SET_SCALE
        syscall::evt_chan_emit(channel_id, &cmd);
    }
}

/// Get the current DPI scale factor from the shared uisys page.
///
/// Returns: scale percentage (100 = 1x, 200 = 2x, etc.).
#[no_mangle]
pub extern "C" fn anyui_get_scale_factor() -> u32 {
    let v = unsafe { core::ptr::read_volatile(0x0400_0014 as *const u32) };
    if v >= 100 && v <= 300 {
        v
    } else {
        100
    }
}

#[no_mangle]
pub extern "C" fn anyui_clipboard_sequence() -> u32 {
    compositor::clipboard_sequence()
}

#[no_mangle]
pub extern "C" fn anyui_clipboard_set_uri_list(data: *const u8, len: u32) -> u32 {
    if data.is_null() || len == 0 || len as usize > compositor::CLIPBOARD_LIMIT {
        return 0;
    }
    let bytes = unsafe { core::slice::from_raw_parts(data, len as usize) };
    compositor::clipboard_set_uri_list(bytes);
    1
}

#[no_mangle]
pub extern "C" fn anyui_clipboard_get_uri_list(out: *mut u8, capacity: u32) -> u32 {
    if out.is_null() || (capacity as usize) < compositor::CLIPBOARD_LIMIT {
        return 0;
    }
    let Some(data) = compositor::clipboard_uri_list() else { return 0 };
    unsafe { core::ptr::copy_nonoverlapping(data.as_ptr(), out, data.len()) };
    data.len() as u32
}

/// Copy text to the system clipboard.
#[no_mangle]
pub extern "C" fn anyui_clipboard_set(data: *const u8, len: u32) {
    if !data.is_null() && len > 0 {
        let slice = unsafe { core::slice::from_raw_parts(data, len as usize) };
        compositor::clipboard_set(slice);
    }
}

/// Copy a text that clipboard histories must leave out, such as a password.
#[no_mangle]
pub extern "C" fn anyui_clipboard_set_secret(data: *const u8, len: u32) {
    if !data.is_null() && len > 0 {
        let slice = unsafe { core::slice::from_raw_parts(data, len as usize) };
        compositor::clipboard_set_secret(slice);
    }
}

/// Get text from the system clipboard. Returns number of bytes written.
/// Returns 0 if clipboard is empty.
#[no_mangle]
pub extern "C" fn anyui_clipboard_get(out: *mut u8, capacity: u32) -> u32 {
    anyui_clipboard_get_marked(out, capacity, core::ptr::null_mut())
}

/// Like `anyui_clipboard_get`. `secret` becomes 1 if the text must not be kept.
#[no_mangle]
pub extern "C" fn anyui_clipboard_get_marked(out: *mut u8, capacity: u32, secret: *mut u32) -> u32 {
    // Forward the caller's capacity. Fixed-size readers such as the history
    // should not fetch a full MiB for each poll of a small buffer.
    if out.is_null() || capacity == 0 {
        // Preserve the legacy length and secret-marker query.
        let Some((data, marked)) = compositor::clipboard_get_marked() else { return 0 };
        if !secret.is_null() {
            unsafe { *secret = marked as u32 };
        }
        return capacity.min(data.len() as u32);
    }
    let (n, format) = unsafe { compositor::read_into(out, capacity) };
    if n != 0 && !secret.is_null() {
        unsafe { *secret = (format == anyos_std::ui::clipboard::SECRET) as u32 };
    }
    n.min(capacity)
}

/// Register or update a 16×16 ARGB tray icon via the compositor.
#[no_mangle]
pub extern "C" fn anyui_add_status_icon(icon_id: u32, pixels: *const u32) {
    let st = state();
    compositor::add_status_icon(st.channel_id, icon_id, pixels);
}

/// Remove a tray icon from the compositor.
#[no_mangle]
pub extern "C" fn anyui_remove_status_icon(icon_id: u32) {
    let st = state();
    st.tray_callbacks.retain(|entry| entry.0 != icon_id);
    tray::removed(st, icon_id);
    compositor::remove_status_icon(st.channel_id, icon_id);
}

/// Register a callback for tray icon clicks.
/// Callback receives (icon_id, mouse_x, userdata).
#[no_mangle]
pub extern "C" fn anyui_on_tray_click(icon_id: u32, cb: Callback, userdata: u64) {
    let st = state();
    // Replace existing callback for this icon_id, or add new
    if let Some(entry) = st.tray_callbacks.iter_mut().find(|e| e.0 == icon_id) {
        entry.1 = cb;
        entry.2 = userdata;
    } else {
        st.tray_callbacks.push((icon_id, cb, userdata));
    }
}

/// Helper: find compositor window_id for a given control window_id.
fn comp_window_id_for(st: &AnyuiState, win_ctrl_id: u32) -> Option<u32> {
    st.windows
        .iter()
        .position(|&w| w == win_ctrl_id)
        .map(|i| st.comp_windows[i].window_id)
}

/// Set a window's menu bar from binary data (MenuBarBuilder output).
/// `win_id` is the control window ID (from anyui_create_window).
#[no_mangle]
pub extern "C" fn anyui_set_menu(win_id: u32, menu_data: *const u8, menu_len: u32) {
    let st = state();
    if let Some(comp_wid) = comp_window_id_for(st, win_id) {
        compositor::set_menu(st.channel_id, comp_wid, menu_data, menu_len);
    }
}

/// Update a menu item's flags (enable/disable/check).
#[no_mangle]
pub extern "C" fn anyui_update_menu_item(win_id: u32, item_id: u32, new_flags: u32) {
    let st = state();
    if let Some(comp_wid) = comp_window_id_for(st, win_id) {
        compositor::update_menu_item(st.channel_id, comp_wid, item_id, new_flags);
    }
}

/// Register a callback for menu item clicks on a window.
/// Callback receives (item_id, EVT_MENU_ITEM, userdata).
#[no_mangle]
pub extern "C" fn anyui_on_menu_item(win_id: u32, cb: Callback, userdata: u64) {
    let st = state();
    if let Some(entry) = st.menu_callbacks.iter_mut().find(|e| e.0 == win_id) {
        entry.1 = cb;
        entry.2 = userdata;
    } else {
        st.menu_callbacks.push((win_id, cb, userdata));
    }
}

/// Measure a text string and return packed (width << 32 | height).
#[no_mangle]
pub extern "C" fn anyui_measure_text(
    text_ptr: *const u8,
    text_len: u32,
    font_id: u16,
    font_size: u16,
) -> u64 {
    let text = unsafe { core::slice::from_raw_parts(text_ptr, text_len as usize) };
    let (w, h) = draw::measure_text_ex(text, font_id, font_size);
    ((w as u64) << 32) | (h as u64)
}
