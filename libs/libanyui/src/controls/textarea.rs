#[path = "textarea_rows.rs"]
mod layout;
#[path = "textarea_single.rs"]
pub(crate) mod single;

use super::text_columns::{next_char, previous_char};
use crate::control::{Control, ControlBase, ControlKind, EventResponse, TextControlBase};

pub struct TextArea {
    pub(crate) text_base: TextControlBase,
    pub(crate) cursor_pos: usize,
    sel_anchor: usize,
    dragging: bool,
    pub(crate) read_only: bool,
    pub(crate) focused: bool,
    pub(crate) scroll_y: i32,
    /// Physical pixels that a single line is moved to the left.
    shift_x: i32,
    /// Maximum text length in bytes (0 = unlimited).
    pub(crate) max_length: usize,
    /// Selected text stays so without the focus.
    pub(crate) keeps_selection: bool,
}

impl TextArea {
    pub fn new(text_base: TextControlBase) -> Self {
        Self {
            text_base,
            cursor_pos: 0,
            sel_anchor: 0,
            dragging: false,
            read_only: false,
            focused: false,
            scroll_y: 0,
            shift_x: 0,
            max_length: 0,
            keeps_selection: false,
        }
    }

    // Explicitly aligned, read-only multiline edits display selectable
    // paragraphs. Keep the unmodified byte buffer for copy and selection.
    fn aligned(&self) -> bool {
        self.read_only && matches!(self.text_base.base.state, 1 | 2)
    }

    fn font_size(&self) -> u16 {
        let font = self.text_base.text_style.font_size;
        if self.aligned() {
            font.min(self.text_base.base.h.clamp(1, u16::MAX as u32) as u16)
        } else {
            font
        }
    }

    fn rows(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        let base = &self.text_base.base;
        let width = if self.aligned() {
            Some(crate::theme::scale(base.w))
        } else if base.state == 3 {
            // Left-aligned soft wrap keeps the text box padding and leaves
            // room for the scrollbar. Selection offsets refer to original bytes.
            Some(crate::theme::scale(base.w).saturating_sub(2 * crate::theme::scale(8)))
        } else {
            None
        };
        let size = crate::draw::scale_font(self.font_size());
        let font = self.text_base.text_style.font_id;
        layout::rows(&self.text_base.text, width, move |s| {
            crate::draw::measure_text_ex(s, font, size).0
        })
    }

    /// Width of the first `end` bytes, in the font of the area.
    fn width(&self, text: &[u8], end: usize, font_size: u16) -> u32 {
        let end = end.min(text.len());
        if end == 0 {
            return 0;
        }
        if single::masked(self.text_base.base.state) {
            let shown = single::mask(&text[..end]);
            return crate::draw::measure_text_ex(&shown, self.text_base.text_style.font_id, font_size).0;
        }
        crate::draw::measure_text_ex(&text[..end], self.text_base.text_style.font_id, font_size).0
    }

    /// Puts bytes at the cursor, in place of what is selected. False if the
    /// text would become too long.
    fn insert(&mut self, bytes: &[u8]) -> bool {
        let (start, end) = self.selection_range();
        let chosen = end.min(self.text_base.text.len()).saturating_sub(start);
        if self.single_line() {
            // A limit of a single line counts characters.
            let Some(text) = single::accept(self.text_base.base.state, bytes) else {
                return false;
            };
            let text = if self.max_length > 0 {
                let all = &self.text_base.text;
                let kept = single::chars(all) - single::chars(&all[start..start + chosen]);
                single::shorten(&text, self.max_length.saturating_sub(kept))
            } else {
                &text
            };
            return !text.is_empty() && self.put(text);
        }
        if self.max_length > 0 && self.text_base.text.len() - chosen + bytes.len() > self.max_length {
            return false;
        }
        self.put(bytes)
    }

    fn put(&mut self, bytes: &[u8]) -> bool {
        self.delete_selection();
        let pos = self.cursor_pos.min(self.text_base.text.len());
        self.text_base.text.splice(pos..pos, bytes.iter().copied());
        self.cursor_pos = pos + bytes.len();
        self.sel_anchor = self.cursor_pos;
        self.ensure_cursor_visible();
        self.text_base.base.mark_dirty();
        true
    }

