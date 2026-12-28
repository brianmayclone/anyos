//! Message boxes and the dialogs for files and folders.

use crate::{
    anyui_create_window, anyui_imageview_set_pixels, anyui_on_click, anyui_on_event,
    anyui_set_color, anyui_set_focus, anyui_set_font_size, anyui_set_margin, anyui_set_modal,
    anyui_set_padding, compositor, control, dialogs, draw, event_loop, syscall, theme,
};
use crate::control::{ControlId, ControlKind};
use crate::state::state;

static mut MSGBOX_ACTIVE: ControlId = 0;

pub(crate) fn dismiss_message_box(id: ControlId) -> bool {
    unsafe {
        if id == 0 || id != MSGBOX_ACTIVE {
            return false;
        }
        MSGBOX_ACTIVE = 0;
    }
    true
}

extern "C" fn msgbox_ok_clicked(_id: u32, _event_type: u32, userdata: u64) {
    dismiss_message_box(userdata as ControlId);
}

/// Compute logical (x, y) that centers a dialog of size (dlg_w, dlg_h)
/// on the screen position of `owner_win_id`.
pub(crate) fn center_on_owner(owner_win_id: ControlId, dlg_w: u32, dlg_h: u32) -> (i32, i32) {
    let st = state();
    if let Some(idx) = st.windows.iter().position(|&w| w == owner_win_id) {
        let cw = &st.comp_windows[idx];
        let (owner_px, owner_py) =
            compositor::get_window_position(st.channel_id, st.sub_id, cw.window_id);
        let owner_pw = cw.width as i32;
        let owner_ph = cw.height as i32;
        let center = (
            theme::unscale(owner_px + owner_pw / 2),
            theme::unscale(owner_py + owner_ph / 2),
        );
        let area = crate::screens::work_area_at(center.0, center.1);
        dialogs::layout::position(area, center, (dlg_w, dlg_h))
    } else {
        let area = dialogs::work_area();
        let center = ((area.0 + area.2 / 2) as i32, (area.1 + area.3 / 2) as i32);
        dialogs::layout::position(area, center, (dlg_w, dlg_h))
    }
}

/// Show a modal message box. Blocks until the user dismisses it.
///
/// `msg_type`: 0 = alert (red), 1 = info (blue), 2 = warning (yellow).
/// `text/text_len`: the message string.
/// `btn_text/btn_text_len`: button label (e.g. "OK").
#[no_mangle]
pub extern "C" fn anyui_message_box(
    msg_type: u32,
    text: *const u8,
    text_len: u32,
    btn_text: *const u8,
    btn_text_len: u32,
) {
    let st = state();
    // A program may report an error before its first window. The message then
    // stands alone in the middle of the screen.
    let owner_win_id = st.windows.last().copied().unwrap_or(0);
    let previous_focus = st.focused;

    let text_slice = if !text.is_null() && text_len > 0 {
        unsafe { core::slice::from_raw_parts(text, text_len as usize) }
    } else {
        b"Message"
    };
    let btn_slice = if !btn_text.is_null() && btn_text_len > 0 {
        unsafe { core::slice::from_raw_parts(btn_text, btn_text_len as usize) }
    } else {
        b"OK"
    };

    use control::DockStyle;
    use dialogs::child;

    let tc = theme::colors();
    let (symbol, tint, title): (&str, u32, &[u8]) = match msg_type {
        0 => ("alert-circle", tc.destructive, dialogs::tr("Alert")),
        1 => ("info-circle", tc.accent, dialogs::tr("Information")),
        _ => ("alert-triangle", tc.warning, dialogs::tr("Warning")),
    };
    // Both window creation and control layout accept logical coordinates.
    // Font measurement returns physical pixels, so convert only at that boundary.
    let (max_w, max_h) = dialogs::layout::available(dialogs::work_area());
    let fs = draw::scale_font(14);
    let measure = |s: &str| draw::text_size_at(s.as_bytes(), fs).0;
    let message = alloc::string::String::from_utf8_lossy(text_slice);
    let longest = message.lines().map(measure).max().unwrap_or(0);
    let btn_tw = draw::text_size_at(btn_slice, draw::scale_font(13)).0;
    let btn_w = (theme::unscale_u32(btn_tw) + 32)
        .max(94)
        .min(max_w.saturating_sub(32));
    let dlg_w = (theme::unscale_u32(longest) + 104)
        .max(360)
        .min(500)
        .max(btn_w + 32)
        .min(max_w);
    let wrap_w = theme::scale(dlg_w.saturating_sub(104));
    let wrapped = dialogs::layout::wrap(&message, wrap_w, measure);
    let lines = wrapped.iter().filter(|&&b| b == b'\n').count() as u32 + 1;
    let text_h = lines * 16 + 6;
    let dlg_h = (text_h.max(36) + 98).min(max_h);
    let (x, y) = center_on_owner(owner_win_id, dlg_w, dlg_h);
    let win = anyui_create_window(
        title.as_ptr(),
        title.len() as u32,
        x,
        y,
        dlg_w,
        dlg_h,
        0x02 | 0x10 | 0x20,
    );
    if win == 0 {
        return;
    }
    anyui_set_modal(win, owner_win_id);

    let footer = child(win, ControlKind::View, DockStyle::Bottom, 58, &[]);
    anyui_set_color(footer, tc.toolbar_bg);
    anyui_set_padding(footer, 16, 12, 16, 14);
    let btn = child(
        footer,
        ControlKind::Button,
        DockStyle::Right,
        btn_w,
        btn_slice,
    );
    anyui_set_color(btn, tc.accent);
    anyui_on_click(btn, msgbox_ok_clicked, win as u64);
    anyui_on_event(win, control::EVENT_CLOSE, msgbox_ok_clicked, win as u64);

    let body = child(win, ControlKind::View, DockStyle::Fill, 0, &[]);
    anyui_set_padding(body, 20, 20, 20, 20);
    let pixels = dialogs::symbol(symbol, tint, 36);
    if !pixels.is_empty() {
        let icon = child(body, ControlKind::ImageView, DockStyle::Left, 36, &[]);
        let size = theme::scale(36);
        anyui_imageview_set_pixels(icon, pixels.as_ptr(), size, size);
        anyui_set_margin(icon, 0, 0, 14, dlg_h.saturating_sub(134) as i32);
    }
    let scroll = child(body, ControlKind::ScrollView, DockStyle::Fill, 0, &[]);
    anyui_set_padding(scroll, 0, 0, 14, 0);
    let msg = child(scroll, ControlKind::Label, DockStyle::Top, text_h, &wrapped);
    anyui_set_font_size(msg, 14);
    if text_h < 36 {
        anyui_set_margin(msg, 0, ((36 - text_h) / 2) as i32, 0, 0);
    }
    anyui_set_focus(btn);

    let previous = unsafe { core::ptr::replace(core::ptr::addr_of_mut!(MSGBOX_ACTIVE), win) };
    while unsafe { MSGBOX_ACTIVE == win } {
        let t0 = syscall::uptime_ms();
        if event_loop::run_once() == 0 {
            break;
        }
        let elapsed = syscall::uptime_ms().wrapping_sub(t0);
        if elapsed < 16 {
            syscall::sleep(16 - elapsed);
        }
    }
    unsafe {
        MSGBOX_ACTIVE = previous;
    }
    dialogs::close(win, previous_focus);
}

