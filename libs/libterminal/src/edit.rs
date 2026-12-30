//! Moving the cursor, erasing, inserting and scrolling, as xterm does it.
//! Programs such as tmux, vim and htop send only what changes on the screen,
//! so every command has to do exactly what the terminal description says.
use super::{Cell, TerminalBuffer};
use alloc::vec::Vec;

/// What the box drawing character set (`ESC ( 0`) shows for "`" to "~".
const GRAPHICS: [char; 31] = [
    '◆', '▒', '␉', '␌', '␍', '␊', '°', '±', '␤', '␋', '┘', '┐', '┌', '└', '┼', '⎺', '⎻', '─', '⎼', '⎽', '├', '┤',
    '┴', '┬', '│', '≤', '≥', 'π', '≠', '£', '·',
];

#[derive(Default)]
pub(crate) struct State {
    /// The last character shown, for `CSI b`.
    last: Option<char>,
    /// Which of the character sets G0 and G1 draw boxes.
    graphics: [bool; 2],
    /// The set in use, and the one that the current sequence chooses.
    set: usize,
    chosen: Option<usize>,
    /// The text comes from a program. Its terminal has already made CR LF of
    /// a line end, and a bare LF only goes down.
    pub(crate) program: bool,
    /// Foreground, background and attributes of the running program.
    pub(crate) colours: Option<(u32, u32, u8)>,
}

impl State {
    pub(crate) fn choose(&mut self, slot: char) {
        self.chosen = match slot {
            '(' => Some(0),
            ')' => Some(1),
            _ => None,
        };
    }

    pub(crate) fn chosen(&mut self, set: char) {
        if let Some(slot) = self.chosen.take() {
            self.graphics[slot] = set == '0';
        }
    }

    pub(crate) fn shift(&mut self, set: usize) {
        self.set = set;
    }

    pub(crate) fn reset_sets(&mut self) {
        self.graphics = [false; 2];
        self.set = 0;
    }

    /// The character to show for one that a program sends.
    pub(crate) fn shown(&mut self, ch: char) -> char {
        self.last = Some(ch);
        match ch {
            '`'..='~' if self.graphics[self.set] => GRAPHICS[ch as usize - '`' as usize],
            _ => ch,
        }
    }
}

impl TerminalBuffer {
    /// Last line of the screen.
    fn last_row(&self) -> usize {
        self.scroll_offset + self.visible_rows.saturating_sub(1)
    }

    /// First and last line that scroll.
    fn region(&self) -> (usize, usize) {
        (self.scroll_offset + self.scroll_top, self.scroll_offset + self.effective_scroll_bottom())
    }

    /// Erased places keep the background colour in use.
    fn erased(&self) -> Cell {
        Cell::blank(self.current_fg, self.current_bg)
    }

    fn erased_line(&self) -> Vec<Cell> {
        if self.current_bg == 0 { Vec::new() } else { alloc::vec![self.erased(); self.cols] }
    }

    /// Half of a wide character does not stay when the other half goes.
    pub(crate) fn split_wide(&mut self, row: usize, col: usize) {
        let Some(line) = self.lines.get_mut(row) else { return };
        if col > 0 && line.get(col).is_some_and(|cell| cell.width == 0 && cell.ch == '\0') {
            for cell in &mut line[col - 1..=col] {
                *cell = Cell::blank(cell.fg, cell.bg);
            }
        }
    }

    fn erase(&mut self, row: usize, from: usize, to: usize) {
        self.ensure_line(row);
        self.split_wide(row, from);
        self.split_wide(row, to);
        let (cell, to_end) = (self.erased(), to >= self.cols);
        let line = &mut self.lines[row];
        if self.current_bg != 0 && line.len() < to {
            line.resize(to, Cell::blank(cell.fg, 0));
        }
        if to_end && self.current_bg == 0 {
            line.truncate(from);
        } else {
            let end = to.min(line.len());
            line[from.min(end)..end].fill(cell);
        }
        if to_end {
            self.clear_soft_wrap(row);
        }
    }

    fn scroll_lines(&mut self, top: usize, bottom: usize, n: usize, up: bool) {
        if top > bottom {
            return;
        }
        self.ensure_line(bottom);
        let (from, to) = if up { (top, bottom) } else { (bottom, top) };
        for _ in 0..n.min(bottom - top + 1) {
            self.lines.remove(from);
            self.soft_wraps.remove(from);
            let line = self.erased_line();
            self.lines.insert(to, line);
            self.soft_wraps.insert(to, false);
        }
    }

    /// ESC M: one line up, scrolling at the top.
    pub(crate) fn reverse_index(&mut self) {
        let (top, bottom) = self.region();
        if self.cursor_row == top {
            self.scroll_lines(top, bottom, 1, false);
        } else if self.cursor_row > self.scroll_offset {
            self.cursor_row -= 1;
        }
    }

    /// One line down, scrolling at the end of the screen or of the region.
    pub(crate) fn line_feed(&mut self) {
        let (top, bottom) = self.region();
        if self.cursor_row != bottom {
            // Below the region the last line stays where it is.
            if self.cursor_row != self.last_row() {
                self.cursor_row += 1;
                self.ensure_line(self.cursor_row);
                self.scroll_offset = self.scroll_offset.max((self.cursor_row + 1).saturating_sub(self.visible_rows));
            }
        } else if self.scroll_top != 0 || self.alt_lines.is_some() {
            self.scroll_lines(top, bottom, 1, true);
        } else {
            // The top line of the screen is kept to scroll back to. Lines
            // below the region stay in place.
            self.ensure_line(bottom);
            let line = self.erased_line();
            self.cursor_row = bottom + 1;
            if bottom == self.last_row() && self.lines.len() > self.cursor_row {
                self.lines[self.cursor_row] = line;
                self.clear_soft_wrap(self.cursor_row);
            } else {
                self.lines.insert(self.cursor_row, line);
                self.soft_wraps.insert(self.cursor_row, false);
            }
            self.scroll_offset += 1;
        }
        if self.alt_lines.is_none() && self.lines.len() > self.max_scrollback {
            let excess = self.lines.len() - self.max_scrollback;
            self.lines.drain(..excess);
            self.soft_wraps.drain(..excess.min(self.soft_wraps.len()));
            self.cursor_row = self.cursor_row.saturating_sub(excess);
            self.scroll_offset = self.scroll_offset.saturating_sub(excess);
        }
    }

