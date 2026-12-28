//! Where the cursor goes: words and search.

use anyos_std::format;

use crate::editor::Editor;

impl Editor {
    fn is_word_char(b: u8) -> bool {
        b.is_ascii_alphanumeric() || b == b'_'
    }

    pub(crate) fn word_forward(&self) -> (usize, usize) {
        let mut row = self.cy;
        let mut col = self.cx;
        if row >= self.lines.len() {
            return (row, col);
        }
        let bytes = self.lines[row].as_bytes();

        // Skip current word chars
        while col < bytes.len() && Self::is_word_char(bytes[col]) {
            col += 1;
        }
        // Skip non-word chars (spaces, punctuation)
        loop {
            let bytes = self.lines[row].as_bytes();
            while col < bytes.len() && !Self::is_word_char(bytes[col]) {
                col += 1;
            }
            if col < bytes.len() || row + 1 >= self.lines.len() {
                break;
            }
            row += 1;
            col = 0;
        }
        (row, col)
    }

    pub(crate) fn word_backward(&self) -> (usize, usize) {
        let mut row = self.cy;
        let mut col = self.cx;

        // If at start of line, go to end of previous line
        if col == 0 {
            if row > 0 {
                row -= 1;
                col = self.lines[row].len();
                if col > 0 {
                    col -= 1;
                }
            }
            return (row, col);
        }
        if col > 0 {
            col -= 1;
        }

        let bytes = self.lines[row].as_bytes();
        // Skip spaces/non-word backward
        while col > 0 && !Self::is_word_char(bytes[col]) {
            col -= 1;
        }
        // Skip word chars backward
        while col > 0 && Self::is_word_char(bytes[col - 1]) {
            col -= 1;
        }
        (row, col)
    }

    pub(crate) fn word_end(&self) -> (usize, usize) {
        let mut row = self.cy;
        let mut col = self.cx;
        if row >= self.lines.len() {
            return (row, col);
        }

        if col + 1 < self.lines[row].len() {
            col += 1;
        } else if row + 1 < self.lines.len() {
            row += 1;
            col = 0;
        }

        let bytes = self.lines[row].as_bytes();
        // Skip non-word chars
        while col < bytes.len() && !Self::is_word_char(bytes[col]) {
            col += 1;
        }
        // Skip word chars
        while col + 1 < bytes.len() && Self::is_word_char(bytes[col + 1]) {
            col += 1;
        }
        (row, col)
    }

    pub(crate) fn search_next(&mut self, forward: bool) {
        if self.search_pattern.is_empty() {
            self.set_error("No previous search pattern");
            return;
        }
        let pat = self.search_pattern.clone();
        let total = self.lines.len();
        if total == 0 {
            return;
        }

        let start_row = self.cy;
        let start_col = self.cx + 1; // start after cursor

        if forward {
            // Search forward from current position
            for i in 0..total {
                let row = (start_row + i) % total;
                let line = &self.lines[row];
                let from = if i == 0 { start_col } else { 0 };
                if from < line.len() {
                    if let Some(pos) = line[from..].find(pat.as_str()) {
                        self.cy = row;
                        self.cx = from + pos;
                        self.ensure_cursor_visible();
                        self.needs_redraw = true;
                        return;
                    }
                }
            }
        } else {
            // Search backward
            for i in 0..total {
                let row = (start_row + total - i) % total;
                let line = &self.lines[row];
                let search_in = if i == 0 && self.cx > 0 {
                    &line[..self.cx]
                } else {
                    line.as_str()
                };
                if let Some(pos) = search_in.rfind(pat.as_str()) {
                    self.cy = row;
                    self.cx = pos;
                    self.ensure_cursor_visible();
                    self.needs_redraw = true;
                    return;
                }
            }
        }
        self.set_error(&format!("Pattern not found: {}", pat));
    }
}
