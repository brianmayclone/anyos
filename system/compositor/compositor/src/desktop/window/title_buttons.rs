//! The buttons in a title bar beside the usual three: the shortcut key and
//! sending the window to another screen. Also how much of a title fits.

use crate::desktop::drawing::*;
use crate::desktop::theme::*;
use crate::desktop::window::title_bar_height;

/// Minimum padding (px) between traffic-light buttons / window edge and the title text (DPI-scaled).
#[inline(always)]
pub(crate) fn title_padding() -> i32 {
    crate::desktop::theme::scale_i32(8)
}

/// Right-edge of the last traffic-light button (DPI-scaled).
#[inline(always)]
pub(crate) fn title_buttons_right() -> i32 {
    crate::desktop::theme::scale_i32(8) + 2 * title_btn_spacing() as i32 + title_btn_size() as i32
}

/// X position of shortcut button left edge (after traffic light buttons, DPI-scaled).
#[inline(always)]
pub(crate) fn shortcut_btn_x() -> i32 {
    title_buttons_right() + crate::desktop::theme::scale_i32(6)
}

/// Width of the shortcut button in physical pixels (DPI-scaled).
#[inline(always)]
pub(crate) fn shortcut_btn_w() -> u32 {
    crate::desktop::theme::scale(32)
}

/// Height of the shortcut button in physical pixels (DPI-scaled).
#[inline(always)]
pub(crate) fn shortcut_btn_h() -> u32 {
    crate::desktop::theme::scale(16)
}

/// Y position of the shortcut button (vertically centered in title bar, DPI-scaled).
#[inline(always)]
pub(crate) fn shortcut_btn_y() -> i32 {
    (title_bar_height() as i32 - shortcut_btn_h() as i32) / 2
}

/// Right edge of shortcut button (used as left_bound for title text).
#[inline(always)]
pub(crate) fn shortcut_btn_right() -> i32 {
    shortcut_btn_x() + shortcut_btn_w() as i32
}

/// Width of one monitor-send button (DPI-scaled).
#[inline(always)]
pub(crate) fn monitor_btn_w() -> u32 {
    crate::desktop::theme::scale(28)
}

/// Height of one monitor-send button (DPI-scaled).
#[inline(always)]
pub(crate) fn monitor_btn_h() -> u32 {
    crate::desktop::theme::scale(16)
}

/// Vertical position of the monitor button strip inside the title bar.
#[inline(always)]
pub(crate) fn monitor_btn_y() -> i32 {
    (title_bar_height() as i32 - monitor_btn_h() as i32) / 2
}

/// Horizontal gap between adjacent monitor buttons.
#[inline(always)]
pub(crate) fn monitor_btn_gap() -> i32 {
    crate::desktop::theme::scale_i32(4)
}

/// Right-edge inset where the right-most monitor button ends.
#[inline(always)]
pub(crate) fn monitor_btn_right_inset() -> i32 {
    crate::desktop::theme::scale_i32(8)
}

/// Compute the X position of the monitor button at slot `slot` (0 =
/// rightmost), given the window's full width.
#[inline(always)]
pub(crate) fn monitor_btn_x_at(window_full_w: u32, slot: u32) -> i32 {
    let w = monitor_btn_w() as i32;
    let gap = monitor_btn_gap();
    window_full_w as i32 - monitor_btn_right_inset() - (slot as i32 + 1) * w - (slot as i32) * gap
}

