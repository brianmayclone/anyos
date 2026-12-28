//! What a key does in each mode.

use crate::editor::{Editor, Mode};
use crate::input::{Key, key_byte};

impl Editor {
    pub(crate) fn handle_key(&mut self, key: Key) {
        // Clear message on any keypress (unless in command/search mode)
        if self.mode != Mode::Command && self.mode != Mode::Search {
            if !self.message.is_empty() {
                self.message.clear();
                self.needs_redraw = true;
            }
        }

        match self.mode {
            Mode::Normal => self.handle_normal(key),
            Mode::Insert => self.handle_insert(key),
            Mode::Command => self.handle_command(key),
            Mode::Search => self.handle_search(key),
            Mode::Replace => self.handle_replace(key),
        }

        self.ensure_cursor_visible();
    }

    fn handle_normal(&mut self, key: Key) {
        match key {
            // ── Count prefix ──
            Key::Char(b'1'..=b'9') if self.pending_op.is_none() && self.count == 0 => {
                self.count = (key_byte(key) - b'0') as usize;
                return;
            }
            Key::Char(b'0'..=b'9') if self.count > 0 => {
                self.count = self.count * 10 + (key_byte(key) - b'0') as usize;
                return;
            }

            // ── Movement ──
            Key::Char(b'h') | Key::Left => {
                let n = self.get_count();
                for _ in 0..n {
                    if self.cx > 0 {
                        self.cx -= 1;
                    }
                }
                self.needs_redraw = true;
            }
            Key::Char(b'l') | Key::Right => {
                let n = self.get_count();
                for _ in 0..n {
                    let max = if self.line_len(self.cy) > 0 {
                        self.line_len(self.cy) - 1
                    } else {
                        0
                    };
                    if self.cx < max {
                        self.cx += 1;
                    }
                }
                self.needs_redraw = true;
            }
            Key::Char(b'j') | Key::Down => {
                let n = self.get_count();
                for _ in 0..n {
                    if self.cy + 1 < self.lines.len() {
                        self.cy += 1;
                    }
                }
                self.clamp_cx();
                self.needs_redraw = true;
            }
            Key::Char(b'k') | Key::Up => {
                let n = self.get_count();
                for _ in 0..n {
                    if self.cy > 0 {
                        self.cy -= 1;
                    }
                }
                self.clamp_cx();
                self.needs_redraw = true;
            }
            Key::Char(b'w') => {
                if let Some(op) = self.pending_op {
                    match op {
                        b'd' => {
                            self.delete_word();
                        }
                        b'c' => {
                            self.change_word();
                        }
                        b'y' => {
                            self.yank_word();
                        }
                        _ => {}
                    }
                    self.pending_op = None;
                    self.count = 0;
                } else {
                    let n = self.get_count();
                    for _ in 0..n {
                        let (r, c) = self.word_forward();
                        self.cy = r;
                        self.cx = c;
                    }
                    self.needs_redraw = true;
                }
            }
            Key::Char(b'b') => {
                let n = self.get_count();
                for _ in 0..n {
                    let (r, c) = self.word_backward();
                    self.cy = r;
                    self.cx = c;
                }
                self.needs_redraw = true;
            }
            Key::Char(b'e') => {
                let n = self.get_count();
                for _ in 0..n {
                    let (r, c) = self.word_end();
                    self.cy = r;
                    self.cx = c;
                }
                self.needs_redraw = true;
            }
            Key::Char(b'0') | Key::Home => {
                self.cx = 0;
                self.needs_redraw = true;
            }
            Key::Char(b'$') | Key::End => {
                let len = self.line_len(self.cy);
                self.cx = if len > 0 { len - 1 } else { 0 };
                self.needs_redraw = true;
            }
            Key::Char(b'^') => {
                // First non-blank
                if self.cy < self.lines.len() {
                    let bytes = self.lines[self.cy].as_bytes();
                    self.cx = 0;
                    while self.cx < bytes.len()
                        && (bytes[self.cx] == b' ' || bytes[self.cx] == b'\t')
                    {
                        self.cx += 1;
                    }
                }
                self.needs_redraw = true;
            }
            Key::Char(b'G') => {
                let n = self.count;
                self.count = 0;
                if n > 0 {
                    self.cy = (n - 1).min(self.lines.len().saturating_sub(1));
                } else {
                    self.cy = self.lines.len().saturating_sub(1);
                }
                self.cx = 0;
                self.needs_redraw = true;
            }
            Key::Char(b'g') => {
                if self.pending_op == Some(b'g') {
                    // gg = go to top
                    self.pending_op = None;
                    let n = self.count;
                    self.count = 0;
                    if n > 0 {
                        self.cy = (n - 1).min(self.lines.len().saturating_sub(1));
                    } else {
                        self.cy = 0;
                    }
                    self.cx = 0;
                    self.needs_redraw = true;
                } else {
                    self.pending_op = Some(b'g');
                    return;
                }
            }
            Key::Char(b'H') => {
                self.cy = self.scroll_row;
                self.clamp_cx();
                self.needs_redraw = true;
            }
            Key::Char(b'M') => {
                let mid = self.edit_rows / 2;
                self.cy = (self.scroll_row + mid).min(self.lines.len().saturating_sub(1));
                self.clamp_cx();
                self.needs_redraw = true;
            }
            Key::Char(b'L') => {
                let bottom = self.scroll_row + self.edit_rows - 1;
                self.cy = bottom.min(self.lines.len().saturating_sub(1));
                self.clamp_cx();
                self.needs_redraw = true;
            }
            Key::Ctrl(b'f') | Key::PageDown => {
                let n = self.get_count().max(1);
                for _ in 0..n {
                    self.cy = (self.cy + self.edit_rows).min(self.lines.len().saturating_sub(1));
                    self.scroll_row = (self.scroll_row + self.edit_rows)
                        .min(self.lines.len().saturating_sub(self.edit_rows));
                }
                self.clamp_cx();
                self.needs_redraw = true;
            }
            Key::Ctrl(b'b') | Key::PageUp => {
                let n = self.get_count().max(1);
                for _ in 0..n {
                    self.cy = self.cy.saturating_sub(self.edit_rows);
                    self.scroll_row = self.scroll_row.saturating_sub(self.edit_rows);
                }
                self.clamp_cx();
                self.needs_redraw = true;
            }
            Key::Ctrl(b'd') => {
                let half = self.edit_rows / 2;
                self.cy = (self.cy + half).min(self.lines.len().saturating_sub(1));
                self.clamp_cx();
                self.needs_redraw = true;
            }
            Key::Ctrl(b'u') => {
                let half = self.edit_rows / 2;
                self.cy = self.cy.saturating_sub(half);
                self.clamp_cx();
                self.needs_redraw = true;
            }

            // ── Insert mode entry ──
            Key::Char(b'i') => {
                self.mode = Mode::Insert;
                self.needs_redraw = true;
            }
            Key::Char(b'I') => {
                // Insert at first non-blank
                if self.cy < self.lines.len() {
                    let bytes = self.lines[self.cy].as_bytes();
                    self.cx = 0;
                    while self.cx < bytes.len()
                        && (bytes[self.cx] == b' ' || bytes[self.cx] == b'\t')
                    {
                        self.cx += 1;
                    }
                }
                self.mode = Mode::Insert;
                self.needs_redraw = true;
            }
            Key::Char(b'a') => {
                if self.cx < self.line_len(self.cy) {
                    self.cx += 1;
                }
                self.mode = Mode::Insert;
                self.needs_redraw = true;
            }
            Key::Char(b'A') => {
                self.cx = self.line_len(self.cy);
                self.mode = Mode::Insert;
                self.needs_redraw = true;
            }
            Key::Char(b'o') => {
                self.open_line_below();
            }
            Key::Char(b'O') => {
                self.open_line_above();
            }

            // ── Editing ──
            Key::Char(b'x') => {
                let n = self.get_count();
                for _ in 0..n {
                    self.delete_char_forward();
                }
            }
            Key::Char(b'd') => {
                if self.pending_op == Some(b'd') {
                    // dd = delete line
                    self.pending_op = None;
                    let n = self.get_count().max(1);
                    self.delete_line(n);
                } else {
                    self.pending_op = Some(b'd');
                    return;
                }
            }
            Key::Char(b'D') => {
                self.delete_to_eol();
                self.count = 0;
            }
            Key::Char(b'y') => {
                if self.pending_op == Some(b'y') {
                    // yy = yank line
                    self.pending_op = None;
                    let n = self.get_count().max(1);
                    self.yank_line(n);
                } else {
                    self.pending_op = Some(b'y');
                    return;
                }
            }
            Key::Char(b'c') => {
                if self.pending_op == Some(b'c') {
                    // cc = change line
                    self.pending_op = None;
                    self.change_line();
                } else {
                    self.pending_op = Some(b'c');
                    return;
                }
            }
            Key::Char(b'C') => {
                self.count = 0;
                self.change_to_eol();
            }
            Key::Char(b'p') => {
                self.paste_after();
                self.count = 0;
            }
            Key::Char(b'P') => {
                self.paste_before();
                self.count = 0;
            }
            Key::Char(b'u') => {
                self.undo();
                self.count = 0;
            }
            Key::Char(b'J') => {
                self.join_lines();
                self.count = 0;
            }
            Key::Char(b'r') => {
                self.mode = Mode::Replace;
                return;
            }
            Key::Char(b'~') => {
                self.toggle_case();
                self.count = 0;
            }

            // ── Search ──
            Key::Char(b'/') => {
                self.mode = Mode::Search;
                self.search_forward = true;
                self.cmd_buf.clear();
                self.needs_redraw = true;
            }
            Key::Char(b'?') => {
                self.mode = Mode::Search;
                self.search_forward = false;
                self.cmd_buf.clear();
                self.needs_redraw = true;
            }
            Key::Char(b'n') => {
                self.search_next(self.search_forward);
            }
            Key::Char(b'N') => {
                self.search_next(!self.search_forward);
            }

            // ── Command mode ──
            Key::Char(b':') => {
                self.mode = Mode::Command;
                self.cmd_buf.clear();
                self.needs_redraw = true;
            }

            // ── ZZ / ZQ ──
            Key::Char(b'Z') => {
                if self.pending_op == Some(b'Z') {
                    // ZZ = save and quit
                    self.pending_op = None;
                    if self.modified {
                        if self.save_file(None) {
                            self.running = false;
                        }
                    } else {
                        self.running = false;
                    }
                } else if self.pending_op == Some(b'Q') {
                    // We don't get here via normal flow; see ZQ below
                    self.pending_op = None;
                } else {
                    self.pending_op = Some(b'Z');
                    return;
                }
            }
            Key::Char(b'Q') if self.pending_op == Some(b'Z') => {
                // ZQ = quit without saving
                self.pending_op = None;
                self.running = false;
            }

            Key::Escape => {
                self.pending_op = None;
                self.count = 0;
            }

            _ => {
                // Unknown key — clear pending
                self.pending_op = None;
                self.count = 0;
            }
        }

        // Clear pending operator if we processed a complete command
        // (operators that need to persist handle this by returning early)
        if self.pending_op.is_some() && !matches!(key, Key::Char(b'g')) {
            // Already handled or invalid
        }
    }

