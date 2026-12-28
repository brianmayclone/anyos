//! Changes the text: insert, delete, copy, paste.

use anyos_std::{String, Vec, format, vec};

use crate::editor::{Editor, Mode};
use crate::undo::UndoAction;

impl Editor {
    pub(crate) fn insert_char(&mut self, ch: u8) {
        if self.cy >= self.lines.len() {
            self.lines.push(String::new());
        }
        if self.cx > self.lines[self.cy].len() {
            self.cx = self.lines[self.cy].len();
        }
        self.lines[self.cy].insert(self.cx, ch as char);
        self.push_undo(UndoAction::InsertChar {
            row: self.cy,
            col: self.cx,
            ch,
        });
        self.cx += 1;
        self.modified = true;
        self.needs_redraw = true;
    }

    pub(crate) fn insert_newline(&mut self) {
        if self.cy >= self.lines.len() {
            self.lines.push(String::new());
        }
        let col = self.cx.min(self.lines[self.cy].len());
        let rest = String::from(&self.lines[self.cy][col..]);
        self.lines[self.cy].truncate(col);
        self.lines.insert(self.cy + 1, rest);
        self.push_undo(UndoAction::SplitLine { row: self.cy, col });
        self.cy += 1;
        self.cx = 0;
        self.modified = true;
        self.needs_redraw = true;
    }

    pub(crate) fn backspace(&mut self) {
        if self.cx > 0 {
            self.cx -= 1;
            let ch = self.lines[self.cy].as_bytes()[self.cx];
            self.lines[self.cy].remove(self.cx);
            self.push_undo(UndoAction::DeleteChar {
                row: self.cy,
                col: self.cx,
                ch,
            });
            self.modified = true;
            self.needs_redraw = true;
        } else if self.cy > 0 {
            // Join with previous line
            let current = self.lines.remove(self.cy);
            self.cy -= 1;
            self.cx = self.lines[self.cy].len();
            self.push_undo(UndoAction::JoinLine {
                row: self.cy,
                trailing: current.clone(),
            });
            self.lines[self.cy].push_str(&current);
            self.modified = true;
            self.needs_redraw = true;
        }
    }

    pub(crate) fn delete_at_cursor(&mut self) {
        if self.cy < self.lines.len() && self.cx < self.lines[self.cy].len() {
            let ch = self.lines[self.cy].as_bytes()[self.cx];
            self.lines[self.cy].remove(self.cx);
            self.push_undo(UndoAction::DeleteChar {
                row: self.cy,
                col: self.cx,
                ch,
            });
            self.modified = true;
            self.needs_redraw = true;
        }
    }

    pub(crate) fn delete_char_forward(&mut self) {
        if self.cy < self.lines.len() && self.cx < self.lines[self.cy].len() {
            let ch = self.lines[self.cy].as_bytes()[self.cx];
            self.lines[self.cy].remove(self.cx);
            self.push_undo(UndoAction::DeleteChar {
                row: self.cy,
                col: self.cx,
                ch,
            });
            self.clamp_cx();
            self.modified = true;
            self.needs_redraw = true;
        }
    }

    pub(crate) fn delete_line(&mut self, count: usize) {
        let mut batch = Vec::new();
        let mut yanked = Vec::new();
        let n = count.min(self.lines.len().saturating_sub(self.cy));
        for _ in 0..n {
            if self.cy < self.lines.len() {
                let line = self.lines.remove(self.cy);
                batch.push(UndoAction::DeleteLine {
                    row: self.cy,
                    content: line.clone(),
                });
                yanked.push(line);
            }
        }
        if self.lines.is_empty() {
            self.lines.push(String::new());
        }
        if self.cy >= self.lines.len() {
            self.cy = self.lines.len() - 1;
        }
        self.clamp_cx();
        self.push_undo(UndoAction::Batch { actions: batch });
        self.clipboard = yanked;
        self.clipboard_line_mode = true;
        self.modified = true;
        self.needs_redraw = true;
    }

