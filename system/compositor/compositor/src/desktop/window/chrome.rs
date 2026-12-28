//! Paints a window: body, title bar, and the content of the program into it.

use alloc::vec::Vec;

use crate::compositor::{Rect, corners};
use crate::desktop::Desktop;
use crate::desktop::drawing::*;
use crate::desktop::theme::*;
use crate::desktop::window::{
    WIN_FLAG_NO_CLOSE, WIN_FLAG_NO_MAXIMIZE, WIN_FLAG_NO_MINIMIZE, title_bar_height,
};
use crate::desktop::window::title_buttons::{
    monitor_btn_x_at, render_monitor_btn, render_shortcut_btn, title_buttons_right,
    title_display_len, title_padding,
};

impl Desktop {
    /// Called when system theme changes — re-render all window chrome and menubar.
    pub fn on_theme_change(&mut self) {
        // IPC rebuilds the decorations synchronously, before the next
        // render-loop refresh. Use the same palette as client windows.
        crate::desktop::theme::refresh_theme_cache();
        self.draw_menubar();

        let win_ids: Vec<u32> = self
            .windows
            .iter()
            .filter(|w| !w.is_borderless())
            .map(|w| w.id)
            .collect();
        for id in win_ids {
            self.render_window(id);
        }

        self.compositor.damage_all();
    }

    /// Render a window's surface (decorations + content area).
    pub(crate) fn render_window(&mut self, window_id: u32) {
        let win_idx = match self.windows.iter().position(|w| w.id == window_id) {
            Some(i) => i,
            None => return,
        };

        let layer_id = self.windows[win_idx].layer_id;
        let cw = self.windows[win_idx].content_width;
        let borderless = self.windows[win_idx].is_borderless();
        let full_h = self.windows[win_idx].full_height();
        let radius = self.windows[win_idx].corner_radius();

        // Borderless IPC windows: no chrome — restore SHM content directly.
        if borderless && self.windows[win_idx].owner_tid != 0 {
            if !self.windows[win_idx].shm_ptr.is_null() {
                self.present_ipc_window(window_id, None);
            }
            return;
        }

        if let Some(pixels) = self.compositor.layer_pixels(layer_id) {
            let stride = cw;

            if borderless {
                for p in pixels.iter_mut() {
                    *p = 0x00000000;
                }
            } else {
                paint_window_body(pixels, stride, full_h, radius);
            }
        }
        if !borderless {
            self.render_titlebar(window_id);
        }

        self.compositor.mark_layer_dirty(layer_id);

        if self.windows[win_idx].owner_tid != 0 && !self.windows[win_idx].shm_ptr.is_null() {
            self.present_ipc_window(window_id, None);
        }
    }

