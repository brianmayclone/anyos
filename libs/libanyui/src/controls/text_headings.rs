//! The lines that open the blocks around the first visible line. They stay at
//! the top of the text, so that it is clear where one reads.
use alloc::vec::Vec;

use super::text_editor::TextEditor;

/// More of them would take the place of the text.
const MOST: usize = 5;

/// Columns before the first sign of a line, None if it is blank.
fn indent(line: &[u8], tab: usize) -> Option<usize> {
    let mut column = 0;
    for byte in line {
        match byte {
            b' ' => column += 1,
            b'\t' => column += tab - column % tab,
            b'\r' => {}
            _ => return Some(column),
        }
    }
    None
}

/// Comments, instructions for the preprocessor and labels open no block.
fn opens_nothing(line: &[u8]) -> bool {
    let text = line.trim_ascii();
    [&b"//"[..], b"/*", b"*", b"<!--"].iter().any(|sign| text.starts_with(sign))
        || (text.starts_with(b"#") && !text.ends_with(b"{"))
        || [&b"public:"[..], b"private:", b"protected:"].contains(&text)
}

/// The rows of the blocks around a row, the outermost first.
pub fn around(lines: &[Vec<u8>], row: usize, tab: usize) -> Vec<usize> {
    let tab = tab.max(1);
    let mut rows = Vec::new();
    // A blank line belongs to what follows.
    let Some(mut limit) = lines.iter().skip(row).find_map(|line| indent(line, tab)) else { return rows };
    for at in (0..row.min(lines.len())).rev() {
        if limit == 0 {
            break;
        }
        let Some(column) = indent(&lines[at], tab).filter(|c| *c < limit) else { continue };
        if !opens_nothing(&lines[at]) {
            rows.push(beginning(lines, at, column, tab));
            limit = column;
        }
    }
    rows.reverse();
    rows
}

/// A block can open with ") {" or "{" on a line of its own. What it is stands above.
fn beginning(lines: &[Vec<u8>], row: usize, column: usize, tab: usize) -> usize {
    let mut at = row;
    loop {
        let text = lines[at].trim_ascii();
        let closes = matches!(text.first(), Some(b')' | b']'));
        if !closes && text != b"{" {
            return at;
        }
        let above = (0..at).rev().find(|&r| indent(&lines[r], tab).is_some_and(|c| c <= column));
        match above {
            Some(r) if indent(&lines[r], tab) == Some(column) && !opens_nothing(&lines[r]) => at = r,
            _ => return at,
        }
    }
}

impl TextEditor {
    /// The rows that stay at the top while the text below them moves.
    pub(crate) fn headings(&self) -> Vec<usize> {
        let mut rows = Vec::new();
        if self.scroll_y <= 0 || !self.shows_headings() {
            return rows;
        }
        let height = self.line_height.max(1) as i32;
        let top = (self.scroll_y / height) as usize;
        let most = MOST.min((self.base.h as i32 / height / 4) as usize);
        let count = self.visible_line_count();
        // Each of them covers one more line, the next one may be in a deeper block.
        while rows.len() < most && top + rows.len() < count {
            let covered = self.row_for_visible_index(top + rows.len());
            let mut all = around(&self.lines, covered, self.tab_width as usize);
            if all.len() <= rows.len() {
                break;
            }
            all.truncate(rows.len() + 1);
            rows = all;
        }
        rows
    }

    /// How much of the top a row must stay away from to be seen.
    pub(super) fn covered_above(&self, row: usize) -> i32 {
        if !self.shows_headings() {
            return 0;
        }
        let most = MOST.min((self.base.h / self.line_height.max(1) / 4) as usize);
        around(&self.lines, row, self.tab_width as usize).len().min(most) as i32 * self.line_height as i32
    }

    /// The heading at a height within the control.
    pub(super) fn heading_at(&self, y: i32) -> Option<usize> {
        let index = (y - 1).max(0) / self.line_height.max(1) as i32;
        self.headings().get(index as usize).copied()
    }

    /// The caret goes to a heading that was clicked, and the text to its place.
    pub(super) fn go_to_heading(&mut self, row: usize) {
        let column = self.lines[row].iter().take_while(|b| b.is_ascii_whitespace()).count();
        self.set_cursor(row, column);
    }
}
