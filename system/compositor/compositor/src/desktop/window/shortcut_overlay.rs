//! The overview of all windows and their keys.

use crate::desktop::drawing::*;
use crate::desktop::theme::*;
use crate::desktop::window::title_buttons::title_display_len;
use crate::desktop::Desktop;

/// Where the cards are. Four in a row, three rows; on a small screen the whole
/// overview becomes smaller, so that all cards stay visible.
#[derive(Clone, Copy)]
struct CardGrid {
    card_w: u32,
    card_h: u32,
    gap: u32,
    padding: u32,
    title_h: u32,
}

impl CardGrid {
    const COLUMNS: u32 = 4;
    const ROWS: u32 = 3;

    /// `width` and `height` are the space that the overview may use.
    fn new(width: u32, height: u32) -> Self {
        let (gap, padding, title_h) = (scale(12), scale(20), scale(36));
        let sides = padding * 2 + (Self::COLUMNS - 1) * gap;
        let above = padding * 2 + title_h + (Self::ROWS - 1) * gap;
        CardGrid {
            card_w: scale(160)
                .min(width.saturating_sub(sides) / Self::COLUMNS)
                .max(scale(60)),
            card_h: scale(100)
                .min(height.saturating_sub(above) / Self::ROWS)
                .max(scale(32)),
            gap,
            padding,
            title_h,
        }
    }

    /// Width and height of the overview.
    fn size(&self) -> (u32, u32) {
        (
            self.padding * 2 + Self::COLUMNS * self.card_w + (Self::COLUMNS - 1) * self.gap,
            self.padding * 2
                + self.title_h
                + Self::ROWS * self.card_h
                + (Self::ROWS - 1) * self.gap,
        )
    }

    /// Upper left corner of a card within the overview.
    fn card(&self, slot: usize) -> (i32, i32) {
        let (column, row) = (slot as u32 % Self::COLUMNS, slot as u32 / Self::COLUMNS);
        (
            (self.padding + column * (self.card_w + self.gap)) as i32,
            (self.padding + self.title_h + row * (self.card_h + self.gap)) as i32,
        )
    }
}

impl Desktop {
    /// The cards fit between the menu bar and the lower edge of the screen.
    fn card_grid(&self) -> CardGrid {
        let margin = scale(8) * 2;
        CardGrid::new(
            self.screen_width.saturating_sub(margin),
            self.screen_height
                .saturating_sub(crate::desktop::window::menubar_height() + 1 + margin),
        )
    }

    /// Toggle the shortcut manager overlay on/off.
    pub(crate) fn toggle_shortcut_overlay(&mut self) {
        if self.shortcut_overlay_visible {
            self.close_shortcut_overlay();
        } else {
            self.open_shortcut_overlay();
        }
    }

    /// Open the shortcut manager overlay (centered on screen).
    fn open_shortcut_overlay(&mut self) {
        if self.shortcut_overlay_visible {
            return;
        }

        let (overlay_w, overlay_h) = self.card_grid().size();
        let ox = (self.screen_width as i32 - overlay_w as i32) / 2;
        // Centred, but never under the menu bar.
        let top = (crate::desktop::window::menubar_height() + 1 + scale(8)) as i32;
        let oy = ((self.screen_height as i32 - overlay_h as i32) / 2).max(top);

        // Create or reuse the overlay layer
        if self.shortcut_overlay_layer != 0 {
            self.compositor.remove_layer(self.shortcut_overlay_layer);
        }
        let layer_id = self
            .compositor
            .add_layer(ox, oy, overlay_w, overlay_h, false);
        self.shortcut_overlay_layer = layer_id;
        self.shortcut_overlay_visible = true;

        // Select first occupied slot
        self.shortcut_overlay_selection = -1;
        for i in 0..12 {
            if self.fkey_slots[i] != 0 {
                self.shortcut_overlay_selection = i as i32;
                break;
            }
        }

        // Raise above everything
        self.compositor.raise_layer(layer_id);
        self.compositor.raise_layer(self.menubar_layer_id);

        self.render_shortcut_overlay();
    }

