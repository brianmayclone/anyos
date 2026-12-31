// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! AutoCompleteTextField — editable text field with autocomplete suggestions popup.
//!
//! Similar to TextField but with an additional suggestions list (pipe-separated).
//! When the user types text with 2+ characters, a popup appears with matching suggestions.
//! Selecting a suggestion replaces the last token (after the last comma for multi-value).

use crate::control::{Control, ControlBase, ControlKind, EventResponse, TextControlBase};
use crate::control::{
    KEY_BACKSPACE, KEY_DOWN, KEY_END, KEY_ENTER, KEY_ESCAPE, KEY_HOME, KEY_LEFT, KEY_RIGHT,
    KEY_TAB, KEY_UP, MOD_CTRL, MOD_SHIFT,
};
use super::textfield::{floor_boundary, next_boundary, one_line, typed};
use alloc::vec::Vec;

pub struct AutoCompleteTextField {
    pub(crate) text_base: TextControlBase,
    /// Full list of suggestions (pipe-separated, set by client app)
    pub(crate) suggestions: Vec<u8>,
    /// Cursor position in the text
    pub(crate) cursor_pos: usize,
    /// Horizontal scroll offset in physical pixels, like the font measurements.
    scroll_x: i32,
    /// Selection anchor (byte offset)
    pub(crate) sel_anchor: usize,
    /// Placeholder text shown when empty
    pub(crate) placeholder: Vec<u8>,
    /// Set to true when text.len() >= 2; event loop opens popup and clears flag
    pub(crate) suggest: bool,
    /// Popup navigation request: +1 = down, -1 = up, 0 = none.
    /// Set by key handler, consumed by event loop.
    pub(crate) popup_nav: i32,
    /// Set to true when Enter is pressed while popup is open → accept hovered item.
    pub(crate) popup_accept: bool,
    /// Set when the text was shortened (Backspace): close the popup instead of
    /// re-opening a new suggestion window on every deleted character.
    pub(crate) popup_dismiss: bool,
}

impl AutoCompleteTextField {
    pub fn new(text_base: TextControlBase) -> Self {
        Self {
            text_base,
            suggestions: Vec::new(),
            cursor_pos: 0,
            scroll_x: 0,
            sel_anchor: 0,
            placeholder: Vec::new(),
            suggest: false,
            popup_nav: 0,
            popup_accept: false,
            popup_dismiss: false,
        }
    }

    /// Get the last token (after the last comma), used for filtering
    fn last_token(text: &[u8]) -> &[u8] {
        if let Some(pos) = text.iter().rposition(|&b| b == b',') {
            let rest = &text[pos + 1..];
            // Skip leading whitespace
            let start = rest.iter().position(|&b| b != b' ').unwrap_or(rest.len());
            &rest[start..]
        } else {
            text
        }
    }

    /// Filter suggestions matching the current last token (case-insensitive substring match on name or email)
    pub(crate) fn filtered_items(&self) -> Vec<u8> {
        let query = Self::last_token(&self.text_base.text);

        if self.text_base.text.is_empty() {
            return Vec::new();
        }

        if query.is_empty() {
            return Vec::new();
        }

        let query_lower = to_lower_u8(query);
        let mut matches = Vec::new();
        let mut count = 0;
        const MAX_SUGGESTIONS: usize = 8;

        // Iterate through pipe-separated suggestions
        let mut start = 0;
        for i in 0..=self.suggestions.len() {
            if i == self.suggestions.len() || self.suggestions[i] == b'|' {
                let item = &self.suggestions[start..i];
                // Extract the label part (after \x1F if present) for matching
                let label = if let Some(sep) = item.iter().position(|&b| b == 0x1F) {
                    &item[sep + 1..]
                } else {
                    item
                };
                let label_lower = to_lower_u8(label);

                // Case-insensitive substring search on label only
                let mut found = false;
                for j in 0..label_lower.len() {
                    if j + query_lower.len() <= label_lower.len() {
                        if &label_lower[j..j + query_lower.len()] == query_lower.as_slice() {
                            found = true;
                            break;
                        }
                    }
                }

                if found {
                    if !matches.is_empty() {
                        matches.push(b'|');
                    }
                    matches.extend_from_slice(item);
                    count += 1;
                    if count >= MAX_SUGGESTIONS {
                        break;
                    }
                }

                start = i + 1;
            }
        }

        matches
    }