    pub(crate) fn delete_to_eol(&mut self) {
        if self.cy < self.lines.len() {
            let old = self.lines[self.cy].clone();
            self.lines[self.cy].truncate(self.cx);
            self.push_undo(UndoAction::ReplaceLine { row: self.cy, old });
            self.clamp_cx();
            self.modified = true;
            self.needs_redraw = true;
        }
    }

    pub(crate) fn delete_word(&mut self) {
        if self.cy >= self.lines.len() {
            return;
        }
        let (wr, wc) = self.word_forward();
        if wr == self.cy {
            // Delete from cx to wc
            let old = self.lines[self.cy].clone();
            let yanked = String::from(&self.lines[self.cy][self.cx..wc]);
            let mut new_line = String::from(&self.lines[self.cy][..self.cx]);
            new_line.push_str(&self.lines[self.cy][wc..]);
            self.lines[self.cy] = new_line;
            self.push_undo(UndoAction::ReplaceLine { row: self.cy, old });
            self.clipboard = vec![yanked];
            self.clipboard_line_mode = false;
        } else {
            // Word spans multiple lines, just delete to end of current line
            self.delete_to_eol();
        }
        self.clamp_cx();
        self.modified = true;
        self.needs_redraw = true;
    }

    pub(crate) fn yank_line(&mut self, count: usize) {
        let n = count.min(self.lines.len().saturating_sub(self.cy));
        self.clipboard.clear();
        for i in 0..n {
            if self.cy + i < self.lines.len() {
                self.clipboard.push(self.lines[self.cy + i].clone());
            }
        }
        self.clipboard_line_mode = true;
        self.set_message(&format!("{} line(s) yanked", n));
    }

    pub(crate) fn yank_word(&mut self) {
        if self.cy >= self.lines.len() {
            return;
        }
        let (wr, wc) = self.word_forward();
        if wr == self.cy && wc > self.cx {
            let yanked = String::from(&self.lines[self.cy][self.cx..wc]);
            self.clipboard = vec![yanked];
            self.clipboard_line_mode = false;
        }
    }

    pub(crate) fn paste_after(&mut self) {
        if self.clipboard.is_empty() {
            return;
        }
        if self.clipboard_line_mode {
            let row = self.cy + 1;
            let mut batch = Vec::new();
            for (i, line) in self.clipboard.clone().iter().enumerate() {
                self.lines.insert(row + i, line.clone());
                batch.push(UndoAction::InsertLine {
                    row: row + i,
                    content: line.clone(),
                });
            }
            self.push_undo(UndoAction::Batch { actions: batch });
            self.cy = row;
            self.cx = 0;
        } else {
            // Inline paste after cursor
            let text = self.clipboard[0].clone();
            let old = self.lines[self.cy].clone();
            let insert_at = (self.cx + 1).min(self.lines[self.cy].len());
            self.lines[self.cy].insert_str(insert_at, &text);
            self.push_undo(UndoAction::ReplaceLine { row: self.cy, old });
            self.cx = insert_at + text.len().saturating_sub(1);
        }
        self.modified = true;
        self.needs_redraw = true;
    }

    pub(crate) fn paste_before(&mut self) {
        if self.clipboard.is_empty() {
            return;
        }
        if self.clipboard_line_mode {
            let row = self.cy;
            let mut batch = Vec::new();
            for (i, line) in self.clipboard.clone().iter().enumerate() {
                self.lines.insert(row + i, line.clone());
                batch.push(UndoAction::InsertLine {
                    row: row + i,
                    content: line.clone(),
                });
            }
            self.push_undo(UndoAction::Batch { actions: batch });
            self.cy = row;
            self.cx = 0;
        } else {
            let text = self.clipboard[0].clone();
            let old = self.lines[self.cy].clone();
            let insert_at = self.cx.min(self.lines[self.cy].len());
            self.lines[self.cy].insert_str(insert_at, &text);
            self.push_undo(UndoAction::ReplaceLine { row: self.cy, old });
            self.cx = insert_at + text.len().saturating_sub(1);
        }
        self.modified = true;
        self.needs_redraw = true;
    }

