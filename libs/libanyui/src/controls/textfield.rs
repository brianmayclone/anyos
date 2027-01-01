use crate::control::{
    prepare_render, Control, ControlBase, ControlKind, EventResponse, TextControlBase,
};
use alloc::vec::Vec;

pub struct TextField {
    pub(crate) text_base: TextControlBase,
    pub(crate) cursor_pos: usize,
    pub(crate) read_only: bool,
    pub(crate) focused: bool,
    pub(crate) password_mode: bool,
    pub(crate) capture_tab: bool,
    pub(crate) placeholder: Vec<u8>,
    /// How far a task has come, behind the text.
    pub(crate) progress: super::field_progress::FieldProgress,

    /// Optional prefix icon code (rendered at left edge).
    pub(crate) prefix_icon: Option<u32>,
    /// Optional postfix icon code (rendered at right edge).
    pub(crate) postfix_icon: Option<u32>,
    /// Width reserved for prefix area in pixels.
    pub(crate) prefix_width: u32,
    /// Width reserved for postfix area in pixels.
    pub(crate) postfix_width: u32,

    /// Horizontal scroll offset (pixels) for long text.
    scroll_x: i32,
    pub(crate) wrap_lines: u32,
    /// Selection anchor (byte offset). If != cursor_pos, text is selected.
    sel_anchor: usize,
    /// Whether a mouse drag selection is in progress.
    dragging: bool,
    /// Maximum text length in bytes (0 = unlimited).
    pub(crate) max_length: usize,
}

impl TextField {
    pub fn new(text_base: TextControlBase) -> Self {
        Self {
            text_base,
            cursor_pos: 0,
            read_only: false,
            focused: false,
            password_mode: false,
            capture_tab: false,
            placeholder: Vec::new(),
            progress: Default::default(),
            prefix_icon: None,
            postfix_icon: None,
            prefix_width: 28,
            postfix_width: 28,
            scroll_x: 0,
            wrap_lines: 1,
            sel_anchor: 0,
            dragging: false,
            max_length: 0,
        }
    }

    pub(crate) fn insert_char(&mut self, ch: char) -> bool {
        let (start, end) = self.selection_range();
        if ch.is_control() || self.read_only
            || (self.max_length > 0
                && self.text_base.text.len().saturating_sub(end - start) + ch.len_utf8()
                    > self.max_length)
        {
            return false;
        }
        self.delete_selection();
        let pos = self.cursor_pos.min(self.text_base.text.len());
        let mut utf8 = [0; 4];
        for (i, &byte) in ch.encode_utf8(&mut utf8).as_bytes().iter().enumerate() {
            self.text_base.text.insert(pos + i, byte);
        }
        self.cursor_pos = pos + ch.len_utf8();
        self.sel_anchor = self.cursor_pos;
        self.ensure_cursor_visible();
        true
    }

    pub(crate) fn captures_tab(&self) -> bool {
        self.capture_tab && self.get_event_callback(crate::control::EVENT_KEY).is_some()
    }

    pub(crate) fn select_all(&mut self) {
        self.sel_anchor = 0;
        self.cursor_pos = self.text_base.text.len();
        self.ensure_cursor_visible();
        self.text_base.base.mark_dirty();
    }

    pub(crate) fn set_cursor_pos(&mut self, pos: usize) {
        let pos = floor_boundary(&self.text_base.text, pos);
        self.cursor_pos = pos;
        self.sel_anchor = pos;
        self.ensure_cursor_visible();
        self.text_base.base.mark_dirty();
    }

    pub(crate) fn cursor_pos(&self) -> usize {
        self.cursor_pos.min(self.text_base.text.len())
    }

    pub(crate) fn set_selection(&mut self, start: usize, end: usize) {
        self.sel_anchor = floor_boundary(&self.text_base.text, start);
        self.cursor_pos = floor_boundary(&self.text_base.text, end);
        self.ensure_cursor_visible();
        self.text_base.base.mark_dirty();
    }

    pub(crate) fn selection(&self) -> (usize, usize) {
        self.selection_range()
    }

    /// Extra insets of a field with its own shape, such as a rounded capsule.
    fn insets(&self) -> (i32, i32) {
        let b = &self.text_base.base;
        if b.style.radius == 0 {
            (0, 0)
        } else {
            (b.padding.left, b.padding.right)
        }
    }