    fn has_selection(&self) -> bool {
        self.sel_anchor != self.cursor_pos
    }

    fn delete_selection(&mut self) {
        if !self.has_selection() {
            return;
        }
        let start = self.sel_anchor.min(self.cursor_pos);
        let end = self.sel_anchor.max(self.cursor_pos);
        self.text_base.text.drain(start..end);
        self.cursor_pos = start;
        self.sel_anchor = start;
    }

    fn ensure_cursor_visible(&mut self) {
        if self.cursor_pos == 0 {
            self.scroll_x = 0;
            return;
        }
        let font_size = crate::draw::scale_font(if self.text_base.text_style.font_size > 0 {
            self.text_base.text_style.font_size
        } else {
            13
        });
        let pos = self.cursor_pos.min(self.text_base.text.len());
        let (cursor_px, _) =
            crate::draw::measure_text_ex(&self.text_base.text[..pos], 0, font_size);
        self.scroll_x = self.scroll_for_cursor(
            cursor_px, crate::theme::scale(self.text_base.base.w), font_size,
        );
    }

    fn scroll_for_cursor(&self, cursor_px: u32, width: u32, font_size: u16) -> i32 {
        let room = width.saturating_sub(crate::theme::scale(24));
        let scroll = self.scroll_x.clamp(cursor_px.saturating_sub(room) as i32, cursor_px as i32);
        if scroll == 0 {
            return 0;
        }
        // Growing the field or shortening the value can expose its start again.
        let text_width = if self.cursor_pos >= self.text_base.text.len() {
            cursor_px
        } else {
            crate::draw::measure_text_ex(&self.text_base.text, 0, font_size).0
        };
        scroll.min(text_width.saturating_sub(room) as i32)
    }

    fn select_all(&mut self) {
        self.sel_anchor = 0;
        self.cursor_pos = self.text_base.text.len();
        self.ensure_cursor_visible();
    }
}

