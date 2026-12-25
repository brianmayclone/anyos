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
        self.base.mark_dirty();
    }

    /// The note of a row, unless its text has changed since.
    pub(crate) fn note_of(&self, row: usize) -> Option<&[u8]> {
        let note = self.notes.iter().find(|n| n.row == row)?;
        (note.key == text_key(self.lines.get(row)?)).then_some(&note.text[..])
    }
}