    /// Left edge of the text area (after prefix).
    fn text_area_left(&self) -> i32 {
        self.insets().0 + if self.prefix_icon.is_some() {
            self.prefix_width as i32
        } else {
            8
        }
    }

    /// Right edge of the text area (before postfix), relative to control width.
    fn text_area_right(&self) -> i32 {
        let w = self.text_base.base.w as i32;
        if self.postfix_icon.is_some() {
            w - self.postfix_width as i32
        } else {
            w - 8 - self.insets().1
        }
    }

    /// Visible text width in pixels.
    fn text_area_width(&self) -> i32 {
        self.text_area_right() - self.text_area_left()
    }

    // Public editing positions are byte offsets. A masked field renders
    // one dot per Unicode scalar, regardless of its UTF-8 length.
    fn display_offset(&self, pos: usize) -> usize {
        let text = &self.text_base.text;
        let pos = floor_boundary(text, pos);
        if self.password_mode {
            text[..pos].iter().filter(|&&b| b & 0xc0 != 0x80).count() * MASK.len()
        } else {
            pos
        }
    }

    fn display_text(&self) -> Vec<u8> {
        if self.password_mode {
            MASK.repeat(self.display_offset(self.text_base.text.len()) / MASK.len())
        } else {
            self.text_base.text.clone()
        }
    }

    /// Returns (sel_start, sel_end) sorted.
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

    /// Delete selected text and collapse cursor.
    fn delete_selection(&mut self) {
        if !self.has_selection() {
            return;
        }
        let (start, end) = self.selection_range();
        let end = end.min(self.text_base.text.len());
        let start = start.min(end);
        self.text_base.text.drain(start..end);
        self.cursor_pos = start;
        self.sel_anchor = start;
    }

    /// Get selected text as bytes.
    fn selected_bytes(&self) -> &[u8] {
        if !self.has_selection() {
            return &[];
        }
        let (start, end) = self.selection_range();
        let end = end.min(self.text_base.text.len());
        let start = start.min(end);
        &self.text_base.text[start..end]
    }

    /// Ensure cursor is visible by adjusting scroll_x.
    fn ensure_cursor_visible(&mut self) {
        if self.wrap_lines > 1 && !self.password_mode {
            self.scroll_x = 0;
            return;
        }
        let fs = self.text_base.text_style.font_size;
        let display = self.display_text();
        let cursor = self.display_offset(self.cursor_pos);
        let cursor_px = crate::draw::text_width_n_at(&display, cursor, fs) as i32;
        let area_w = self.text_area_width();

        // Scroll right if cursor is past the visible area.
        if cursor_px - self.scroll_x > area_w {
            self.scroll_x = cursor_px - area_w;
        }
        // Scroll left if cursor is before the visible area.
        if cursor_px - self.scroll_x < 0 {
            self.scroll_x = cursor_px;
        }
        // Don't scroll past zero.
        if self.scroll_x < 0 {
            self.scroll_x = 0;
        }
    }

    /// The stored offset may stem from a narrower field, for example from
    /// before the first layout. Never leave room free that the text needs.
    pub(crate) fn visible_scroll(&self) -> i32 {
        if self.scroll_x == 0 {
            return 0;
        }
        let fs = self.text_base.text_style.font_size;
        let display = self.display_text();
        let width = crate::draw::text_width_n_at(&display, display.len(), fs) as i32;
        self.scroll_x.min((width - self.text_area_width()).max(0))
    }

    pub(crate) fn lines(&self) -> (Vec<(usize, usize)>, usize, u32) {
        let font = self.text_base.text_style.font_size;
        let width = (self.text_area_right() - self.text_area_left() - 3).max(1) as u32;
        let bytes = &self.text_base.text;
        let mut lines = Vec::new();
        let mut a = 0;
        loop {
            let mut end = a;
            let mut space = a;
            while end < bytes.len() {
                let next = next_boundary(bytes, end);
                if end > a && crate::draw::text_width_n_at(&bytes[a..next], next - a, font) > width
                {
                    if space > a {
                        end = space;
                    }
                    break;
                }
                if bytes[end].is_ascii_whitespace() {
                    space = next;
                }
                end = next;
            }
            lines.push((a, end));
            a = end;
            if a == bytes.len() {
                break;
            }
        }
        let cursor = lines
            .iter()
            .rposition(|&(a, _)| a <= self.cursor_pos)
            .unwrap_or(0);
        let start = (cursor + 1).saturating_sub(self.wrap_lines as usize);
        (lines, start, font as u32 + 5)
    }