    fn handle_insert(&mut self, key: Key) {
        match key {
            Key::Escape => {
                // Move cursor back one (standard vi behavior)
                if self.cx > 0 {
                    self.cx -= 1;
                }
                self.mode = Mode::Normal;
                self.needs_redraw = true;
            }
            Key::Enter => {
                self.insert_newline();
            }
            Key::Backspace => {
                self.backspace();
            }
            Key::Delete => {
                self.delete_at_cursor();
            }
            Key::Up => {
                if self.cy > 0 {
                    self.cy -= 1;
                    self.clamp_cx();
                }
                self.needs_redraw = true;
            }
            Key::Down => {
                if self.cy + 1 < self.lines.len() {
                    self.cy += 1;
                    self.clamp_cx();
                }
                self.needs_redraw = true;
            }
            Key::Left => {
                if self.cx > 0 {
                    self.cx -= 1;
                }
                self.needs_redraw = true;
            }
            Key::Right => {
                if self.cx < self.line_len(self.cy) {
                    self.cx += 1;
                }
                self.needs_redraw = true;
            }
            Key::Home => {
                self.cx = 0;
                self.needs_redraw = true;
            }
            Key::End => {
                self.cx = self.line_len(self.cy);
                self.needs_redraw = true;
            }
            Key::Char(ch) => {
                if ch >= 0x20 && ch < 0x7f {
                    self.insert_char(ch);
                }
            }
            Key::Ctrl(b'h') => {
                // Ctrl+H = backspace alias
                self.backspace();
            }
            _ => {}
        }
    }

