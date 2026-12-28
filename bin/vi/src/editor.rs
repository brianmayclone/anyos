//! The state of the editor: the text, the cursor, the mode. Loads and saves
//! the file.

use anyos_std::{String, Vec, format, vec};

use crate::terminal::{GUTTER_WIDTH, get_term_size};
use crate::undo::UndoAction;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Mode {
    Normal,
    Insert,
    Command,
    Search,
    Replace, // single-char replace (r)
}

pub(crate) struct Editor {
    pub(crate) lines: Vec<String>,
    pub(crate) cx: usize,
    pub(crate) cy: usize,
    pub(crate) scroll_row: usize,
    pub(crate) mode: Mode,
    pub(crate) filename: Option<String>,
    pub(crate) modified: bool,
    pub(crate) running: bool,

    // Dynamic terminal dimensions
    screen_rows: usize,
    pub(crate) screen_cols: usize,
    pub(crate) edit_rows: usize, // screen_rows - 2 (status + cmd)

    pub(crate) cmd_buf: String,
    pub(crate) search_pattern: String,
    pub(crate) search_forward: bool,
    pub(crate) message: String,
    pub(crate) message_is_error: bool,

    pub(crate) undo_stack: Vec<UndoAction>,

    pub(crate) clipboard: Vec<String>,
    pub(crate) clipboard_line_mode: bool,

    pub(crate) count: usize,
    pub(crate) pending_op: Option<u8>, // 'd', 'y', 'c' for operator-pending
    last_insert_text: Vec<u8>,
    pub(crate) needs_redraw: bool,
}

impl Editor {
    pub(crate) fn new() -> Self {
        let (cols, rows) = get_term_size();
        Editor {
            lines: vec![String::new()],
            cx: 0,
            cy: 0,
            scroll_row: 0,
            mode: Mode::Normal,
            filename: None,
            modified: false,
            running: true,
            screen_rows: rows,
            screen_cols: cols,
            edit_rows: rows.saturating_sub(2),
            cmd_buf: String::new(),
            search_pattern: String::new(),
            search_forward: true,
            message: String::new(),
            message_is_error: false,
            undo_stack: Vec::new(),
            clipboard: Vec::new(),
            clipboard_line_mode: false,
            count: 0,
            pending_op: None,
            last_insert_text: Vec::new(),
            needs_redraw: true,
        }
    }

    pub(crate) fn text_cols(&self) -> usize {
        self.screen_cols.saturating_sub(GUTTER_WIDTH)
    }

    pub(crate) fn status_row(&self) -> usize {
        self.screen_rows.saturating_sub(2)
    }

    pub(crate) fn cmd_row(&self) -> usize {
        self.screen_rows.saturating_sub(1)
    }

    pub(crate) fn load_file(&mut self, path: &str) {
        match anyos_std::fs::read_to_string(path) {
            Ok(content) => {
                self.lines.clear();
                if content.is_empty() {
                    self.lines.push(String::new());
                } else {
                    for line in content.split('\n') {
                        self.lines.push(String::from(line));
                    }
                    // If the file ended with \n, the split produces a trailing empty
                    // string — that's the "line after the last newline". Remove it
                    // so we don't show a phantom blank line at the bottom.
                    if self.lines.len() > 1 && self.lines.last().map_or(false, |l| l.is_empty()) {
                        self.lines.pop();
                    }
                }
                self.filename = Some(String::from(path));
                self.modified = false;
                self.cx = 0;
                self.cy = 0;
                self.scroll_row = 0;
                self.set_message(&format!("\"{}\" {}L", path, self.lines.len()));
            }
            Err(_) => {
                // New file
                self.lines = vec![String::new()];
                self.filename = Some(String::from(path));
                self.modified = false;
                self.set_message(&format!("\"{}\" [New File]", path));
            }
        }
    }

    pub(crate) fn save_file(&mut self, path: Option<&str>) -> bool {
        let path = match path {
            Some(p) => {
                self.filename = Some(String::from(p));
                p
            }
            None => match &self.filename {
                Some(f) => f.as_str(),
                None => {
                    self.set_error("No file name");
                    return false;
                }
            },
        };

        let mut content = String::new();
        for (i, line) in self.lines.iter().enumerate() {
            content.push_str(line);
            if i < self.lines.len() - 1 {
                content.push('\n');
            }
        }

        // Ensure trailing newline for POSIX compliance
        if !content.is_empty() && !content.ends_with('\n') {
            content.push('\n');
        }

        // Need to clone path before mutable borrow
        let path_owned = String::from(path);
        match anyos_std::fs::write_bytes(&path_owned, content.as_bytes()) {
            Ok(_) => {
                self.modified = false;
                let n = self.lines.len();
                self.set_message(&format!("\"{}\" {}L written", path_owned, n));
                true
            }
            Err(_) => {
                self.set_error(&format!("Can't write \"{}\"", path_owned));
                false
            }
        }
    }

    pub(crate) fn set_message(&mut self, msg: &str) {
        self.message = String::from(msg);
        self.message_is_error = false;
    }

    pub(crate) fn set_error(&mut self, msg: &str) {
        self.message = String::from(msg);
        self.message_is_error = true;
    }

    pub(crate) fn line_len(&self, row: usize) -> usize {
        if row < self.lines.len() {
            self.lines[row].len()
        } else {
            0
        }
    }

    pub(crate) fn clamp_cx(&mut self) {
        let max = if self.mode == Mode::Insert {
            self.line_len(self.cy)
        } else {
            let len = self.line_len(self.cy);
            if len > 0 {
                len - 1
            } else {
                0
            }
        };
        if self.cx > max {
            self.cx = max;
        }
    }

    pub(crate) fn ensure_cursor_visible(&mut self) {
        if self.cy < self.scroll_row {
            self.scroll_row = self.cy;
        }
        if self.cy >= self.scroll_row + self.edit_rows {
            self.scroll_row = self.cy - self.edit_rows + 1;
        }
    }
}
