//! Two text editors that show the same document.

use super::text_editor::TextEditor;
use alloc::vec::Vec;

/// What one change replaced: rows, and in a single row bytes.
struct Difference<'a> {
    old: &'a [Vec<u8>],
    new: &'a [Vec<u8>],
    /// Equal rows in front of it and behind it.
    before: usize,
    after: usize,
}

impl<'a> Difference<'a> {
    fn new(old: &'a [Vec<u8>], new: &'a [Vec<u8>]) -> Self {
        let before = same(old.iter(), new.iter(), usize::MAX);
        let rest = old.len().min(new.len()) - before;
        Self { old, new, before, after: same(old.iter().rev(), new.iter().rev(), rest) }
    }

    fn is_behind(&self, row: usize) -> bool {
        row >= self.old.len() - self.after
    }

    /// Where a place of the old text is now.
    fn follow(&self, (row, col): (usize, usize)) -> (usize, usize) {
        if row < self.before {
            return (row, col);
        }
        if self.is_behind(row) {
            return (row + self.new.len() - self.old.len(), col);
        }
        let row_now = row.min(self.new.len() - 1);
        let (old, new) = (&self.old[row], &self.new[row_now]);
        let front = same(old.iter(), new.iter(), usize::MAX);
        let back = same(old.iter().rev(), new.iter().rev(), old.len().min(new.len()) - front);
        let mut col = match col {
            _ if col <= front || row_now != row => col.min(new.len()),
            _ if col >= old.len() - back => new.len() - (old.len() - col),
            _ => new.len() - back,
        };
        // Never within a character.
        while col > 0 && new.get(col).is_some_and(|b| b & 0xC0 == 0x80) {
            col -= 1;
        }
        (row_now, col)
    }
}

fn same<T: PartialEq>(a: impl Iterator<Item = T>, b: impl Iterator<Item = T>, most: usize) -> usize {
    a.zip(b).take(most).take_while(|(a, b)| a == b).count()
}

impl TextEditor {
    /// Takes over the text of another view as one undoable step. The caret,
    /// the selection and the visible lines stay at their text. Tells whether
    /// there was a difference.
    pub fn follow_text(&mut self, text: &[u8]) -> bool {
        let line = |l: &[u8]| l.iter().copied().filter(|b| *b != b'\r').collect();
        let new: Vec<Vec<u8>> = text.split(|b| *b == b'\n').map(line).collect();
        if new == self.lines {
            return false;
        }
        self.clamp_cursor();
        self.push_undo();
        self.carets.clear();
        let top = self.row_for_visible_index((self.scroll_y.max(0) as u32 / self.line_height.max(1)) as usize);
        let old = core::mem::replace(&mut self.lines, new);
        let change = Difference::new(&old, &self.lines);
        (self.cursor_row, self.cursor_col) = change.follow((self.cursor_row, self.cursor_col));
        if let Some(s) = &mut self.selection {
            (s.start_row, s.start_col) = change.follow((s.start_row, s.start_col));
            (s.end_row, s.end_col) = change.follow((s.end_row, s.end_col));
        }
        if change.is_behind(top) {
            let rows = self.lines.len() as i32 - old.len() as i32;
            self.scroll_y = (self.scroll_y + rows * self.line_height as i32).max(0);
        }
        self.goal = None;
        self.move_folds_from(&old);
        self.update_gutter_width();
        self.base.mark_dirty();
        true
    }
}