    fn handle_command(&mut self, key: Key) {
        match key {
            Key::Escape => {
                self.cmd_buf.clear();
                self.mode = Mode::Normal;
                self.needs_redraw = true;
            }
            Key::Enter => {
                self.mode = Mode::Normal;
                self.execute_command();
                self.needs_redraw = true;
            }
            Key::Backspace => {
                if self.cmd_buf.is_empty() {
                    self.mode = Mode::Normal;
                } else {
                    self.cmd_buf.pop();
                }
                self.needs_redraw = true;
            }
            Key::Char(ch) => {
                if ch >= 0x20 && ch < 0x7f {
                    self.cmd_buf.push(ch as char);
                    self.needs_redraw = true;
                }
            }
            _ => {}
        }
    }

    fn handle_search(&mut self, key: Key) {
        match key {
            Key::Escape => {
                self.cmd_buf.clear();
                self.mode = Mode::Normal;
                self.needs_redraw = true;
            }
            Key::Enter => {
                self.search_pattern = self.cmd_buf.clone();
                self.cmd_buf.clear();
                self.mode = Mode::Normal;
                self.search_next(self.search_forward);
                self.needs_redraw = true;
            }
            Key::Backspace => {
                if self.cmd_buf.is_empty() {
                    self.mode = Mode::Normal;
                } else {
                    self.cmd_buf.pop();
                }
                self.needs_redraw = true;
            }
            Key::Char(ch) => {
                if ch >= 0x20 && ch < 0x7f {
                    self.cmd_buf.push(ch as char);
                    self.needs_redraw = true;
                }
            }
            _ => {}
        }
    }

    fn handle_replace(&mut self, key: Key) {
        match key {
            Key::Escape => {
                self.mode = Mode::Normal;
                self.needs_redraw = true;
            }
            Key::Char(ch) => {
                if ch >= 0x20 && ch < 0x7f {
                    self.replace_char(ch);
                }
                self.mode = Mode::Normal;
                self.needs_redraw = true;
            }
            _ => {
                self.mode = Mode::Normal;
                self.needs_redraw = true;
            }
        }
    }

    fn get_count(&mut self) -> usize {
        let c = if self.count == 0 { 1 } else { self.count };
        self.count = 0;
        c
    }
}