    fn up(&mut self, n: usize) {
        let top = self.region().0;
        let first = if self.cursor_row >= top { top } else { self.scroll_offset };
        self.cursor_row = self.cursor_row.saturating_sub(n).max(first);
    }

    fn down(&mut self, n: usize) {
        let bottom = self.region().1;
        let last = if self.cursor_row <= bottom { bottom } else { self.last_row() };
        self.cursor_row = (self.cursor_row + n).min(last.max(self.cursor_row));
        self.ensure_line(self.cursor_row);
    }

    fn erase_screen(&mut self, mode: u32) {
        let row = self.cursor_row;
        match mode {
            0 => {
                self.erase(row, self.cursor_col, self.cols);
                let end = if self.current_bg == 0 { self.lines.len() } else { self.lines.len().max(self.last_row() + 1) };
                (row + 1..end).for_each(|row| self.erase(row, 0, self.cols));
            }
            1 => {
                (self.scroll_offset..row).for_each(|row| self.erase(row, 0, self.cols));
                self.erase(row, 0, self.cursor_col + 1);
            }
            2 | 3 if self.alt_lines.is_some() => {
                (self.scroll_offset..=self.last_row()).for_each(|row| self.erase(row, 0, self.cols));
            }
            2 | 3 => self.clear(),
            _ => {}
        }
    }

    /// Do what a control sequence says. False if it is none of these.
    pub(crate) fn edit(&mut self, cmd: char, nums: &[u32]) -> bool {
        let number = |at: usize| nums.get(at).copied().unwrap_or(0) as usize;
        let count = |at: usize| number(at).max(1);
        // More than a screen does not help, and keeps sums in range.
        let n = count(0).min(self.cols.max(self.visible_rows).max(1));
        let end = self.cols.saturating_sub(1);
        match cmd {
            'A' => self.up(n),
            'B' | 'e' => self.down(n),
            'C' | 'a' => self.cursor_col = (self.cursor_col + n).min(end),
            'D' => self.cursor_col = self.cursor_col.saturating_sub(n),
            'E' | 'F' => {
                if cmd == 'E' { self.down(n) } else { self.up(n) }
                self.cursor_col = 0;
            }
            'G' | '`' => self.cursor_col = (count(0) - 1).min(end),
            'H' | 'f' | 'd' => {
                self.cursor_row = (self.scroll_offset + count(0) - 1).min(self.last_row());
                self.ensure_line(self.cursor_row);
                if cmd != 'd' {
                    self.cursor_col = (count(1) - 1).min(end);
                }
            }
            'I' => self.cursor_col = ((self.cursor_col / 8 + n) * 8).min(end),
            'Z' => self.cursor_col = (self.cursor_col.div_ceil(8).saturating_sub(n)) * 8,
            'J' => self.erase_screen(number(0) as u32),
            'K' => match number(0) {
                0 => self.erase(self.cursor_row, self.cursor_col, self.cols),
                1 => self.erase(self.cursor_row, 0, self.cursor_col + 1),
                2 => self.erase(self.cursor_row, 0, self.cols),
                _ => {}
            },
            'X' => self.erase(self.cursor_row, self.cursor_col, (self.cursor_col + n).min(self.cols)),
            '@' | 'P' => {
                let (row, col, cell) = (self.cursor_row, self.cursor_col, self.erased());
                self.ensure_line(row);
                self.split_wide(row, col);
                if cmd == 'P' { self.split_wide(row, col + n) }
                let line = &mut self.lines[row];
                if self.current_bg != 0 && line.len() < self.cols {
                    line.resize(self.cols, Cell::blank(cell.fg, 0));
                }
                if cmd == '@' && col < line.len() {
                    line.splice(col..col, core::iter::repeat(cell).take(n));
                    line.truncate(self.cols);
                } else if col < line.len() {
                    line.drain(col..(col + n).min(line.len()));
                    if self.current_bg != 0 {
                        line.resize(self.cols, cell);
                    }
                }
            }
            'L' | 'M' => {
                let (top, bottom) = self.region();
                if (top..=bottom).contains(&self.cursor_row) {
                    self.scroll_lines(self.cursor_row, bottom, n, cmd == 'M');
                    self.cursor_col = 0;
                }
            }
            'S' | 'T' => {
                let (top, bottom) = self.region();
                self.scroll_lines(top, bottom, n, cmd == 'S');
            }
            'b' => {
                if let Some(ch) = self.edit.last {
                    (0..count(0).min(self.cols * self.visible_rows)).for_each(|_| self.write_char(ch));
                }
            }
            'r' => {
                let (top, bottom) = (count(0) - 1, number(1));
                let bottom = if bottom == 0 { self.visible_rows } else { bottom.min(self.visible_rows) };
                if top + 1 < bottom {
                    self.scroll_top = top;
                    self.scroll_bottom = if bottom == self.visible_rows { 0 } else { bottom - 1 };
                    self.cursor_row = self.scroll_offset;
                    self.cursor_col = 0;
                }
            }
            _ => return false,
        }
        true
    }
}