impl Control for AutoCompleteTextField {
    fn base(&self) -> &ControlBase {
        &self.text_base.base
    }

    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.text_base.base
    }

    fn text_base(&self) -> Option<&TextControlBase> {
        Some(&self.text_base)
    }

    fn text_base_mut(&mut self) -> Option<&mut TextControlBase> {
        Some(&mut self.text_base)
    }

    fn kind(&self) -> ControlKind {
        ControlKind::AutoCompleteTextField
    }

    fn render(&self, surface: &crate::draw::Surface, ax: i32, ay: i32) {
        let b = &self.text_base.base;
        let ctx = crate::control::prepare_render(b, ax, ay);
        let (x, y, w, h) = (ctx.x, ctx.y, ctx.w, ctx.h);
        let tc = crate::theme::colors();
        let corner = crate::theme::input_corner();

        // ── Background ──────────────────────────────────────────────
        // Like TextField, transparent fields use the parent's surface.
        // The blinking caret marks keyboard focus without a second frame.
        if !b.color_set || b.color >> 24 != 0 {
            let palette = crate::controls::chrome::flat_field_palette(
                0, ctx.hovered, ctx.focused, ctx.disabled,
            );
            if ctx.focused && !ctx.disabled {
                crate::controls::chrome::draw_focus(surface, x, y, w, h, corner, palette);
            }
            crate::controls::chrome::draw_surface(surface, x, y, w, h, corner, palette);
        }

        // ── Text content ────────────────────────────────────────────
        let logical_fs = if self.text_base.text_style.font_size > 0 {
            self.text_base.text_style.font_size
        } else {
            13
        };
        let font_size = crate::draw::scale_font(logical_fs);
        let text_color = if ctx.disabled {
            tc.text_disabled
        } else {
            tc.text
        };
        let inset = crate::theme::scale(10);
        let text_x = x + inset as i32;
        let clipped = surface.with_clip(text_x, y, w.saturating_sub(2 * inset), h);
        let ty = crate::draw::caption_y(y, h, 0, font_size);
        let display = &self.text_base.text;
        // A popup can replace the text without going through the key handler.
        // Recheck the caret against the current width after layout or scaling.
        let focused = ctx.focused && !ctx.disabled;
        let cursor_px = if focused {
            let pos = self.cursor_pos.min(display.len());
            crate::draw::measure_text_ex(&display[..pos], 0, font_size).0
        } else {
            0
        };
        let scroll = self.scroll_for_cursor(cursor_px, w, font_size);
        if focused && self.has_selection() {
            let anchor_px = crate::draw::text_width_n_at(display, self.sel_anchor, font_size);
            let accent = if b.style.accent != 0 { b.style.accent } else { tc.accent };
            let pad = crate::theme::scale(3);
            crate::draw::fill_rect(
                &clipped,
                text_x - scroll + anchor_px.min(cursor_px) as i32,
                y + pad as i32,
                anchor_px.abs_diff(cursor_px),
                h.saturating_sub(2 * pad),
                accent & 0x60FFFFFF,
            );
        }
        if display.is_empty() && !self.placeholder.is_empty() {
            crate::draw::draw_text_sized(
                &clipped, text_x, ty, tc.text_secondary, &self.placeholder, font_size,
            );
        } else {
            crate::draw::draw_text_sized(
                &clipped, text_x - scroll, ty, text_color, display, font_size,
            );
        }

        if focused {
            let cursor_x = text_x + cursor_px as i32 - scroll;
            crate::caret::draw(
                &clipped, cursor_x, ty, crate::theme::scale(2), font_size as u32, text_color,
            );
        }
    }

    fn has_caret(&self) -> bool {
        true
    }

    fn is_interactive(&self) -> bool {
        !self.text_base.base.disabled
    }

    fn handle_click(&mut self, _lx: i32, _ly: i32, _button: u32) -> EventResponse {
        if !self.is_interactive() {
            return EventResponse::IGNORED;
        }
        self.text_base.base.focused = true;
        self.base_mut().mark_dirty();
        EventResponse::CONSUMED
    }

    fn handle_key_down(&mut self, keycode: u32, char_code: u32, modifiers: u32) -> EventResponse {
        if !self.is_interactive() {
            return EventResponse::IGNORED;
        }

        let shift = modifiers & MOD_SHIFT != 0;
        let ctrl = modifiers & MOD_CTRL != 0;

        // Ctrl+A: select all
        if ctrl && (char_code == b'a' as u32 || char_code == b'A' as u32) {
            self.select_all();
            self.text_base.base.mark_dirty();
            return EventResponse::CONSUMED;
        }

        // Ctrl+C: copy selection
        if ctrl && (char_code == b'c' as u32 || char_code == b'C' as u32) {
            if self.has_selection() {
                let start = self.sel_anchor.min(self.cursor_pos);
                let end = self.sel_anchor.max(self.cursor_pos);
                let bytes = self.text_base.text[start..end].to_vec();
                crate::compositor::clipboard_set(&bytes);
            }
            return EventResponse::CONSUMED;
        }

        // Ctrl+V: paste
        if ctrl && (char_code == b'v' as u32 || char_code == b'V' as u32) {
            if let Some(clip) = crate::compositor::clipboard_get() {
                let filtered = one_line(&clip);
                if !filtered.is_empty() {
                    self.delete_selection();
                    let pos = self.cursor_pos.min(self.text_base.text.len());
                    self.text_base.text.splice(pos..pos, filtered.bytes());
                    self.cursor_pos = pos + filtered.len();
                    self.sel_anchor = self.cursor_pos;
                    self.ensure_cursor_visible();
                    self.suggest = !self.text_base.text.is_empty();
                    self.text_base.base.mark_dirty();
                    return EventResponse::CHANGED;
                }
            }
            return EventResponse::CONSUMED;
        }

        // Printable character input
        if let Some(ch) = typed(char_code, ctrl) {
            self.delete_selection();
            let pos = self.cursor_pos.min(self.text_base.text.len());
            self.text_base.text.splice(pos..pos, ch.encode_utf8(&mut [0; 4]).bytes());
            self.cursor_pos = pos + ch.len_utf8();
            self.sel_anchor = self.cursor_pos;
            self.ensure_cursor_visible();
            self.suggest = !self.text_base.text.is_empty();
            self.text_base.base.mark_dirty();
            return EventResponse::CHANGED;
        }

        // Navigation & editing keys
        match keycode {
            KEY_LEFT => {
                if self.cursor_pos > 0 {
                    self.cursor_pos = floor_boundary(&self.text_base.text, self.cursor_pos - 1);
                    if !shift {
                        self.sel_anchor = self.cursor_pos;
                    }
                }
                self.ensure_cursor_visible();
                self.text_base.base.mark_dirty();
                EventResponse::CONSUMED
            }
            KEY_RIGHT => {
                if self.cursor_pos < self.text_base.text.len() {
                    self.cursor_pos = next_boundary(&self.text_base.text, self.cursor_pos);
                    if !shift {
                        self.sel_anchor = self.cursor_pos;
                    }
                }
                self.ensure_cursor_visible();
                self.text_base.base.mark_dirty();
                EventResponse::CONSUMED
            }
            KEY_HOME => {
                self.cursor_pos = 0;
                if !shift {
                    self.sel_anchor = 0;
                }
                self.scroll_x = 0;
                self.text_base.base.mark_dirty();
                EventResponse::CONSUMED
            }
            KEY_END => {
                self.cursor_pos = self.text_base.text.len();
                if !shift {
                    self.sel_anchor = self.cursor_pos;
                }
                self.ensure_cursor_visible();
                self.text_base.base.mark_dirty();
                EventResponse::CONSUMED
            }
            KEY_BACKSPACE => {
                if self.has_selection() {
                    self.delete_selection();
                } else if self.cursor_pos > 0 {
                    let start = floor_boundary(&self.text_base.text, self.cursor_pos - 1);
                    self.text_base.text.drain(start..self.cursor_pos);
                    self.cursor_pos = start;
                    self.sel_anchor = self.cursor_pos;
                }
                self.ensure_cursor_visible();
                self.suggest = false;
                self.popup_dismiss = true;
                self.text_base.base.mark_dirty();
                if self.has_selection() || self.cursor_pos > 0 {
                    EventResponse::CHANGED
                } else {
                    EventResponse::CONSUMED
                }
            }
            KEY_UP => {
                self.popup_nav = -1;
                EventResponse::CONSUMED
            }
            KEY_DOWN => {
                self.popup_nav = 1;
                EventResponse::CONSUMED
            }
            KEY_ESCAPE => {
                self.suggest = false;
                self.text_base.base.mark_dirty();
                EventResponse::CONSUMED
            }
            KEY_ENTER => {
                // Signal popup accept — event loop checks if popup is open.
                // If no popup, this becomes SUBMIT.
                self.popup_accept = true;
                EventResponse::SUBMIT
            }
            KEY_TAB => {
                // Tab completes the token being typed with the first match.
                // With nothing to complete (empty field, no match, or the
                // token is already a full suggestion) Tab is left to the
                // event loop so focus moves on to the next control.
                if modifiers & MOD_SHIFT != 0 {
                    return EventResponse::IGNORED;
                }
                let matches = self.filtered_items();
                let end = matches
                    .iter()
                    .position(|&b| b == b'|')
                    .unwrap_or(matches.len());
                let first = &matches[..end];
                let label = if let Some(sep) = first.iter().position(|&b| b == 0x1F) {
                    &first[sep + 1..]
                } else {
                    first
                };
                let token = Self::last_token(&self.text_base.text);
                if label.is_empty() || token == label {
                    self.suggest = false;
                    self.popup_dismiss = true;
                    return EventResponse::IGNORED;
                }
                // Replace only the last comma-separated token so earlier
                // recipients survive.
                let keep = self.text_base.text.len() - token.len();
                let label = label.to_vec();
                self.text_base.text.truncate(keep);
                self.text_base.text.extend_from_slice(&label);
                self.cursor_pos = self.text_base.text.len();
                self.sel_anchor = self.cursor_pos;
                self.suggest = false;
                self.popup_dismiss = true;
                self.ensure_cursor_visible();
                self.text_base.base.mark_dirty();
                EventResponse::CHANGED
            }
            _ => EventResponse::IGNORED,
        }
    }

    fn handle_blur(&mut self) {
        self.base_mut().focused = false;
        self.suggest = false;
        self.base_mut().mark_dirty();
    }
}

/// Helper: convert bytes to lowercase
fn to_lower_u8(s: &[u8]) -> Vec<u8> {
    let mut r = Vec::with_capacity(s.len());
    for &b in s {
        if b >= b'A' && b <= b'Z' {
            r.push(b + 32);
        } else {
            r.push(b);
        }
    }
    r
}