    /// Lightweight title-bar-only repaint for focus/unfocus changes.
    pub(crate) fn render_titlebar(&mut self, window_id: u32) {
        let win_idx = match self.windows.iter().position(|w| w.id == window_id) {
            Some(i) => i,
            None => return,
        };

        let layer_id = self.windows[win_idx].layer_id;
        let cw = self.windows[win_idx].content_width;
        let focused = self.windows[win_idx].focused || self.popup_parent == Some(window_id);
        let full_h = self.windows[win_idx].full_height();
        let radius = self.windows[win_idx].corner_radius();
        let shortcut_slot = self.windows[win_idx].shortcut_slot;
        let other_outputs: alloc::vec::Vec<u8> = self.other_outputs_for_window(window_id);
        let left_bound = self.windows[win_idx].caption_start();
        let strip = self.windows[win_idx].command_strip(other_outputs.len());

        if self.windows[win_idx].is_borderless() {
            return;
        }

        if let Some(pixels) = self.compositor.layer_pixels(layer_id) {
            let stride = cw;
            let tb_h = title_bar_height();

            let (tb_top, tb_bot) = if focused {
                (
                    color_titlebar_focused_top(),
                    color_titlebar_focused_bottom(),
                )
            } else {
                (
                    color_titlebar_unfocused_top(),
                    color_titlebar_unfocused_bottom(),
                )
            };
            paint_title_gradient(pixels, stride, tb_h, tb_top, tb_bot, radius);

            let border_y = tb_h - 1;
            for x in 0..cw {
                let idx = (border_y * stride + x) as usize;
                if idx < pixels.len() {
                    pixels[idx] = color_window_border();
                }
            }

            // Traffic light buttons
            let now = anyos_std::sys::uptime();
            let btn_hidden = hidden_title_buttons(self.windows[win_idx].flags);
            let base_colors: [u32; 3] = if focused {
                [COLOR_CLOSE_BTN, COLOR_MIN_BTN, COLOR_MAX_BTN]
            } else {
                [
                    color_btn_unfocused(),
                    color_btn_unfocused(),
                    color_btn_unfocused(),
                ]
            };
            let btn_sz = title_btn_size();
            let btn_sp = title_btn_spacing();
            let btn_y_pos = title_btn_y();
            let btn_left = crate::desktop::theme::scale_i32(8);
            for (i, &base) in base_colors.iter().enumerate() {
                if btn_hidden[i] {
                    continue;
                }
                let aid = button_anim_id(window_id, i as u8);
                let key = Some((window_id, i as u8));
                let hovered = self.btn_hover == key;
                let pressed = hovered && self.btn_pressed == key;
                let settled = if hovered { 1000 } else { 0 };
                let amount = if pressed || !self.frame_budget.controls_enabled() {
                    settled
                } else {
                    self.btn_anims.value_or(aid, now, settled)
                } as u32;
                let color = if pressed {
                    button_press_color(i as u8)
                } else {
                    anyos_std::anim::color_blend(base, button_hover_color(i as u8), amount)
                };
                let left = btn_left + i as i32 * btn_sp as i32;
                fill_disc(pixels, stride, full_h, left, btn_y_pos as i32, btn_sz, color);
                if amount > 0 {
                    caption_mark(pixels, stride, left as u32, btn_y_pos, btn_sz, i, amount);
                }
            }

            // Shortcut button (F1..F12 badge)
            render_shortcut_btn(pixels, stride, full_h, shortcut_slot, focused);

            // Per-output "send to monitor" buttons on the right.
            for (slot, &target_id) in other_outputs.iter().enumerate() {
                let bx = monitor_btn_x_at(cw, slot as u32);
                render_monitor_btn(pixels, stride, full_h, bx, target_id, focused);
            }

            let win = &mut self.windows[win_idx];
            let gap = if win.commands.is_empty() && other_outputs.is_empty() {
                0
            } else {
                title_padding()
            };
            let mut title_str = &win.title[..win.title.floor_char_boundary(256)];
            for (slot, button) in win.commands.iter_mut().enumerate().skip(strip.first) {
                let target = Some((window_id, button.action.id));
                let hover = self.action_hover == target;
                button.paint(
                    pixels, stride, &strip, slot, focused, hover, self.action_press == target,
                );
                if hover && !button.action.hint().is_empty() {
                    title_str = button.action.hint();
                }
            }
            let max_title_w = (strip.left - gap - left_bound).max(0) as u32;

            let trunc_len = title_display_len(title_str, max_title_w);
            let mut display_buf = [0u8; 260];
            let display_str = if trunc_len < title_str.len() && trunc_len > 0 {
                let total = trunc_len + 3;
                display_buf[..trunc_len].copy_from_slice(&title_str.as_bytes()[..trunc_len]);
                display_buf[trunc_len..trunc_len + 3].copy_from_slice(b"...");
                core::str::from_utf8(&display_buf[..total]).unwrap_or(title_str)
            } else if trunc_len == 0 {
                ""
            } else {
                title_str
            };

            if !display_str.is_empty() {
                let fs = scaled_font_size();
                let (tw, _) = anyos_std::ui::window::font_measure(FONT_ID, fs, display_str);
                let tx = strip.caption_x(left_bound, cw as i32, tw as i32, gap);
                let ty = anyos_std::ui::window::font_caption_y(tb_h, FONT_ID, fs);
                anyos_std::ui::window::font_render_buf(
                    FONT_ID,
                    fs,
                    pixels,
                    stride,
                    full_h,
                    tx,
                    ty,
                    color_titlebar_text(),
                    display_str,
                );
            }
        }

        let win = &self.windows[win_idx];
        self.compositor.add_layer_damage(layer_id, Rect::new(win.x, win.y, cw, title_bar_height()));
    }
}

/// A newly allocated or resized surface can be visible before the client
/// supplies its first frame. Use the same silhouette for its placeholder.
fn paint_window_body(pixels: &mut [u32], width: u32, height: u32, radius: u32) {
    if width == 0 { return; }
    pixels.fill(color_window_bg());
    let border = color_window_border();
    for row in pixels.chunks_exact_mut(width as usize) {
        row[0] = border;
        row[width as usize - 1] = border;
    }
    if let Some(row) = pixels.chunks_exact_mut(width as usize).next_back() {
        row.fill(border);
    }
    corners::bottom(pixels, width, height, radius, Rect::new(0, 0, width, height));
}

// Pixel-centred, antialiased strokes in units of 1/100 of a pixel.
fn caption_mark(pixels: &mut [u32], stride: u32, left: u32, top: u32, size: u32, kind: usize, amount: u32) {
    let radius = size as i32 * 50;
    for y in 0..size {
        for x in 0..size {
            if left + x >= stride { break; }
            let dx = (x as i32 * 100 + 50 - radius).abs();
            let dy = (y as i32 * 100 + 50 - radius).abs();
            let edge = match kind {
                0 => (dx - dy).abs() * 71 / 100,
                1 => dy,
                _ => dx.min(dy),
            };
            let coverage = (radius / 9 + 50 - edge)
                .min(radius / 2 + 50 - dx.max(dy)).clamp(0, 100);
            if coverage > 0 {
                if let Some(pixel) = pixels.get_mut(((top + y) * stride + left + x) as usize) {
                    *pixel = anyos_std::anim::color_blend(*pixel, 0xFF151515, amount * coverage as u32 / 115);
                }
            }
        }
    }
}

