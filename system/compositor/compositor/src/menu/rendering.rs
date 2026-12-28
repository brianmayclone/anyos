//! Menu bar and dropdown rendering.

use crate::compositor::{alpha_blend, Compositor, Rect};
use crate::desktop::drawing::fill_rounded_rect;
use crate::desktop::theme::{scale, scaled_font_size};

use super::types::*;
use super::MenuBar;

pub(crate) fn highlight(pixels: &mut [u32], stride: u32, x: i32, width: u32) {
    let inset = scale(2);
    let h = menubar_height();
    fill_rounded_rect(pixels, stride, h, x + inset as i32, inset as i32,
        width.saturating_sub(2 * inset), h.saturating_sub(2 * inset),
        scale(6), color_menubar_highlight());
}

impl MenuBar {
    /// Render menu titles into the menubar pixel buffer.
    pub fn render_titles(&self, pixels: &mut [u32], stride: u32, height: u32) {
        let open_idx = self.open_dropdown.as_ref().map(|d| d.menu_idx);
        for layout in &self.title_layouts {
            if open_idx == Some(layout.menu_idx) {
                highlight(pixels, stride, layout.x, layout.width);
            }

            // App name (first menu) is bold, rest are regular
            let font = if layout.menu_idx == 0 {
                FONT_ID_BOLD
            } else {
                FONT_ID
            };

            // Render title text centered in its region
            let tx = layout.x + (layout.width as i32 - layout.text_width as i32) / 2;
            let ty = anyos_std::ui::window::font_caption_y(menubar_height(), font, scaled_font_size());
            anyos_std::ui::window::font_render_buf(
                font,
                scaled_font_size(),
                pixels,
                stride,
                height,
                tx,
                ty,
                color_menubar_text(),
                &layout.caption,
            );

            // The letter that opens the menu together with Alt
            let menu = self.active_def().and_then(|def| def.menus.get(layout.menu_idx));
            if let Some(c) = menu.and_then(|menu| menu.letter()).filter(|c| layout.caption.starts_with(*c)) {
                let letter = &layout.caption[..c.len_utf8()];
                let (w, h) = anyos_std::ui::window::font_measure(font, scaled_font_size(), letter);
                let thick = scale(1).max(1);
                let y = ty + h.saturating_sub(thick) as i32;
                for y in y..(y + thick as i32).min(height as i32) {
                    let row = y as usize * stride as usize;
                    let line = row + tx.max(0) as usize..row + (tx + w as i32).clamp(0, stride as i32) as usize;
                    if let Some(line) = pixels.get_mut(line) {
                        line.fill(color_menubar_text());
                    }
                }
            }
        }
    }

    /// Render status icons into the menubar pixel buffer.
    pub fn render_status_icons(&self, pixels: &mut [u32], stride: u32) {
        for (i, icon) in self.status_icons.iter().enumerate() {
            let ix = match self.status_icon_x.get(i) {
                Some(&x) => x,
                None => continue,
            };
            let size = status_icon_size();
            let raster = &icon.scaled;
            if raster.len() != (size * size) as usize {
                continue;
            }
            let ink = icon.ink();
            let iy = ((menubar_height() as i32 - size) / 2).max(0);
            for row in 0..size {
                let py = iy + row;
                if py < 0 || py >= menubar_height() as i32 {
                    continue;
                }
                for col in 0..size {
                    let px = ix + col;
                    if px < 0 || px >= stride as i32 {
                        continue;
                    }
                    let src = raster[(row * size + col) as usize];
                    let a = (src >> 24) & 0xFF;
                    if a == 0 {
                        continue;
                    }
                    let src = ink.map_or(src, |rgb| a << 24 | rgb);
                    let didx = (py as u32 * stride + px as u32) as usize;
                    if didx < pixels.len() {
                        if a >= 255 {
                            pixels[didx] = src;
                        } else {
                            pixels[didx] = alpha_blend(src, pixels[didx]);
                        }
                    }
                }
            }
        }
    }

    /// Render the dropdown layer content.
    pub fn render_dropdown(&self, compositor: &mut Compositor) {
        if let Some(dd) = &self.open_dropdown {
            self.render_level(dd, compositor);
        }
    }