    fn single_line(&self) -> bool {
        single::is(self.text_base.base.state)
    }

    /// Physical distance of the first line from the upper edge.
    fn pad_y(&self) -> i32 {
        if self.aligned() {
            0
        } else if self.single_line() {
            let font_size = crate::draw::scale_font(self.font_size()) as i32;
            (crate::theme::scale(self.text_base.base.h) as i32 - font_size) / 2
        } else {
            crate::theme::scale_i32(6)
        }
    }

    fn line_x(&self, text: &[u8], font_size: u16) -> i32 {
        if self.single_line() {
            let pad = crate::theme::scale_i32(8);
            let state = self.text_base.base.state;
            let free = crate::theme::scale(self.text_base.base.w) as i32
                - 2 * pad - self.width(text, text.len(), font_size) as i32;
            return match state & 3 {
                single::CENTER if free > 0 => pad + free / 2,
                single::RIGHT if free > 0 => pad + free,
                _ => pad - self.shift_x,
            };
        }
        if !self.aligned() {
            return crate::theme::scale_i32(8);
        }
        let w = crate::theme::scale(self.text_base.base.w);
        let free = w.saturating_sub(self.width(text, text.len(), font_size));
        if self.text_base.base.state == 1 {
            (free / 2) as i32
        } else {
            free as i32
        }
    }

    // A transparent paragraph can sit above a nested image or a composition
    // surface whose actual background differs from the window theme.
    fn paragraph_ink(surface: &crate::draw::Surface, default: u32) -> u32 {
        if surface.clip_w == 0 || surface.clip_h == 0 || surface.pixels.is_null() {
            return default;
        }
        let x = surface.clip_x as u32 + surface.clip_w / 2;
        let y = surface.clip_y as u32 + surface.clip_h / 2;
        if x >= surface.width || y >= surface.height {
            return default;
        }
        // SAFETY: this pixel lies inside the active render buffer.
        let bg = unsafe {
            surface
                .pixels
                .add(y as usize * surface.width as usize + x as usize)
                .read()
        };
        let lightness = |c: u32| {
            ((54 * ((c >> 16) & 255) + 183 * ((c >> 8) & 255) + 19 * (c & 255)) / 256) as i32
        };
        let l = lightness(bg);
        if (lightness(default) - l).abs() >= 115 {
            default
        } else if l >= 128 {
            0xff161616
        } else {
            0xfffafafa
        }
    }

    fn line_count(&self) -> usize {
        self.rows().count()
    }

    /// Approximate line height from font size.
    fn line_height(&self) -> i32 {
        self.font_size() as i32 + 4
    }

    /// Total content height in pixels (saturating to avoid overflow).
    fn content_height(&self) -> i32 {
        (self.line_count() as i32).saturating_mul(self.line_height())
    }

    /// Maximum scroll offset.
    fn max_scroll(&self) -> i32 {
        if self.single_line() {
            return 0;
        }
        let ch = self.content_height();
        let vh = self.text_base.base.h as i32 + if self.aligned() { 4 } else { -12 };
        (ch - vh).max(0)
    }

    /// Auto-scroll to bottom (for output append use case).
    /// The area may have grown since `scroll_y` was set.
    fn scroll(&self) -> i32 {
        self.scroll_y.min(self.max_scroll())
    }

    pub fn scroll_to_bottom(&mut self) {
        self.scroll_y = self.max_scroll();
    }

    pub(crate) fn set_cursor_pos(&mut self, pos: usize) {
        self.cursor_pos = pos.min(self.text_base.text.len());
        self.sel_anchor = self.cursor_pos;
        self.ensure_cursor_visible();
        self.text_base.base.mark_dirty();
    }

    pub(crate) fn cursor_pos(&self) -> usize {
        self.cursor_pos.min(self.text_base.text.len())
    }

    pub(crate) fn set_selection(&mut self, start: usize, end: usize) {
        let len = self.text_base.text.len();
        self.sel_anchor = start.min(len);
        self.cursor_pos = end.min(len);
        self.ensure_cursor_visible();
        self.text_base.base.mark_dirty();
    }

    pub(crate) fn selection(&self) -> (usize, usize) {
        self.selection_range()
    }