    pub(crate) fn join_lines(&mut self) {
        if self.cy + 1 >= self.lines.len() {
            return;
        }
        let next = self.lines.remove(self.cy + 1);
        let join_col = self.lines[self.cy].len();
        // Add a space between if current doesn't end with space
        if !self.lines[self.cy].is_empty() && !next.is_empty() {
            let trimmed = next.trim_start();
            self.lines[self.cy].push(' ');
            self.push_undo(UndoAction::JoinLine {
                row: self.cy,
                trailing: format!(" {}", trimmed),
            });
            self.lines[self.cy].push_str(trimmed);
        } else {
            self.push_undo(UndoAction::JoinLine {
                row: self.cy,
                trailing: next.clone(),
            });
            self.lines[self.cy].push_str(&next);
        }
        self.cx = join_col;
        self.modified = true;
        self.needs_redraw = true;
    }

    pub(crate) fn toggle_case(&mut self) {
        if self.cy >= self.lines.len() {
            return;
        }
        if self.cx >= self.lines[self.cy].len() {
            return;
        }
        let old = self.lines[self.cy].clone();
        let b = self.lines[self.cy].as_bytes()[self.cx];
        let new_b = if b.is_ascii_lowercase() {
            b.to_ascii_uppercase()
        } else if b.is_ascii_uppercase() {
            b.to_ascii_lowercase()
        } else {
            b
        };
        // Safety: we're replacing a single ASCII byte with another ASCII byte
        unsafe {
            self.lines[self.cy].as_bytes_mut()[self.cx] = new_b;
        }
        self.push_undo(UndoAction::ReplaceLine { row: self.cy, old });
        self.cx += 1;
        self.clamp_cx();
        self.modified = true;
        self.needs_redraw = true;
    }

    pub(crate) fn replace_char(&mut self, ch: u8) {
        if self.cy >= self.lines.len() {
            return;
        }
        if self.cx >= self.lines[self.cy].len() {
            return;
        }
        let old = self.lines[self.cy].clone();
        unsafe {
            self.lines[self.cy].as_bytes_mut()[self.cx] = ch;
        }
        self.push_undo(UndoAction::ReplaceLine { row: self.cy, old });
        self.modified = true;
        self.needs_redraw = true;
    }

    pub(crate) fn open_line_below(&mut self) {
        let row = self.cy + 1;
        self.lines.insert(row, String::new());
        self.push_undo(UndoAction::InsertLine {
            row,
            content: String::new(),
        });
        self.cy = row;
        self.cx = 0;
        self.mode = Mode::Insert;
        self.modified = true;
        self.needs_redraw = true;
    }

    pub(crate) fn open_line_above(&mut self) {
        let row = self.cy;
        self.lines.insert(row, String::new());
        self.push_undo(UndoAction::InsertLine {
            row,
            content: String::new(),
        });
        self.cy = row;
        self.cx = 0;
        self.mode = Mode::Insert;
        self.modified = true;
        self.needs_redraw = true;
    }

    pub(crate) fn change_line(&mut self) {
        if self.cy >= self.lines.len() {
            return;
        }
        let old = self.lines[self.cy].clone();
        self.lines[self.cy] = String::new();
        self.push_undo(UndoAction::ReplaceLine { row: self.cy, old });
        self.cx = 0;
        self.mode = Mode::Insert;
        self.modified = true;
        self.needs_redraw = true;
    }

    pub(crate) fn change_to_eol(&mut self) {
        self.delete_to_eol();
        self.mode = Mode::Insert;
    }

    pub(crate) fn change_word(&mut self) {
        self.delete_word();
        self.mode = Mode::Insert;
    }
}