// Keep the initial frame and title-only repaints consistent with hit testing.
fn hidden_title_buttons(flags: u32) -> [bool; 3] {
    [
        flags & WIN_FLAG_NO_CLOSE != 0,
        flags & WIN_FLAG_NO_MINIMIZE != 0,
        flags & WIN_FLAG_NO_MAXIMIZE != 0,
    ]
}

/// Pre-render window chrome (title bar, buttons, body) into a pixel buffer.
pub fn pre_render_chrome(pixels: &mut [u32], stride: u32, full_h: u32, title: &str, focused: bool) {
    pre_render_chrome_ex(pixels, stride, full_h, title, focused, 0);
}

/// Pre-render window chrome with flags (hides disabled buttons).
pub fn pre_render_chrome_ex(
    pixels: &mut [u32],
    stride: u32,
    full_h: u32,
    title: &str,
    focused: bool,
    flags: u32,
) {
    paint_window_body(pixels, stride, full_h, corners::radius());
    let tb_h = title_bar_height();
    let (tb_top, tb_bot) = if focused {
        (
            color_titlebar_focused_top(),
            color_titlebar_focused_bottom(),
        )
    } else {
        (
            color_titlebar_unfocused_top(),
            color_titlebar_unfocused_bottom(),
        )
    };
    paint_title_gradient(pixels, stride, tb_h, tb_top, tb_bot, corners::radius());

    let border_y = tb_h - 1;
    for x in 0..stride {
        let idx = (border_y * stride + x) as usize;
        if idx < pixels.len() {
            pixels[idx] = color_window_border();
        }
    }

    let btn_hidden = hidden_title_buttons(flags);
    let base_colors: [u32; 3] = if focused {
        [COLOR_CLOSE_BTN, COLOR_MIN_BTN, COLOR_MAX_BTN]
    } else {
        [
            color_btn_unfocused(),
            color_btn_unfocused(),
            color_btn_unfocused(),
        ]
    };
    let btn_sz = title_btn_size();
    let btn_sp = title_btn_spacing();
    let btn_y_pos = title_btn_y();
    let btn_left = crate::desktop::theme::scale_i32(8);
    for (i, &color) in base_colors.iter().enumerate() {
        if btn_hidden[i] {
            continue;
        }
        let left = btn_left + i as i32 * btn_sp as i32;
        fill_disc(pixels, stride, full_h, left, btn_y_pos as i32, btn_sz, color);
    }

    let cw = stride;
    let left_bound = title_buttons_right() + title_padding();
    let max_title_w = if (cw as i32) > left_bound + title_padding() {
        (cw as i32 - left_bound - title_padding()) as u32
    } else {
        0
    };

    let title = &title[..title.floor_char_boundary(256)];
    let trunc_len = title_display_len(title, max_title_w);
    let mut display_buf = [0u8; 260];
    let display_str = if trunc_len < title.len() && trunc_len > 0 {
        let total = trunc_len + 3;
        display_buf[..trunc_len].copy_from_slice(&title.as_bytes()[..trunc_len]);
        display_buf[trunc_len..trunc_len + 3].copy_from_slice(b"...");
        core::str::from_utf8(&display_buf[..total]).unwrap_or(title)
    } else if trunc_len == 0 {
        ""
    } else {
        title
    };

    if !display_str.is_empty() {
        let fs = scaled_font_size();
        let (tw, _) = anyos_std::ui::window::font_measure(FONT_ID, fs, display_str);
        let mut tx = (cw as i32 - tw as i32) / 2;
        if tx < left_bound {
            tx = left_bound;
        }
        let ty = anyos_std::ui::window::font_caption_y(tb_h, FONT_ID, fs);
        anyos_std::ui::window::font_render_buf(
            FONT_ID,
            fs,
            pixels,
            stride,
            full_h,
            tx,
            ty,
            color_titlebar_text(),
            display_str,
        );
    }
}

/// Copy SHM content into a pre-rendered pixel buffer at the content area offset.
pub fn copy_shm_to_pixels(
    pixels: &mut [u32],
    stride: u32,
    content_y: u32,
    shm_ptr: *const u32,
    shm_w: u32,
    shm_h: u32,
) {
    if shm_ptr.is_null() || shm_w == 0 || shm_h == 0 {
        return;
    }
    let src_count = (shm_w * shm_h) as usize;
    let src_slice = unsafe { core::slice::from_raw_parts(shm_ptr, src_count) };
    let Some(content) = pixels.get_mut((content_y * stride) as usize..) else { return };
    if stride == 0 { return; }
    let width = shm_w.min(stride);
    let height = (content.len() / stride as usize) as u32;
    for (dst, src) in content.chunks_exact_mut(stride as usize).zip(src_slice.chunks_exact(shm_w as usize)) {
        dst[..width as usize].copy_from_slice(&src[..width as usize]);
    }
    if content_y != 0 {
        corners::bottom(content, stride, height, corners::radius(),
            Rect::new(0, 0, width, shm_h.min(height)));
    }
}