    /// Convert a local x coordinate (relative to control) to a byte position.
    fn x_to_pos(&self, local_x: i32, local_y: i32) -> usize {
        if self.wrap_lines > 1 && !self.password_mode {
            let (lines, start, step) = self.lines();
            let index = start + local_y.saturating_sub(10).max(0) as usize / step as usize;
            let &(a, b) = lines.get(index).unwrap_or(lines.last().unwrap());
            let bytes = &self.text_base.text[a..b];
            return a + floor_boundary(
                bytes,
                crate::draw::text_hit_test(
                    bytes,
                    local_x - self.text_area_left(),
                    self.text_base.text_style.font_size,
                ),
            );
        }
        let fs = self.text_base.text_style.font_size;
        let display = self.display_text();
        let text_local_x = local_x - self.text_area_left() + self.visible_scroll();
        let hit = crate::draw::text_hit_test(&display, text_local_x, fs);
        let text = &self.text_base.text;
        if self.password_mode {
            text.iter().enumerate().filter(|(_, b)| **b & 0xc0 != 0x80)
                .nth(hit / MASK.len()).map_or(text.len(), |(pos, _)| pos)
        } else {
            floor_boundary(text, hit)
        }
    }

    /// Find the start of the previous word boundary.
    fn word_left(&self, pos: usize) -> usize {
        if pos == 0 {
            return 0;
        }
        let text = &self.text_base.text;
        let mut i = pos - 1;
        // Skip whitespace/punctuation.
        while i > 0 && !is_word_char(text[i]) {
            i -= 1;
        }
        // Skip word characters.
        while i > 0 && is_word_char(text[i - 1]) {
            i -= 1;
        }
        i
    }

    /// Find the end of the next word boundary.
    fn word_right(&self, pos: usize) -> usize {
        let text = &self.text_base.text;
        let len = text.len();
        if pos >= len {
            return len;
        }
        let mut i = pos;
        // Skip word characters.
        while i < len && is_word_char(text[i]) {
            i += 1;
        }
        // Skip whitespace/punctuation.
        while i < len && !is_word_char(text[i]) {
            i += 1;
        }
        i
    }
}

/// What of the clipboard fits into a field of one line
pub(super) fn one_line(clip: &[u8]) -> alloc::string::String {
    let text = core::str::from_utf8(clip).unwrap_or("");
    text.chars().filter(|ch| !ch.is_control()).collect()
}

/// The character of a key press without Ctrl
pub(super) fn typed(char_code: u32, ctrl: bool) -> Option<char> {
    char::from_u32(char_code).filter(|ch| !ctrl && !ch.is_control())
}

/// Shown for every character of a password.
const MASK: &[u8] = "•".as_bytes();

pub(super) fn floor_boundary(bytes: &[u8], pos: usize) -> usize {
    let mut i = pos.min(bytes.len());
    while i > 0 && i < bytes.len() && bytes[i] & 0xc0 == 0x80 {
        i -= 1;
    }
    i
}

pub(super) fn next_boundary(bytes: &[u8], pos: usize) -> usize {
    let mut i = pos.saturating_add(1).min(bytes.len());
    while i < bytes.len() && bytes[i] & 0xc0 == 0x80 {
        i += 1;
    }
    i
}

fn is_word_char(b: u8) -> bool {
    b >= 0x80 || b.is_ascii_alphanumeric() || b == b'_'
}