    /// Select next slot in the overlay (Tab).
    pub(crate) fn shortcut_overlay_select_next(&mut self) {
        if !self.shortcut_overlay_visible {
            return;
        }
        let mut sel = self.shortcut_overlay_selection;
        // Find next occupied slot (wrap around)
        for _ in 0..12 {
            sel = (sel + 1) % 12;
            if self.fkey_slots[sel as usize] != 0 {
                self.shortcut_overlay_selection = sel;
                self.render_shortcut_overlay();
                return;
            }
        }
        // No occupied slots — select first anyway
        self.shortcut_overlay_selection = 0;
        self.render_shortcut_overlay();
    }

    /// Select previous slot in the overlay (Shift+Tab).
    pub(crate) fn shortcut_overlay_select_prev(&mut self) {
        if !self.shortcut_overlay_visible {
            return;
        }
        let mut sel = self.shortcut_overlay_selection;
        for _ in 0..12 {
            sel = if sel <= 0 { 11 } else { sel - 1 };
            if self.fkey_slots[sel as usize] != 0 {
                self.shortcut_overlay_selection = sel;
                self.render_shortcut_overlay();
                return;
            }
        }
        self.shortcut_overlay_selection = 0;
        self.render_shortcut_overlay();
    }

    /// Close the shortcut manager overlay.
    pub(crate) fn close_shortcut_overlay(&mut self) {
        if !self.shortcut_overlay_visible {
            return;
        }
        if self.shortcut_overlay_layer != 0 {
            let lid = self.shortcut_overlay_layer;
            if let Some(layer) = self.compositor.get_layer(lid) {
                let bounds = layer.damage_bounds();
                self.compositor.add_damage(bounds);
            }
            self.compositor.remove_layer(lid);
            self.shortcut_overlay_layer = 0;
        }
        self.shortcut_overlay_visible = false;
    }

    /// Check if a screen point is inside the shortcut overlay bounds.
    pub(crate) fn is_point_in_shortcut_overlay(&self, mx: i32, my: i32) -> bool {
        let layer_id = self.shortcut_overlay_layer;
        if layer_id == 0 {
            return false;
        }
        if let Some(layer) = self.compositor.get_layer(layer_id) {
            let lx = mx - layer.x;
            let ly = my - layer.y;
            lx >= 0 && ly >= 0 && (lx as u32) < layer.width && (ly as u32) < layer.height
        } else {
            false
        }
    }

    /// Hit test the close button on a card. Returns Some(slot_index) if an X button was clicked.
    pub(crate) fn hit_test_shortcut_overlay_close(&self, mx: i32, my: i32) -> Option<usize> {
        let layer_id = self.shortcut_overlay_layer;
        if layer_id == 0 {
            return None;
        }
        let layer = self.compositor.get_layer(layer_id)?;
        let lx = mx - layer.x;
        let ly = my - layer.y;

        let grid = self.card_grid();
        let xbtn_sz = crate::desktop::theme::scale(18) as i32;

        for slot in 0..12usize {
            if self.fkey_slots[slot] == 0 {
                continue;
            }
            let (cx, cy) = grid.card(slot);
            let xbtn_x = cx + grid.card_w as i32 - xbtn_sz - crate::desktop::theme::scale_i32(4);
            let xbtn_y = cy + crate::desktop::theme::scale_i32(4);
            if lx >= xbtn_x && lx < xbtn_x + xbtn_sz && ly >= xbtn_y && ly < xbtn_y + xbtn_sz {
                return Some(slot);
            }
        }
        None
    }