    fn selection_range(&self) -> (usize, usize) {
        if self.cursor_pos <= self.sel_anchor {
            (self.cursor_pos, self.sel_anchor)
        } else {
            (self.sel_anchor, self.cursor_pos)
        }
    }

    fn has_selection(&self) -> bool {
        self.cursor_pos != self.sel_anchor
    }

    fn delete_selection(&mut self) -> bool {
        if !self.has_selection() {
            return false;
        }
        let (start, end) = self.selection_range();
        let end = end.min(self.text_base.text.len());
        let start = start.min(end);
        self.text_base.text.drain(start..end);
        self.cursor_pos = start;
        self.sel_anchor = start;
        self.ensure_cursor_visible();
        true
    }

    fn selected_bytes(&self) -> &[u8] {
        if !self.has_selection() {
            return &[];
        }
        let (start, end) = self.selection_range();
        let end = end.min(self.text_base.text.len());
        let start = start.min(end);
        &self.text_base.text[start..end]
    }

    fn pos_to_line_col(&self, pos: usize) -> (usize, usize) {
        let text = &self.text_base.text;
        let pos = pos.min(text.len());
        let mut current = (0, 0);
        for (i, (start, end)) in self.rows().enumerate() {
            if start > pos {
                break;
            }
            current = (i, chars(&text[start..pos.min(end)]));
            if pos < end {
                break;
            }
        }
        current
    }

    fn line_col_to_pos(&self, line: usize, col: usize) -> usize {
        let (start, end) = self.line_bounds(line);
        let line = &self.text_base.text[start..end];
        let mut at = 0;
        for _ in 0..col {
            at = next_char(line, at);
        }
        start + at.min(line.len())
    }

    fn line_bounds(&self, line: usize) -> (usize, usize) {
        let n = self.text_base.text.len();
        self.rows().nth(line).unwrap_or((n, n))
    }

    fn pixel_to_pos(&self, lx: i32, ly: i32) -> usize {
        let font_size = crate::draw::scale_font(self.font_size());
        let lh = font_size as i32 + crate::theme::scale_i32(4);
        let pad_y = self.pad_y();
        let rel_y = (ly - pad_y + crate::theme::scale_i32(self.scroll())).max(0);
        let line = (rel_y / lh).max(0) as usize;
        let line = line.min(self.line_count().saturating_sub(1));
        let (start, end) = self.line_bounds(line);
        let line_data = &self.text_base.text[start..end];
        let rel_x = (lx - self.line_x(line_data, font_size)).max(0);
        start + crate::text_hit::nearest(line_data, rel_x, |end| self.width(line_data, end, font_size))
    }

    fn ensure_cursor_visible(&mut self) {
        let font_size = crate::draw::scale_font(self.font_size());
        if self.single_line() {
            let text = &self.text_base.text;
            let view = crate::theme::scale(self.text_base.base.w) as i32 - 2 * crate::theme::scale_i32(8);
            let cursor = self.width(text, self.cursor_pos, font_size) as i32;
            let all = self.width(text, text.len(), font_size) as i32;
            self.shift_x = single::shift(self.shift_x, cursor, all, view);
            return;
        }
        let lh = font_size as i32 + crate::theme::scale_i32(4);
        let pad_y = self.pad_y();
        let (line, _) = self.pos_to_line_col(self.cursor_pos);
        let cursor_y = line as i32 * lh;
        let view_h = self.text_base.base.h as i32 - pad_y * 2;
        if cursor_y < self.scroll_y {
            self.scroll_y = cursor_y;
        } else if cursor_y + lh > self.scroll_y + view_h {
            self.scroll_y = cursor_y + lh - view_h;
        }
        self.scroll_y = self.scroll_y.clamp(0, self.max_scroll());
    }

    fn word_left(&self, pos: usize) -> usize {
        if pos == 0 {
            return 0;
        }
        let text = &self.text_base.text;
        let mut i = pos - 1;
        while i > 0 && !is_word_char(text[i]) {
            i -= 1;
        }
        while i > 0 && is_word_char(text[i - 1]) {
            i -= 1;
        }
        i
    }