impl Control for TextField {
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
        ControlKind::TextField
    }

    fn advance_motion(&mut self, now: u32) -> crate::motion::Step {
        self.progress.advance(now)
    }

    fn render(&self, surface: &crate::draw::Surface, ax: i32, ay: i32) {
        let b = &self.text_base.base;
        let ctx = prepare_render(b, ax, ay);
        let (x, y, w, h) = (ctx.x, ctx.y, ctx.w, ctx.h);
        let tc = crate::theme::colors();
        let corner = crate::theme::input_corner();

        let custom = b.color;
        let mut palette = crate::controls::chrome::flat_field_palette(
            custom,
            ctx.hovered,
            self.focused,
            ctx.disabled,
        );
        if b.style.border != 0 {
            palette.border = b.style.border;
            palette.focus_ring = b.style.border;
            palette.focus_glow = 0;
        }
        if b.style.accent != 0 {
            palette.focus_ring = b.style.accent;
            palette.focus_glow = crate::theme::with_alpha(b.style.accent, 72);
        }
        // An explicitly transparent field is embedded in a surface drawn
        // by its parent. The caret and selection still indicate focus.
        if b.style.radius != 0 {
            // Translucent capsule: fill and edge must not add up, or the
            // surface behind it turns milky.
            let radius = crate::theme::scale(b.style.radius).min(w.min(h) / 2);
            let edge = if self.focused && !ctx.disabled { palette.focus_ring } else { palette.border };
            crate::draw::fill_rounded_rect(surface, x, y, w, h, radius, custom);
            crate::draw::draw_rounded_border(surface, x, y, w, h, radius, edge);
        } else if !b.color_set || custom >> 24 != 0 {
            if self.focused && !ctx.disabled {
                crate::controls::chrome::draw_focus(surface, x, y, w, h, corner, palette);
            }
            crate::controls::chrome::draw_surface(surface, x, y, w, h, corner, palette);
        }

        // Inside the edge, so that the field keeps its outline.
        let edge = crate::theme::scale(1).max(1);
        let (inner_w, inner_h) = (w.saturating_sub(2 * edge), h.saturating_sub(2 * edge));
        let radius = if b.style.radius != 0 { crate::theme::scale(b.style.radius) } else { corner };
        let radius = radius.saturating_sub(edge).min(inner_h / 2);
        let accent = if b.style.accent != 0 { b.style.accent } else { tc.accent };
        self.progress.draw(surface, (x + edge as i32, y + edge as i32, inner_w, inner_h), radius, accent);

        // Prefix icon placeholder (scaled)
        let icon_sz = crate::theme::scale(12);
        let icon_r = crate::theme::scale(6);
        let icon_pad = crate::theme::scale_i32(8);
        if let Some(_icon) = self.prefix_icon {
            crate::draw::fill_rounded_rect(
                surface,
                x + icon_pad,
                y + (h as i32 - icon_sz as i32) / 2,
                icon_sz,
                icon_sz,
                icon_r,
                tc.text_secondary,
            );
        }

        // Postfix icon placeholder (scaled)
        if let Some(_icon) = self.postfix_icon {
            let pw = crate::theme::scale_i32(self.postfix_width as i32);
            let px = x + w as i32 - pw + icon_pad;
            crate::draw::fill_rounded_rect(
                surface,
                px,
                y + (h as i32 - icon_sz as i32) / 2,
                icon_sz,
                icon_sz,
                icon_r,
                tc.text_secondary,
            );
        }

        // Text area — clip to the text region to prevent overflow.
        let text_left = crate::theme::scale_i32(self.text_area_left());
        let text_right = crate::theme::scale_i32(self.text_area_right());
        let area_w = (text_right - text_left).max(0) as u32;
        let clipped = surface.with_clip(x + text_left, y, area_w, h);

        let text_color = if ctx.disabled {
            tc.text_disabled
        } else {
            self.text_base.effective_text_color()
        };
        let accent = if b.style.accent != 0 {
            b.style.accent
        } else {
            tc.accent
        };
        let font_size = crate::draw::scale_font(self.text_base.text_style.font_size);
        let text_y = crate::draw::caption_y(y, h, 0, font_size);
        let scaled_scroll_x = crate::theme::scale_i32(self.visible_scroll());
        let text_x = x + text_left - scaled_scroll_x;

        if self.wrap_lines > 1 && !self.password_mode && !self.text_base.text.is_empty() {
            let (lines, start, step) = self.lines();
            let (left, right) = self.selection_range();
            for (i, &(a, b)) in lines
                .iter()
                .skip(start)
                .take(self.wrap_lines as usize)
                .enumerate()
            {
                let bytes = &self.text_base.text[a..b];
                let pos = |n: usize| {
                    x + text_left
                        + crate::draw::text_width_n_at(bytes, n.clamp(a, b) - a, font_size) as i32
                };
                let top = y + crate::theme::scale_i32(10 + (i as u32 * step) as i32);
                if self.focused && left < b && right > a && left != right {
                    crate::draw::fill_rect(
                        &clipped,
                        pos(left),
                        top,
                        (pos(right) - pos(left)).max(0) as u32,
                        font_size as u32 + 3,
                        crate::theme::with_alpha(accent, 95),
                    );
                }
                crate::draw::draw_text_sized(
                    &clipped,
                    x + text_left,
                    top,
                    text_color,
                    bytes,
                    font_size,
                );
                if self.focused
                    && self.cursor_pos >= a
                    && (self.cursor_pos < b || b == self.text_base.text.len())
                {
                    crate::caret::draw(
                        &clipped,
                        pos(self.cursor_pos),
                        top,
                        crate::theme::scale(2),
                        font_size as u32 + 3,
                        accent,
                    );
                }
            }
            return;
        }
        if self.text_base.text.is_empty() && !self.placeholder.is_empty() {
            crate::controls::chrome::draw_placeholder(
                &clipped,
                x + text_left,
                text_y,
                if b.style.inactive_text != 0 { b.style.inactive_text } else { tc.text_secondary },
                &self.placeholder,
                font_size,
                area_w,
            );
        } else {
            let display = self.display_text();

            // Draw selection highlight.
            if self.has_selection() && self.focused {
                let (sel_start, sel_end) = self.selection_range();
                let start_px =
                    crate::draw::text_width_n_at(&display, self.display_offset(sel_start), font_size)
                        as i32;
                let end_px =
                    crate::draw::text_width_n_at(&display, self.display_offset(sel_end), font_size)
                        as i32;
                let sel_x = text_x + start_px;
                let sel_w = (end_px - start_px).max(0) as u32;
                let sel_pad = crate::theme::scale_i32(3);
                let sel_h = if h > (sel_pad as u32 * 2) {
                    h - sel_pad as u32 * 2
                } else {
                    1
                };
                crate::draw::fill_rect(
                    &clipped,
                    sel_x,
                    y + sel_pad,
                    sel_w,
                    sel_h,
                    accent & 0x60FFFFFF,
                );
            }

            // Draw text.
            crate::draw::draw_text_sized(&clipped, text_x, text_y, text_color, &display, font_size);
        }

        // Cursor, also in front of the placeholder of an empty field.
        if self.focused {
            let display = self.display_text();
            let cursor = self.display_offset(self.cursor_pos);
            let cursor_px = crate::draw::text_width_n_at(&display, cursor, font_size) as i32;
            let cx = text_x + cursor_px;
            let cursor_w = crate::theme::scale(2);
            let cursor_h =
                (font_size as u32 + crate::theme::scale(4)).min(h.saturating_sub(2).max(1));
            let cursor_y = y + ((h as i32 - cursor_h as i32) / 2).max(0);
            crate::caret::draw(&clipped, cx, cursor_y, cursor_w, cursor_h, accent);
        }
    }

    fn is_interactive(&self) -> bool {
        !self.text_base.base.disabled
    }
    fn has_caret(&self) -> bool {
        true
    }

    fn accepts_focus(&self) -> bool {
        !self.text_base.base.disabled
    }

    fn handle_mouse_down(&mut self, lx: i32, _ly: i32, _button: u32) -> EventResponse {
        let pos = self.x_to_pos(lx, _ly);
        self.cursor_pos = pos;
        self.sel_anchor = pos;
        self.dragging = true;
        self.ensure_cursor_visible();
        EventResponse::CONSUMED
    }

    fn handle_mouse_move(&mut self, lx: i32, _ly: i32) -> EventResponse {
        if !self.dragging {
            return EventResponse::IGNORED;
        }
        let pos = self.x_to_pos(lx, _ly);
        self.cursor_pos = pos;
        self.ensure_cursor_visible();
        EventResponse::CONSUMED
    }

    fn handle_mouse_up(&mut self, _lx: i32, _ly: i32, _button: u32) -> EventResponse {
        self.dragging = false;
        EventResponse::CONSUMED
    }

    fn handle_click(&mut self, _lx: i32, _ly: i32, _button: u32) -> EventResponse {
        // Click-to-position is handled in handle_mouse_down.
        EventResponse::CONSUMED
    }

    fn handle_double_click(&mut self, lx: i32, _ly: i32, _button: u32) -> EventResponse {
        // Select the word under cursor.
        let pos = self.x_to_pos(lx, _ly);
        let text = &self.text_base.text;
        if text.is_empty() {
            return EventResponse::CONSUMED;
        }
        let pos = pos.min(text.len().saturating_sub(1));
        // Find word boundaries.
        let mut start = pos;
        while start > 0 && is_word_char(text[start - 1]) {
            start -= 1;
        }
        let mut end = pos;
        while end < text.len() && is_word_char(text[end]) {
            end += 1;
        }
        // If we clicked on a non-word char, select that single char.
        if start == end && pos < text.len() {
            end = pos + 1;
            start = pos;
        }
        self.sel_anchor = start;
        self.cursor_pos = end;
        self.ensure_cursor_visible();
        EventResponse::CONSUMED
    }

    fn handle_triple_click(&mut self, _lx: i32, _ly: i32, _button: u32) -> EventResponse {
        // Select all text.
        self.sel_anchor = 0;
        self.cursor_pos = self.text_base.text.len();
        self.ensure_cursor_visible();
        EventResponse::CONSUMED
    }

    fn handle_key_down(&mut self, keycode: u32, char_code: u32, modifiers: u32) -> EventResponse {
        use crate::control::*;
        let shift = modifiers & MOD_SHIFT != 0;
        let ctrl = modifiers & MOD_CTRL != 0;

        // Decide before focus traversal, even when more keys are already queued.
        if keycode == KEY_TAB && modifiers & !MOD_SHIFT == 0 && self.captures_tab() {
            return EventResponse::CONSUMED;
        }

        // Ctrl+A: select all.
        if ctrl && (char_code == b'a' as u32 || char_code == b'A' as u32) {
            self.sel_anchor = 0;
            self.cursor_pos = self.text_base.text.len();
            self.ensure_cursor_visible();
            return EventResponse::CONSUMED;
        }

        // Ctrl+C: copy selection to clipboard.
        if ctrl && (char_code == b'c' as u32 || char_code == b'C' as u32) {
            if self.has_selection() {
                let bytes = self.selected_bytes().to_vec();
                crate::compositor::clipboard_set(&bytes);
            }
            return EventResponse::CONSUMED;
        }

        // Ctrl+X: cut selection.
        if ctrl && (char_code == b'x' as u32 || char_code == b'X' as u32) {
            if self.read_only {
                return EventResponse::CONSUMED;
            }
            if self.has_selection() {
                let bytes = self.selected_bytes().to_vec();
                crate::compositor::clipboard_set(&bytes);
                self.delete_selection();
                self.ensure_cursor_visible();
                return EventResponse::CHANGED;
            }
            return EventResponse::CONSUMED;
        }

        // Ctrl+V: paste from clipboard.
        if ctrl && (char_code == b'v' as u32 || char_code == b'V' as u32) {
            if self.read_only {
                return EventResponse::CONSUMED;
            }
            if let Some(clip) = crate::compositor::clipboard_get() {
                let Ok(clip) = core::str::from_utf8(&clip) else {
                    return EventResponse::CONSUMED;
                };
                let (start, end) = self.selection_range();
                let retained = self.text_base.text.len().saturating_sub(end - start);
                let limit = if self.max_length == 0 {
                    clip.len()
                } else {
                    self.max_length.saturating_sub(retained)
                };
                // Validate and fit the replacement before changing the selection.
                let mut insert = alloc::string::String::new();
                for ch in clip.chars().filter(|ch| !ch.is_control()) {
                    if insert.len() + ch.len_utf8() > limit {
                        break;
                    }
                    insert.push(ch);
                }
                if !insert.is_empty() {
                    self.delete_selection();
                    let pos = self.cursor_pos.min(self.text_base.text.len());
                    self.text_base.text.splice(pos..pos, insert.bytes());
                    self.cursor_pos = pos + insert.len();
                    self.sel_anchor = self.cursor_pos;
                    self.ensure_cursor_visible();
                    return EventResponse::CHANGED;
                }
            }
            return EventResponse::CONSUMED;
        }

        // Printable character input.
        if let Some(ch) = typed(char_code, ctrl) {
            return if self.insert_char(ch) { EventResponse::CHANGED } else { EventResponse::CONSUMED };
        }

        if keycode == KEY_BACKSPACE {
            if self.read_only {
                return EventResponse::CONSUMED;
            }
            if self.has_selection() {
                self.delete_selection();
                self.ensure_cursor_visible();
                return EventResponse::CHANGED;
            }
            if self.cursor_pos > 0 && !self.text_base.text.is_empty() {
                let start = floor_boundary(&self.text_base.text, self.cursor_pos - 1);
                self.text_base.text.drain(start..self.cursor_pos);
                self.cursor_pos = start;
                self.sel_anchor = self.cursor_pos;
                self.ensure_cursor_visible();
                return EventResponse::CHANGED;
            }
            return EventResponse::CONSUMED;
        }

        if keycode == KEY_DELETE {
            if self.read_only {
                return EventResponse::CONSUMED;
            }
            if self.has_selection() {
                self.delete_selection();
                self.ensure_cursor_visible();
                return EventResponse::CHANGED;
            }
            if self.cursor_pos < self.text_base.text.len() {
                let end = next_boundary(&self.text_base.text, self.cursor_pos);
                self.text_base.text.drain(self.cursor_pos..end);
                self.sel_anchor = self.cursor_pos;
                self.ensure_cursor_visible();
                return EventResponse::CHANGED;
            }
            return EventResponse::CONSUMED;
        }

        if keycode == KEY_LEFT {
            if ctrl {
                // Word left.
                self.cursor_pos = self.word_left(self.cursor_pos);
            } else if !shift && self.has_selection() {
                // Collapse selection to left edge.
                let (start, _) = self.selection_range();
                self.cursor_pos = start;
            } else if self.cursor_pos > 0 {
                self.cursor_pos = floor_boundary(&self.text_base.text, self.cursor_pos - 1);
            }
            if !shift {
                self.sel_anchor = self.cursor_pos;
            }
            self.ensure_cursor_visible();
            return EventResponse::CONSUMED;
        }

        if keycode == KEY_RIGHT {
            if ctrl {
                // Word right.
                self.cursor_pos = self.word_right(self.cursor_pos);
            } else if !shift && self.has_selection() {
                // Collapse selection to right edge.
                let (_, end) = self.selection_range();
                self.cursor_pos = end;
            } else if self.cursor_pos < self.text_base.text.len() {
                self.cursor_pos = next_boundary(&self.text_base.text, self.cursor_pos);
            }
            if !shift {
                self.sel_anchor = self.cursor_pos;
            }
            self.ensure_cursor_visible();
            return EventResponse::CONSUMED;
        }

        if keycode == KEY_HOME {
            self.cursor_pos = 0;
            if !shift {
                self.sel_anchor = 0;
            }
            self.ensure_cursor_visible();
            return EventResponse::CONSUMED;
        }

        if keycode == KEY_END {
            self.cursor_pos = self.text_base.text.len();
            if !shift {
                self.sel_anchor = self.cursor_pos;
            }
            self.ensure_cursor_visible();
            return EventResponse::CONSUMED;
        }

        if keycode == KEY_ENTER {
            return EventResponse::SUBMIT;
        }

        EventResponse::IGNORED
    }

    fn handle_focus(&mut self) {
        self.focused = true;
        self.text_base.base.focused = true;
        self.text_base.base.mark_dirty();
        // Select all on focus (standard OS behavior).
        self.sel_anchor = 0;
        self.cursor_pos = self.text_base.text.len();
        self.ensure_cursor_visible();
    }

    fn handle_blur(&mut self) {
        self.focused = false;
        self.text_base.base.focused = false;
        self.dragging = false;
        // Collapse selection on blur.
        self.sel_anchor = self.cursor_pos;
        self.text_base.base.mark_dirty();
    }
}
