//! Notes behind the text of a line, such as the values of its variables. They
//! are no part of the text.

use super::text_editor::{text_key, TextEditor};
use alloc::vec::Vec;

/// Columns between the text and its note.
pub(super) const GAP: usize = 3;

pub(super) struct Note {
    row: usize,
    /// The text it was made for.
    key: u64,
    text: Vec<u8>,
}

impl TextEditor {
    /// Replaces all notes. `data` has a line "row text" for each of them.
    pub fn set_notes(&mut self, data: &[u8]) {
        let mut fresh = Vec::new();
        for line in data.split(|b| *b == b'\n') {
            let Some(gap) = line.iter().position(|b| *b == b' ') else { continue };
            let row = core::str::from_utf8(&line[..gap]).ok().and_then(|n| n.parse::<usize>().ok());
            let Some((row, text)) = row.and_then(|row| Some((row, self.lines.get(row)?))) else { continue };
            fresh.push(Note { row, key: text_key(text), text: line[gap + 1..].to_vec() });
        }
        if fresh.is_empty() && self.notes.is_empty() {
            return;
        }
        self.notes = fresh;
        self.noted_lines = self.lines.len();
        self.base.mark_dirty();
    }

    /// The note of a row, unless its text has changed since.
    pub(crate) fn note_of(&self, row: usize) -> Option<&[u8]> {
        if self.notes.is_empty() {
            return None;
        }
        let key = text_key(self.lines.get(row)?);
        // Those below an edit have moved by the lines it added.
        let below = (row + self.noted_lines).checked_sub(self.lines.len());
        let note = self.notes.iter().find(|n| n.key == key && (n.row == row || Some(n.row) == below))?;
        Some(&note.text)
    }

    /// First and last column of a note on the screen.
    pub(super) fn note_columns(&self, row: usize) -> Option<(usize, usize)> {
        let length = self.note_of(row)?.iter().filter(|b| **b & 0xC0 != 0x80).count();
        let folded = if self.folded_range_at_start(row).is_some() { 5 } else { 0 };
        let start = self.letter_column(row, self.lines[row].len()) + folded + GAP;
        Some((start, start + length))
    }

    /// Whether a click on a note calls the click handler.
    pub fn set_notes_clickable(&mut self, clickable: bool) {
        self.notes_clickable = clickable;
    }

    /// The row whose note is at a place of the control, if it can be clicked.
    pub(super) fn note_at(&self, x: i32, y: i32) -> Option<usize> {
        let left = self.gutter_width as i32 + 1;
        if !self.notes_clickable || self.notes.is_empty() || x < left || y < 1 || self.heading_at(y).is_some() {
            return None;
        }
        let row = self.pixel_to_cursor(x, y).0;
        let (last, piece) = self.piece_at(row, self.lines[row].len());
        let inside = ((y - 1 + self.scroll_y) / self.line_height as i32) as usize == self.screen_row(row, 0) + last;
        let column = self.shown_column(x) + piece.first - piece.indent.min(piece.first);
        let (start, end) = self.note_columns(row)?;
        (inside && (start..end).contains(&column)).then_some(row)
    }

    /// The row of the last click on a note.
    pub fn take_clicked_note(&mut self) -> Option<u32> {
        self.clicked_note.take().map(|row| row as u32)
    }
}