    fn word_right(&self, pos: usize) -> usize {
        let text = &self.text_base.text;
        let len = text.len();
        if pos >= len {
            return len;
        }
        let mut i = pos;
        while i < len && is_word_char(text[i]) {
            i += 1;
        }
        while i < len && !is_word_char(text[i]) {
            i += 1;
        }
        i
    }

    pub(crate) fn select_all(&mut self) {
        self.sel_anchor = 0;
        self.cursor_pos = self.text_base.text.len();
        self.ensure_cursor_visible();
        self.text_base.base.mark_dirty();
    }
}

fn is_word_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80
}

/// Number of UTF-8 characters.
fn chars(text: &[u8]) -> usize {
    text.iter().filter(|b| *b & 0xC0 != 0x80).count()
}

impl Control for TextArea {
    fn base(&self) -> &ControlBase {
        &self.text_base.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.text_base.base
    }
    fn text_base(&self) -> Option<&crate::control::TextControlBase> {
        Some(&self.text_base)
    }
    fn text_base_mut(&mut self) -> Option<&mut crate::control::TextControlBase> {
        Some(&mut self.text_base)
    }
    fn kind(&self) -> ControlKind {
        ControlKind::TextArea
    }

    fn set_text(&mut self, t: &[u8]) {
        self.text_base.set_text(t);
        if self.aligned() {
            self.scroll_y = 0;
        } else {
            self.scroll_to_bottom();
        }
    }