    pub(super) fn render_level(&self, dd: &OpenDropdown, compositor: &mut Compositor) {
        let Some(items) = self.menu_items(dd.menu_idx) else {
            return;
        };
        let pad = scale(5);
        let inset = scale(8);
        let radius = scale(10);
        if let Some(pixels) = compositor.layer_pixels(dd.layer_id) {
            let w = dd.width;
            let h = dd.height;

            super::panel::paint(pixels, w, h, radius, color_dropdown_bg(), color_dropdown_border());

            // Render each item
            let more = (dd.scroll > 0, dd.scroll + (h as i32) < dd.content);
            let edge = scale(16) as i32;
            let has_icons = dd.icons.iter().any(Option::is_some);
            for ((&i, &top), icon) in dd.rows.iter().zip(&dd.items_y).zip(&dd.icons) {
                let Some(item) = items.get(i) else {
                    break;
                };
                let iy = top - dd.scroll;
                if iy < if more.0 { edge } else { 0 }
                    || iy + item.height() as i32 > h as i32 - if more.1 { edge } else { 0 }
                {
                    continue;
                }
                if item.is_separator() {
                    let line_y = iy + item.height() as i32 / 2;
                    if line_y >= 0 && (line_y as u32) < h {
                        for x in inset as i32..(w - inset) as i32 {
                            if x >= 0 && (x as u32) < w {
                                let idx = (line_y as u32 * w + x as u32) as usize;
                                if idx < pixels.len() {
                                    pixels[idx] = color_separator();
                                }
                            }
                        }
                    }
                    continue;
                }

                // Highlight hovered item
                if dd.hover_idx == Some(i) && !item.is_disabled() {
                    fill_rounded_rect(
                        pixels,
                        w,
                        h,
                        pad as i32,
                        iy,
                        w - pad * 2,
                        item.height(),
                        scale(6),
                        COLOR_HOVER_BG,
                    );
                }

                // Checkmark if checked
                if item.is_checked() {
                    let check_x = inset as i32;
                    let check_y = iy + anyos_std::ui::window::font_caption_y(
                        item.height(), FONT_ID, scaled_font_size(),
                    );
                    anyos_std::ui::window::font_render_buf(
                        FONT_ID,
                        scaled_font_size(),
                        pixels,
                        w,
                        h,
                        check_x,
                        check_y,
                        if item.is_disabled() {
                            color_disabled_text()
                        } else if dd.hover_idx == Some(i) {
                            0xFFFFFFFF
                        } else {
                            COLOR_CHECK
                        },
                        "\u{2713}",
                    );
                }

                // Item label
                let icon_x = scale(if self.system_menu_open { 16 } else { 28 }) as i32;
                let text_y = iy + anyos_std::ui::window::font_caption_y(
                    item.height(), FONT_ID, scaled_font_size(),
                );
                let text_color = if item.is_disabled() {
                    color_disabled_text()
                } else if dd.hover_idx == Some(i) {
                    0xFFFFFFFF
                } else {
                    color_menubar_text()
                };
                if let Some(mask) = icon {
                    let side = scale(16) as i32;
                    let top = iy + (item.height() as i32 - side) / 2;
                    for (n, &pixel) in mask.iter().enumerate() {
                        let x = icon_x + n as i32 % side;
                        let y = top + n as i32 / side;
                        if pixel >> 24 != 0 && (x as u32) < w && (y as u32) < h {
                            let dst = &mut pixels[(y as u32 * w + x as u32) as usize];
                            let src = (pixel & 0xff000000) | (text_color & 0xffffff);
                            *dst = alpha_blend(src, *dst);
                        }
                    }
                }
                let text_x = icon_x + if has_icons { scale(24) as i32 } else { 0 };
                anyos_std::ui::window::font_render_buf(
                    FONT_ID,
                    scaled_font_size(),
                    pixels,
                    w,
                    h,
                    text_x,
                    text_y,
                    text_color,
                    dd.shortened.get(&i).map_or_else(|| item.text(), |s| s.as_str()),
                );
                if item.is_submenu() {
                    let (x, y) = (w as i32 - scale(20) as i32, iy + item.height() as i32 / 2);
                    chevron(pixels, w, h, x, y, (1, 0), text_color);
                }
                if let Some(keys) = item.keys() {
                    let (tw, _) = anyos_std::ui::window::font_measure(FONT_ID, scaled_font_size(), keys);
                    let quiet = dd.hover_idx != Some(i) || item.is_disabled();
                    anyos_std::ui::window::font_render_buf(
                        FONT_ID,
                        scaled_font_size(),
                        pixels,
                        w,
                        h,
                        w as i32 - (tw + pad + scale(10)) as i32,
                        text_y,
                        if quiet { color_disabled_text() } else { text_color },
                        keys,
                    );
                }
            }
        }

        if let Some(pixels) = compositor.layer_pixels(dd.layer_id) {
            let (w, h) = (dd.width, dd.height);
            let (x, step) = (w as i32 / 2, scale(8) as i32);
            if dd.scroll > 0 {
                chevron(pixels, w, h, x, step, (0, -1), color_menubar_text());
            }
            if dd.scroll + (h as i32) < dd.content {
                chevron(pixels, w, h, x, h as i32 - step, (0, 1), color_menubar_text());
            }
        }

        compositor.mark_layer_dirty(dd.layer_id);
        let bounds = Rect::new(dd.x, dd.y, dd.width, dd.height);
        compositor.add_damage(bounds);
    }
}

/// A small arrow around (`x`, `y`) that points to `(dx, dy)`.
fn chevron(pixels: &mut [u32], w: u32, h: u32, x: i32, y: i32, (dx, dy): (i32, i32), color: u32) {
    let arm = scale(4) as i32;
    let thick = scale(2) as i32;
    for along in -arm..=arm {
        for t in 0..thick {
            let back = arm / 2 - along.abs() - t;
            let (px, py) = if dx != 0 { (x + dx * back, y + along) } else { (x + along, y + dy * back) };
            if px >= 0 && py >= 0 && (px as u32) < w && (py as u32) < h {
                let idx = (py as u32 * w + px as u32) as usize;
                if idx < pixels.len() {
                    pixels[idx] = color;
                }
            }
        }
    }
}