    /// Hit test the shortcut overlay. Returns Some(slot_index) if a card was clicked.
    pub(crate) fn hit_test_shortcut_overlay(&self, mx: i32, my: i32) -> Option<usize> {
        let layer_id = self.shortcut_overlay_layer;
        if layer_id == 0 {
            return None;
        }
        let layer = self.compositor.get_layer(layer_id)?;
        let ox = layer.x;
        let oy = layer.y;
        let lx = mx - ox;
        let ly = my - oy;
        if lx < 0 || ly < 0 {
            return None;
        }

        let grid = self.card_grid();
        let (overlay_w, overlay_h) = grid.size();
        if lx as u32 >= overlay_w || ly as u32 >= overlay_h {
            return None;
        }

        // Check each card
        for slot in 0..12usize {
            let (cx, cy) = grid.card(slot);
            if lx >= cx && lx < cx + grid.card_w as i32 && ly >= cy && ly < cy + grid.card_h as i32
            {
                return Some(slot);
            }
        }
        // Clicked inside overlay but not on a card — still inside overlay
        // Return None to indicate "not a slot" but the caller should check bounds separately
        None
    }

    /// Render the shortcut overlay contents.
    pub(crate) fn render_shortcut_overlay(&mut self) {
        let layer_id = self.shortcut_overlay_layer;
        if layer_id == 0 {
            return;
        }

        let grid = self.card_grid();
        let CardGrid {
            card_w,
            card_h,
            padding,
            title_h,
            ..
        } = grid;
        let (overlay_w, overlay_h) = grid.size();

        // Pre-compute multi-monitor data BEFORE layer_pixels takes a
        // mutable borrow on self.compositor.
        let multi_monitor = self.compositor.outputs.len() >= 2;
        let mut slot_output_id_pre: [u8; 12] = [0; 12];
        if multi_monitor {
            for slot in 0..12usize {
                let wid = self.fkey_slots[slot];
                if wid == 0 {
                    continue;
                }
                if let Some(win) = self.windows.iter().find(|w| w.id == wid) {
                    let cx_w = win.x + (win.content_width as i32 / 2);
                    let cy_w = win.y;
                    slot_output_id_pre[slot] = self.compositor.output_at(cx_w, cy_w).id as u8;
                }
            }
        }

        if let Some(pixels) = self.compositor.layer_pixels(layer_id) {
            let stride = overlay_w;

            // Background: dark semi-transparent rounded rect
            for p in pixels.iter_mut() {
                *p = 0x00000000;
            }
            let bg_color = if crate::desktop::theme::is_light() {
                0xE8F0F0F5
            } else {
                0xE8202025
            };
            let border_color = if crate::desktop::theme::is_light() {
                0xFFD1D1D6
            } else {
                0xFF4A4A4E
            };
            fill_rounded_rect(
                pixels, stride, overlay_h, 0, 0, overlay_w, overlay_h, 12, bg_color,
            );
            draw_rounded_rect_outline(
                pixels,
                stride,
                overlay_h,
                0,
                0,
                overlay_w,
                overlay_h,
                12,
                border_color,
            );

            // Title
            let title_text = anyos_std::i18n::t("Windows (Ctrl+F1 to Ctrl+F12)");
            let fs = scaled_font_size();
            let text_color = color_titlebar_text();
            let (tw, th) = anyos_std::ui::window::font_measure(FONT_ID, fs, title_text);
            let tx = (overlay_w as i32 - tw as i32) / 2;
            let ty = (padding as i32 + (title_h as i32 - th as i32) / 2).max(padding as i32);
            anyos_std::ui::window::font_render_buf(
                FONT_ID, fs, pixels, stride, overlay_h, tx, ty, text_color, title_text,
            );

            // Collect window titles for each slot (stack-copy to avoid borrow issues)
            let mut slot_titles: [[u8; 64]; 12] = [[0u8; 64]; 12];
            let mut slot_title_lens: [usize; 12] = [0; 12];
            let mut slot_has_window: [bool; 12] = [false; 12];

            // We need to read SHM pointers for thumbnails
            let mut slot_shm_info: [(u32, u32, *const u32); 12] = [(0, 0, core::ptr::null()); 12];
            // Multi-monitor: per-slot, which output the window currently
            // sits on. Pre-computed above to avoid borrow conflict.
            let slot_output_id = slot_output_id_pre;

            for slot in 0..12usize {
                let wid = self.fkey_slots[slot];
                if wid == 0 {
                    continue;
                }
                if let Some(win) = self.windows.iter().find(|w| w.id == wid) {
                    slot_has_window[slot] = true;
                    let tlen = win.title.floor_char_boundary(63);
                    slot_titles[slot][..tlen].copy_from_slice(&win.title.as_bytes()[..tlen]);
                    slot_title_lens[slot] = tlen;
                    if !win.shm_ptr.is_null() && win.shm_width > 0 && win.shm_height > 0 {
                        slot_shm_info[slot] =
                            (win.shm_width, win.shm_height, win.shm_ptr as *const u32);
                    }
                }
            }

            // Draw 12 cards in 4×3 grid
            let card_bg = if crate::desktop::theme::is_light() {
                0xFFE8E8EC
            } else {
                0xFF2C2C30
            };
            let card_active_bg = if crate::desktop::theme::is_light() {
                0xFFD0D0D8
            } else {
                0xFF383840
            };
            let card_selected_bg = if crate::desktop::theme::is_light() {
                0xFFC0D0F0
            } else {
                0xFF2A3A60
            };
            let card_selected_border = if crate::desktop::theme::is_light() {
                0xFF007AFF
            } else {
                0xFF0A84FF
            };
            let selection = self.shortcut_overlay_selection;
            let card_border = if crate::desktop::theme::is_light() {
                0xFFC0C0C8
            } else {
                0xFF505058
            };
            let label_fs = crate::desktop::theme::scale_font(10);
            let title_fs = crate::desktop::theme::scale_font(9);
            let badge_h = crate::desktop::theme::scale(20);
            let thumb_top = badge_h + crate::desktop::theme::scale(4);
            let thumb_area_h = card_h.saturating_sub(thumb_top + crate::desktop::theme::scale(4));

            for slot in 0..12usize {
                let (cx, cy) = grid.card(slot);

                let is_selected = selection == slot as i32;
                let bg = if is_selected {
                    card_selected_bg
                } else if slot_has_window[slot] {
                    card_active_bg
                } else {
                    card_bg
                };
                let border = if is_selected {
                    card_selected_border
                } else {
                    card_border
                };
                fill_rounded_rect(pixels, stride, overlay_h, cx, cy, card_w, card_h, 6, bg);
                draw_rounded_rect_outline(
                    pixels, stride, overlay_h, cx, cy, card_w, card_h, 6, border,
                );
                // Double border for selected card
                if is_selected {
                    draw_rounded_rect_outline(
                        pixels,
                        stride,
                        overlay_h,
                        cx + 1,
                        cy + 1,
                        card_w - 2,
                        card_h - 2,
                        5,
                        border,
                    );
                }

                // F-key label badge
                let mut lbl = [0u8; 4];
                let lbl_str = if slot < 9 {
                    lbl[0] = b'F';
                    lbl[1] = b'1' + slot as u8;
                    core::str::from_utf8(&lbl[..2]).unwrap_or("")
                } else {
                    lbl[0] = b'F';
                    lbl[1] = b'1';
                    lbl[2] = b'0' + (slot as u8 - 9);
                    core::str::from_utf8(&lbl[..3]).unwrap_or("")
                };
                let badge_color = if crate::desktop::theme::is_light() {
                    0xFF007AFF
                } else {
                    0xFF0A84FF
                };
                let badge_w = crate::desktop::theme::scale(32);
                let bx = cx + crate::desktop::theme::scale_i32(6);
                let by = cy + crate::desktop::theme::scale_i32(4);
                fill_rounded_rect(
                    pixels,
                    stride,
                    overlay_h,
                    bx,
                    by,
                    badge_w,
                    badge_h,
                    4,
                    badge_color,
                );
                let (lw, lh) = anyos_std::ui::window::font_measure(FONT_ID, label_fs, lbl_str);
                let ltx = bx + (badge_w as i32 - lw as i32) / 2;
                let lty = by + (badge_h as i32 - lh as i32) / 2;
                anyos_std::ui::window::font_render_buf(
                    FONT_ID, label_fs, pixels, stride, overlay_h, ltx, lty, 0xFFFFFFFF, lbl_str,
                );

                // Multi-monitor: per-card "M{output_id}" badge directly
                // after the F-key badge, with an output-specific colour
                // so users can tell at a glance which monitor a window
                // currently lives on. Right-click on the card cycles
                // the window through the other outputs (handled in
                // input.rs).
                let monitor_badge_w = if multi_monitor && slot_has_window[slot] {
                    let mb_w = crate::desktop::theme::scale(28);
                    let mb_x = bx + badge_w as i32 + crate::desktop::theme::scale_i32(4);
                    // Distinct colour per output id for quick scanning.
                    let oid = slot_output_id[slot];
                    let mb_bg = match oid {
                        0 => 0xFF0A84FF, // primary — blue
                        1 => 0xFF34C759, // 2nd — green
                        2 => 0xFFFF9500, // 3rd — orange
                        3 => 0xFFAF52DE, // 4th — purple
                        _ => 0xFF8E8E93, // 5th+ — neutral grey
                    };
                    fill_rounded_rect(pixels, stride, overlay_h, mb_x, by, mb_w, badge_h, 4, mb_bg);
                    let mut mlbl = [0u8; 4];
                    mlbl[0] = b'M';
                    if oid < 10 {
                        mlbl[1] = b'0' + oid;
                    } else {
                        mlbl[1] = b'0' + (oid % 10);
                    }
                    let mlbl_str = core::str::from_utf8(&mlbl[..2]).unwrap_or("");
                    let (mlw, mlh) =
                        anyos_std::ui::window::font_measure(FONT_ID, label_fs, mlbl_str);
                    let mltx = mb_x + (mb_w as i32 - mlw as i32) / 2;
                    let mlty = by + (badge_h as i32 - mlh as i32) / 2;
                    anyos_std::ui::window::font_render_buf(
                        FONT_ID, label_fs, pixels, stride, overlay_h, mltx, mlty, 0xFFFFFFFF,
                        mlbl_str,
                    );
                    mb_w + crate::desktop::theme::scale(4)
                } else {
                    0
                };

                // Close button (X) — top-right of card, only for occupied slots
                if slot_has_window[slot] {
                    let xbtn_sz = crate::desktop::theme::scale(18);
                    let xbtn_x =
                        cx + card_w as i32 - xbtn_sz as i32 - crate::desktop::theme::scale_i32(4);
                    let xbtn_y = cy + crate::desktop::theme::scale_i32(4);
                    let xbtn_bg = if crate::desktop::theme::is_light() {
                        0x40000000
                    } else {
                        0x40FFFFFF
                    };
                    fill_rounded_rect(
                        pixels, stride, overlay_h, xbtn_x, xbtn_y, xbtn_sz, xbtn_sz, 4, xbtn_bg,
                    );
                    // Draw "×" character
                    let xfs = crate::desktop::theme::scale_font(11);
                    let xstr = "\u{00D7}"; // ×
                    let (xw, xh) = anyos_std::ui::window::font_measure(FONT_ID, xfs, xstr);
                    let xtx = xbtn_x + (xbtn_sz as i32 - xw as i32) / 2;
                    let xty = xbtn_y + (xbtn_sz as i32 - xh as i32) / 2;
                    let xcolor = if crate::desktop::theme::is_light() {
                        0xFF666666
                    } else {
                        0xFFAAAAAA
                    };
                    anyos_std::ui::window::font_render_buf(
                        FONT_ID, xfs, pixels, stride, overlay_h, xtx, xty, xcolor, xstr,
                    );
                }

                // Window title (next to badge — shifted by monitor
                // badge width when present)
                if slot_has_window[slot] {
                    let tstr = core::str::from_utf8(&slot_titles[slot][..slot_title_lens[slot]])
                        .unwrap_or("");
                    let max_tw = card_w.saturating_sub(
                        badge_w + monitor_badge_w + crate::desktop::theme::scale(18),
                    );
                    let tlen = title_display_len(tstr, max_tw);
                    let display = if tlen < tstr.len() && tlen > 0 {
                        &tstr[..tlen]
                    } else {
                        tstr
                    };
                    if !display.is_empty() {
                        let ttx = bx
                            + badge_w as i32
                            + monitor_badge_w as i32
                            + crate::desktop::theme::scale_i32(6);
                        let (_, tth) =
                            anyos_std::ui::window::font_measure(FONT_ID, title_fs, display);
                        let tty = by + (badge_h as i32 - tth as i32) / 2;
                        anyos_std::ui::window::font_render_buf(
                            FONT_ID, title_fs, pixels, stride, overlay_h, ttx, tty, text_color,
                            display,
                        );
                    }

                    // Thumbnail: scale down the SHM content
                    let (sw, sh, sptr) = slot_shm_info[slot];
                    if !sptr.is_null() && sw > 0 && sh > 0 {
                        let thumb_w = card_w.saturating_sub(crate::desktop::theme::scale(12));
                        // Maintain aspect ratio
                        let scale_x = (thumb_w * 1000) / sw.max(1);
                        let scale_y = (thumb_area_h * 1000) / sh.max(1);
                        let s = scale_x.min(scale_y);
                        let tw_px = (sw * s / 1000).min(thumb_w);
                        let th_px = (sh * s / 1000).min(thumb_area_h);
                        if tw_px > 0 && th_px > 0 {
                            let tx = cx + (card_w as i32 - tw_px as i32) / 2;
                            let ty = cy + thumb_top as i32;
                            // Simple nearest-neighbor scale blit
                            let src =
                                unsafe { core::slice::from_raw_parts(sptr, (sw * sh) as usize) };
                            for dy in 0..th_px {
                                let src_y = (dy * sh / th_px).min(sh - 1);
                                for dx in 0..tw_px {
                                    let src_x = (dx * sw / tw_px).min(sw - 1);
                                    let px_x = tx + dx as i32;
                                    let px_y = ty + dy as i32;
                                    if px_x >= 0 && px_y >= 0 {
                                        let di = px_y as u32 * stride + px_x as u32;
                                        let si = src_y * sw + src_x;
                                        if (di as usize) < pixels.len() && (si as usize) < src.len()
                                        {
                                            pixels[di as usize] = src[si as usize] | 0xFF000000;
                                        }
                                    }
                                }
                            }
                        }
                    }
                } else {
                    // Empty slot: show "—"
                    let empty = "\u{2014}"; // em dash
                    let (ew, eh) = anyos_std::ui::window::font_measure(FONT_ID, fs, empty);
                    let ex = cx + (card_w as i32 - ew as i32) / 2;
                    let ey = cy + (card_h as i32 - eh as i32) / 2 + badge_h as i32 / 2;
                    let dim_color = if crate::desktop::theme::is_light() {
                        0xFF999999
                    } else {
                        0xFF666666
                    };
                    anyos_std::ui::window::font_render_buf(
                        FONT_ID, fs, pixels, stride, overlay_h, ex, ey, dim_color, empty,
                    );
                }
            }
        }

        self.compositor.mark_layer_dirty(layer_id);
        if let Some(layer) = self.compositor.get_layer(layer_id) {
            let bounds = layer.damage_bounds();
            self.compositor.add_damage(bounds);
        }
    }
}