    fn render(&self, surface: &crate::draw::Surface, ax: i32, ay: i32) {
        let b = &self.text_base.base;
        let p = crate::draw::scale_bounds(ax, ay, b.x, b.y, b.w, b.h);
        let (x, y, w, h) = (p.x, p.y, p.w, p.h);
        let bg = if b.color != 0 {
            b.color
        } else {
            crate::theme::colors().input_bg
        };
        let tc = crate::theme::colors();
        let corner = crate::theme::input_corner();
        let palette =
            crate::controls::chrome::flat_field_palette(bg, b.hovered, self.focused, b.disabled);

        // Match TextField when embedded in an author-painted surface.
        if !b.color_set || b.color >> 24 != 0 {
            if self.focused && !b.disabled {
                crate::controls::chrome::draw_focus(surface, x, y, w, h, corner, palette);
            }
            crate::controls::chrome::draw_surface(surface, x, y, w, h, corner, palette);
        }

        // Clip text to control bounds (physical)
        let clipped = if self.aligned() {
            surface.with_clip(x, y, w, h)
        } else {
            surface.with_clip(x + 2, y + 2, w.saturating_sub(4), h.saturating_sub(4))
        };
        let text_color = if self.text_base.text_style.text_color != 0 {
            self.text_base.text_style.text_color
        } else if self.aligned() && b.color_set && b.color >> 24 == 0 {
            Self::paragraph_ink(&clipped, tc.text)
        } else {
            tc.text
        };

        let font_id = self.text_base.text_style.font_id;
        let font_size = crate::draw::scale_font(self.font_size());
        let lh = font_size as i32 + crate::theme::scale_i32(4);
        let pad_y = self.pad_y();
        let scaled_scroll_y = crate::theme::scale_i32(self.scroll());
        let text = &self.text_base.text;

        let selection = if self.has_selection() {
            Some(self.selection_range())
        } else {
            None
        };

        // Render visible lines only
        if !text.is_empty() {
            let viewport_h = h as i32 - pad_y * 2;
            let first_vis = (scaled_scroll_y / lh).max(0) as usize;
            let last_vis = ((scaled_scroll_y + viewport_h) / lh + 1) as usize;

            for (line_idx, (line_start, i)) in self.rows().enumerate() {
                if line_idx >= first_vis && line_idx <= last_vis {
                    let line_y = y + pad_y + (line_idx as i32) * lh - scaled_scroll_y;
                    let line_data = &text[line_start..i];
                    let pad_x = self.line_x(line_data, font_size);
                    if let Some((sel_start, sel_end)) = selection {
                        let draw_start = sel_start.max(line_start).min(i);
                        let draw_end = sel_end.max(line_start).min(i);
                        if draw_start < draw_end
                            || (line_idx > first_vis && sel_start < line_start && sel_end > i)
                        {
                            let start_col = draw_start.saturating_sub(line_start);
                            let end_col = draw_end.saturating_sub(line_start);
                            let start_px = self.width(
                                line_data,
                                start_col.min(line_data.len()),
                                font_size,
                            ) as i32;
                            let end_px = self.width(
                                line_data,
                                end_col.min(line_data.len()),
                                font_size,
                            ) as i32;
                            let sel_x = x + pad_x + start_px;
                            let sel_w = (end_px - start_px).max(0) as u32;
                            if sel_w > 0 {
                                crate::draw::fill_rect(
                                    &clipped,
                                    sel_x,
                                    line_y,
                                    sel_w,
                                    font_size as u32,
                                    tc.accent & 0x60FFFFFF,
                                );
                            }
                        }
                    }
                    if !line_data.is_empty() {
                        let shown;
                        let line_data = if single::masked(b.state) {
                            shown = single::mask(line_data);
                            &shown[..]
                        } else {
                            line_data
                        };
                        crate::draw::draw_text_ex(
                            &clipped,
                            x + pad_x,
                            line_y,
                            text_color,
                            line_data,
                            font_id,
                            font_size,
                        );
                    }
                }
                if line_idx > last_vis {
                    break;
                }
            }
        }

        // Cursor
        if self.focused {
            let cpos = self.cursor_pos.min(text.len());
            let (cur_line, _) = self.pos_to_line_col(cpos);
            let (line_start, line_end) = self.line_bounds(cur_line);
            let pad_x = self.line_x(&text[line_start..line_end], font_size);
            let col_slice = &text[line_start..cpos.clamp(line_start, line_end)];
            let cx_offset =
                self.width(col_slice, col_slice.len(), font_size) as i32;
            let cy = y + pad_y + (cur_line as i32) * lh - scaled_scroll_y;
            let cursor_w = crate::theme::scale(2);
            crate::caret::draw(
                &clipped,
                x + pad_x + cx_offset,
                cy,
                cursor_w,
                font_size as u32,
                tc.accent,
            );
        }

        // Scrollbar
        let content_h = crate::theme::scale_i32(self.content_height());
        let view_h = h as i32 - crate::theme::scale_i32(4);
        if b.hovered && content_h > view_h && view_h > 4 && (!(self.aligned() || self.single_line()) || self.max_scroll() > 0) {
            let bar_w = crate::theme::scale(6);
            let bar_x = x + w as i32 - bar_w as i32 - crate::theme::scale_i32(2);
            let track_y = y + crate::theme::scale_i32(2);
            let track_h = view_h;
            let thumb_h = ((view_h as i64 * track_h as i64) / content_h as i64)
                .max(crate::theme::scale_i32(20) as i64) as i32;
            let max_scroll = crate::theme::scale_i32(self.max_scroll());
            let scroll_frac = if max_scroll > 0 {
                (scaled_scroll_y as i64 * (track_h - thumb_h) as i64 / max_scroll as i64) as i32
            } else {
                0
            };
            let thumb_y = track_y + scroll_frac.max(0).min(track_h - thumb_h);
            let thumb_r = crate::theme::scale(3);
            crate::draw::fill_rounded_rect(
                &clipped, bar_x, thumb_y, bar_w, thumb_h as u32, thumb_r, tc.scrollbar,
            );
        }
    }

    fn is_interactive(&self) -> bool {
        true
    }
    fn has_caret(&self) -> bool {
        true
    }

    fn accepts_focus(&self) -> bool {
        true
    }

    fn handle_mouse_down(&mut self, lx: i32, ly: i32, _button: u32) -> EventResponse {
        let pos = self.pixel_to_pos(lx, ly);
        self.cursor_pos = pos;
        self.sel_anchor = pos;
        self.dragging = true;
        self.ensure_cursor_visible();
        self.text_base.base.mark_dirty();
        EventResponse::CONSUMED
    }

    fn handle_mouse_move(&mut self, lx: i32, ly: i32) -> EventResponse {
        if !self.dragging {
            return EventResponse::IGNORED;
        }
        self.cursor_pos = self.pixel_to_pos(lx, ly);
        self.ensure_cursor_visible();
        self.text_base.base.mark_dirty();
        EventResponse::CONSUMED
    }