#[no_mangle]
pub extern "C" fn anyui_open_folder(result_buf: *mut u8, buf_len: u32) -> u32 {
    dialogs::open_folder(result_buf, buf_len)
}

#[no_mangle]
pub extern "C" fn anyui_open_file(result_buf: *mut u8, buf_len: u32) -> u32 {
    dialogs::open_file(result_buf, buf_len)
}

#[no_mangle]
pub extern "C" fn anyui_save_file(
    result_buf: *mut u8,
    buf_len: u32,
    default_name: *const u8,
    name_len: u32,
) -> u32 {
    let name = if !default_name.is_null() && name_len > 0 {
        unsafe { core::slice::from_raw_parts(default_name, name_len as usize) }
    } else {
        &[]
    };
    dialogs::save_file(result_buf, buf_len, name)
}

/// File dialog with the wishes of a program, see `dialogs/panel.rs`. Returns
/// the length of the answer, which is cut off if the buffer is too small.
#[no_mangle]
pub extern "C" fn anyui_file_panel(owner: ControlId, wishes: *const u8, len: u32, result: *mut u8, size: u32) -> u32 {
    if wishes.is_null() || result.is_null() || len > 1 << 18 {
        return 0;
    }
    let wishes = unsafe { core::slice::from_raw_parts(wishes, len as usize) };
    let Ok(wishes) = core::str::from_utf8(wishes) else { return 0 };
    let answer = dialogs::file_panel(owner, wishes);
    let n = answer.len().min(size as usize);
    unsafe { core::ptr::copy_nonoverlapping(answer.as_ptr(), result, n) };
    answer.len() as u32
}

#[no_mangle]
pub extern "C" fn anyui_file_panel_cancel() {
    dialogs::cancel()
}

/// Null default_name requests Open. A non-null default, even empty, requests Save.
#[no_mangle]
pub extern "C" fn anyui_file_with_title(
    result_buf: *mut u8,
    buf_len: u32,
    default_name: *const u8,
    name_len: u32,
    title: *const u8,
    title_len: u32,
) -> u32 {
    let name = (!default_name.is_null()).then(|| unsafe {
        core::slice::from_raw_parts(default_name, name_len as usize)
    });
    let title = if title.is_null() || title_len > 1024 {
        &[][..]
    } else {
        unsafe { core::slice::from_raw_parts(title, title_len as usize) }
    };
    dialogs::file_with_title(result_buf, buf_len, name, title)
}

#[no_mangle]
pub extern "C" fn anyui_create_folder(result_buf: *mut u8, buf_len: u32) -> u32 {
    dialogs::create_folder(result_buf, buf_len)
}