/// Render one monitor-send button at the given X. The button shows a
/// stylised display icon plus the number of the target display.
pub(crate) fn render_monitor_btn(
    pixels: &mut [u32],
    stride: u32,
    full_h: u32,
    btn_x: i32,
    target_id: u8,
    focused: bool,
) {
    let y = monitor_btn_y();
    let w = monitor_btn_w();
    let h = monitor_btn_h();
    let bg = if focused {
        if crate::desktop::theme::is_light() {
            0x30000000
        } else {
            0x30FFFFFF
        }
    } else {
        if crate::desktop::theme::is_light() {
            0x18000000
        } else {
            0x18FFFFFF
        }
    };
    let r = crate::desktop::theme::scale(4);
    fill_rounded_rect(pixels, stride, full_h, btn_x, y, w, h, r, bg);

    // Tiny monitor glyph: 8x6 rounded rect on the left, base bar
    // beneath. Drawn directly because anyui icon assets aren't
    // available from inside the compositor's title-bar fast path.
    let glyph_w = crate::desktop::theme::scale(10) as i32;
    let glyph_h = crate::desktop::theme::scale(6) as i32;
    let glyph_x = btn_x + crate::desktop::theme::scale_i32(4);
    let glyph_y = y + (h as i32 - glyph_h - crate::desktop::theme::scale_i32(2)) / 2;
    let stroke = color_titlebar_text();
    // Top + bottom of monitor frame.
    fill_rect(
        pixels,
        stride,
        full_h,
        glyph_x,
        glyph_y,
        glyph_w as u32,
        1,
        stroke,
    );
    fill_rect(
        pixels,
        stride,
        full_h,
        glyph_x,
        glyph_y + glyph_h - 1,
        glyph_w as u32,
        1,
        stroke,
    );
    // Left + right side.
    fill_rect(
        pixels,
        stride,
        full_h,
        glyph_x,
        glyph_y,
        1,
        glyph_h as u32,
        stroke,
    );
    fill_rect(
        pixels,
        stride,
        full_h,
        glyph_x + glyph_w - 1,
        glyph_y,
        1,
        glyph_h as u32,
        stroke,
    );
    // Stand pixel.
    fill_rect(
        pixels,
        stride,
        full_h,
        glyph_x + glyph_w / 2 - 1,
        glyph_y + glyph_h,
        2,
        1,
        stroke,
    );

    // The number the settings show, from 1
    let mut buf = [0u8; 2];
    let label = if target_id < 9 {
        buf[0] = b'1' + target_id;
        core::str::from_utf8(&buf[..1]).unwrap_or("")
    } else {
        // Higher ones fall back to a generic glyph — we still have unique
        // ids so callers can disambiguate by hit-test slot.
        buf[0] = b'+';
        core::str::from_utf8(&buf[..1]).unwrap_or("")
    };
    let fs = crate::desktop::theme::scale_font(10);
    let (tw, th) = anyos_std::ui::window::font_measure(FONT_ID, fs, label);
    let tx = btn_x + (w as i32) - tw as i32 - crate::desktop::theme::scale_i32(4);
    let ty = y + (h as i32 - th as i32) / 2;
    anyos_std::ui::window::font_render_buf(
        FONT_ID, fs, pixels, stride, full_h, tx, ty, stroke, label,
    );
}

/// Render the shortcut button ("F1".."F12") into a pixel buffer at the title bar.
pub(crate) fn render_shortcut_btn(pixels: &mut [u32], stride: u32, full_h: u32, slot: u8, focused: bool) {
    if slot == 0 {
        return;
    }
    let x = shortcut_btn_x();
    let y = shortcut_btn_y();
    let w = shortcut_btn_w();
    let h = shortcut_btn_h();
    // Background: subtle rounded rect
    let bg = if focused {
        if crate::desktop::theme::is_light() {
            0x30000000
        } else {
            0x30FFFFFF
        }
    } else {
        if crate::desktop::theme::is_light() {
            0x18000000
        } else {
            0x18FFFFFF
        }
    };
    let r = crate::desktop::theme::scale(4);
    fill_rounded_rect(pixels, stride, full_h, x, y, w, h, r, bg);
    // Label text
    let mut label_buf = [0u8; 4];
    let label = match slot {
        1..=9 => {
            label_buf[0] = b'F';
            label_buf[1] = b'0' + slot;
            core::str::from_utf8(&label_buf[..2]).unwrap_or("")
        }
        10 => {
            label_buf[0] = b'F';
            label_buf[1] = b'1';
            label_buf[2] = b'0';
            core::str::from_utf8(&label_buf[..3]).unwrap_or("")
        }
        11 => {
            label_buf[0] = b'F';
            label_buf[1] = b'1';
            label_buf[2] = b'1';
            core::str::from_utf8(&label_buf[..3]).unwrap_or("")
        }
        12 => {
            label_buf[0] = b'F';
            label_buf[1] = b'1';
            label_buf[2] = b'2';
            core::str::from_utf8(&label_buf[..3]).unwrap_or("")
        }
        _ => return,
    };
    let fs = crate::desktop::theme::scale_font(10);
    let text_color = color_titlebar_text();
    let (tw, th) = anyos_std::ui::window::font_measure(FONT_ID, fs, label);
    let tx = x + (w as i32 - tw as i32) / 2;
    let ty = y + (h as i32 - th as i32) / 2;
    anyos_std::ui::window::font_render_buf(
        FONT_ID, fs, pixels, stride, full_h, tx, ty, text_color, label,
    );
}

/// Truncate a title string so that it fits within `max_width` pixels.
/// If the full title fits, returns it unchanged.
/// Otherwise appends "..." and shortens until it fits.
/// Returns the displayable slice length (byte offset, always on a char boundary).
pub(crate) fn title_display_len(title: &str, max_width: u32) -> usize {
    let fs = scaled_font_size();
    let (tw, _) = anyos_std::ui::window::font_measure(FONT_ID, fs, title);
    if tw <= max_width {
        return title.len();
    }
    // Measure ellipsis width once
    let (ew, _) = anyos_std::ui::window::font_measure(FONT_ID, fs, "...");
    if max_width <= ew {
        return 0;
    }
    let target = max_width - ew;
    crate::desktop::title_layout::fitting_prefix(title, |prefix| {
        anyos_std::ui::window::font_measure(FONT_ID, fs, prefix).0 <= target
    })
}