    fn handle_mouse_up(&mut self, _lx: i32, _ly: i32, _button: u32) -> EventResponse {
        self.dragging = false;
        EventResponse::CONSUMED
    }

    fn handle_click(&mut self, _lx: i32, _ly: i32, _button: u32) -> EventResponse {
        self.text_base.base.mark_dirty();
        EventResponse::CONSUMED
    }

    fn handle_double_click(&mut self, lx: i32, ly: i32, _button: u32) -> EventResponse {
        let pos = self.pixel_to_pos(lx, ly);
        let text = &self.text_base.text;
        if text.is_empty() {
            return EventResponse::CONSUMED;
        }
        let pos = pos.min(text.len().saturating_sub(1));
        let mut start = pos;
        while start > 0 && is_word_char(text[start - 1]) {
            start -= 1;
        }
        let mut end = pos;
        while end < text.len() && is_word_char(text[end]) {
            end += 1;
        }
        if start == end && pos < text.len() {
            end = pos + 1;
            start = pos;
        }
        self.sel_anchor = start;
        self.cursor_pos = end;
        self.ensure_cursor_visible();
        self.text_base.base.mark_dirty();
        EventResponse::CONSUMED
    }

    fn handle_triple_click(&mut self, _lx: i32, _ly: i32, _button: u32) -> EventResponse {
        self.select_all();
        EventResponse::CONSUMED
    }

    fn handle_key_down(&mut self, keycode: u32, char_code: u32, modifiers: u32) -> EventResponse {
        use crate::control::*;
        let shift = modifiers & MOD_SHIFT != 0;
        let ctrl = modifiers & MOD_CTRL != 0;

        if ctrl && (char_code == b'a' as u32 || char_code == b'A' as u32) {
            self.select_all();
            return EventResponse::CONSUMED;
        }

        if ctrl && (char_code == b'c' as u32 || char_code == b'C' as u32) {
            if self.has_selection() && !single::masked(self.text_base.base.state) {
                let bytes = self.selected_bytes().to_vec();
                crate::compositor::clipboard_set(&bytes);
            }
            return EventResponse::CONSUMED;
        }

        if ctrl && (char_code == b'x' as u32 || char_code == b'X' as u32) {
            if self.read_only || single::masked(self.text_base.base.state) {
                return EventResponse::CONSUMED;
            }
            if self.has_selection() {
                let bytes = self.selected_bytes().to_vec();
                crate::compositor::clipboard_set(&bytes);
                self.delete_selection();
                self.text_base.base.mark_dirty();
                return EventResponse::CHANGED;
            }
            return EventResponse::CONSUMED;
        }

        if ctrl && (char_code == b'v' as u32 || char_code == b'V' as u32) {
            if self.read_only {
                return EventResponse::CONSUMED;
            }
            if let Some(clip) = crate::compositor::clipboard_get() {
                let filtered: alloc::vec::Vec<u8> = clip
                    .into_iter()
                    .filter(|&b| b == b'\n' || b >= 0x20 || b >= 0x80)
                    .collect();
                let (start, end) = self.selection_range();
                let mut length = filtered.len();
                if self.max_length > 0 && !self.single_line() {
                    let rest = self.text_base.text.len().saturating_sub(end - start);
                    length = length.min(self.max_length.saturating_sub(rest));
                    // Not half of a character.
                    while length > 0 && length < filtered.len() && filtered[length] & 0xC0 == 0x80 {
                        length -= 1;
                    }
                }
                if length > 0 && self.insert(&filtered[..length]) {
                    return EventResponse::CHANGED;
                }
            }
            return EventResponse::CONSUMED;
        }

        let page = matches!(keycode, KEY_PAGE_UP | KEY_PAGE_DOWN) && !self.single_line();
        if page || ctrl && matches!(keycode, KEY_HOME | KEY_END) {
            if page {
                let lh = self.line_height().max(1);
                let step = (self.text_base.base.h as i32 / lh - 2).max(1);
                let (line, col) = self.pos_to_line_col(self.cursor_pos);
                let last = self.line_count().saturating_sub(1);
                let (line, move_by) = if keycode == KEY_PAGE_UP {
                    (line.saturating_sub(step as usize), -step)
                } else {
                    ((line + step as usize).min(last), step)
                };
                self.cursor_pos = self.line_col_to_pos(line, col);
                // The text moves too, not only the cursor within the view.
                self.scroll_y = (self.scroll_y + move_by * lh).clamp(0, self.max_scroll());
            } else {
                self.cursor_pos = if keycode == KEY_HOME { 0 } else { self.text_base.text.len() };
            }
            if !shift {
                self.sel_anchor = self.cursor_pos;
            }
            self.ensure_cursor_visible();
            self.text_base.base.mark_dirty();
            return EventResponse::CONSUMED;
        }

        if shift
            && matches!(
                keycode,
                KEY_LEFT | KEY_RIGHT | KEY_UP | KEY_DOWN | KEY_HOME | KEY_END
            )
        {
            if !self.has_selection() {
                self.sel_anchor = self.cursor_pos;
            }
            match keycode {
                KEY_LEFT => {
                    if ctrl {
                        self.cursor_pos = self.word_left(self.cursor_pos);
                    } else if self.cursor_pos > 0 {
                        self.cursor_pos = previous_char(&self.text_base.text, self.cursor_pos);
                    }
                }
                KEY_RIGHT => {
                    if ctrl {
                        self.cursor_pos = self.word_right(self.cursor_pos);
                    } else if self.cursor_pos < self.text_base.text.len() {
                        self.cursor_pos = next_char(&self.text_base.text, self.cursor_pos);
                    }
                }
                KEY_UP => {
                    let (line, col) = self.pos_to_line_col(self.cursor_pos);
                    if line > 0 {
                        self.cursor_pos = self.line_col_to_pos(line - 1, col);
                    }
                }
                KEY_DOWN => {
                    let (line, col) = self.pos_to_line_col(self.cursor_pos);
                    if line + 1 < self.line_count() {
                        self.cursor_pos = self.line_col_to_pos(line + 1, col);
                    }
                }
                KEY_HOME => {
                    let (line, _) = self.pos_to_line_col(self.cursor_pos);
                    let (start, _) = self.line_bounds(line);
                    self.cursor_pos = start;
                }
                KEY_END => {
                    let (line, _) = self.pos_to_line_col(self.cursor_pos);
                    let (_, end) = self.line_bounds(line);
                    self.cursor_pos = end;
                }
                _ => {}
            }
            self.ensure_cursor_visible();
            self.text_base.base.mark_dirty();
            return EventResponse::CONSUMED;
        }

        // Let the window handle shortcuts such as Ctrl+S and Alt+S before
        // inserting a literal "s". Preserve Ctrl+Alt keyboard layout input.
        const MOD_ALT: u32 = 4;
        let alt = modifiers & MOD_ALT != 0;
        let typed = char::from_u32(char_code).filter(|c| !c.is_control());
        if ctrl != alt && typed.is_some() {
            return EventResponse::IGNORED;
        }

        if let Some(c) = typed {
            if self.read_only || !self.insert(c.encode_utf8(&mut [0; 4]).as_bytes()) {
                return EventResponse::CONSUMED;
            }
            EventResponse::CHANGED
        } else if keycode == KEY_ENTER {
            if self.single_line() {
                // Not for the text: the window may have a default button.
                return EventResponse::IGNORED;
            }
            if self.read_only || !self.insert(b"\n") {
                return EventResponse::CONSUMED;
            }
            EventResponse::CHANGED
        } else if keycode == KEY_BACKSPACE {
            if self.read_only {
                return EventResponse::CONSUMED;
            }
            if self.has_selection() {
                self.delete_selection();
                self.text_base.base.mark_dirty();
                return EventResponse::CHANGED;
            }
            if self.cursor_pos > 0 && !self.text_base.text.is_empty() {
                let end = self.cursor_pos.min(self.text_base.text.len());
                self.cursor_pos = previous_char(&self.text_base.text, end);
                self.text_base.text.drain(self.cursor_pos..end);
                self.sel_anchor = self.cursor_pos;
                self.ensure_cursor_visible();
                EventResponse::CHANGED
            } else {
                EventResponse::CONSUMED
            }
        } else if keycode == KEY_DELETE {
            if self.read_only {
                return EventResponse::CONSUMED;
            }
            if self.has_selection() {
                self.delete_selection();
                self.text_base.base.mark_dirty();
                return EventResponse::CHANGED;
            }
            if self.cursor_pos < self.text_base.text.len() {
                let end = next_char(&self.text_base.text, self.cursor_pos);
                self.text_base.text.drain(self.cursor_pos..end);
                self.sel_anchor = self.cursor_pos;
                self.ensure_cursor_visible();
                EventResponse::CHANGED
            } else {
                EventResponse::CONSUMED
            }
        } else if keycode == KEY_LEFT {
            if ctrl {
                self.cursor_pos = self.word_left(self.cursor_pos);
            } else if !shift && self.has_selection() {
                let (start, _) = self.selection_range();
                self.cursor_pos = start;
            } else if self.cursor_pos > 0 {
                self.cursor_pos = previous_char(&self.text_base.text, self.cursor_pos);
            }
            if !shift {
                self.sel_anchor = self.cursor_pos;
            }
            self.ensure_cursor_visible();
            self.text_base.base.mark_dirty();
            EventResponse::CONSUMED
        } else if keycode == KEY_RIGHT {
            if ctrl {
                self.cursor_pos = self.word_right(self.cursor_pos);
            } else if !shift && self.has_selection() {
                let (_, end) = self.selection_range();
                self.cursor_pos = end;
            } else if self.cursor_pos < self.text_base.text.len() {
                self.cursor_pos = next_char(&self.text_base.text, self.cursor_pos);
            }
            if !shift {
                self.sel_anchor = self.cursor_pos;
            }
            self.ensure_cursor_visible();
            self.text_base.base.mark_dirty();
            EventResponse::CONSUMED
        } else if keycode == KEY_UP {
            let (line, col) = self.pos_to_line_col(self.cursor_pos);
            if line > 0 {
                self.cursor_pos = self.line_col_to_pos(line - 1, col);
            }
            if !shift {
                self.sel_anchor = self.cursor_pos;
            }
            self.ensure_cursor_visible();
            self.text_base.base.mark_dirty();
            EventResponse::CONSUMED
        } else if keycode == KEY_DOWN {
            let (line, col) = self.pos_to_line_col(self.cursor_pos);
            if line + 1 < self.line_count() {
                self.cursor_pos = self.line_col_to_pos(line + 1, col);
            }
            if !shift {
                self.sel_anchor = self.cursor_pos;
            }
            self.ensure_cursor_visible();
            self.text_base.base.mark_dirty();
            EventResponse::CONSUMED
        } else if keycode == KEY_HOME {
            let (line, _) = self.pos_to_line_col(self.cursor_pos);
            let (start, _) = self.line_bounds(line);
            self.cursor_pos = start;
            if !shift {
                self.sel_anchor = self.cursor_pos;
            }
            self.ensure_cursor_visible();
            self.text_base.base.mark_dirty();
            EventResponse::CONSUMED
        } else if keycode == KEY_END {
            let (line, _) = self.pos_to_line_col(self.cursor_pos);
            let (_, end) = self.line_bounds(line);
            self.cursor_pos = end;
            if !shift {
                self.sel_anchor = self.cursor_pos;
            }
            self.ensure_cursor_visible();
            self.text_base.base.mark_dirty();
            EventResponse::CONSUMED
        } else {
            EventResponse::IGNORED
        }
    }

    fn handle_scroll(&mut self, delta: i32) -> EventResponse {
        let lh = self.line_height();
        self.scroll_y = (self.scroll_y - delta * lh).clamp(0, self.max_scroll());
        self.text_base.base.mark_dirty();
        EventResponse::CONSUMED
    }

    fn handle_focus(&mut self) {
        self.focused = true;
        self.text_base.base.focused = true;
        self.text_base.base.mark_dirty();
        self.ensure_cursor_visible();
    }

    fn handle_blur(&mut self) {
        self.focused = false;
        self.text_base.base.focused = false;
        self.dragging = false;
        if !self.keeps_selection {
            self.sel_anchor = self.cursor_pos;
        }
        self.text_base.base.mark_dirty();
    }
}
