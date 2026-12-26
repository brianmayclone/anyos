//! Long lines that go on in the next row of the screen.

use alloc::vec::Vec;

use super::text_columns::{indentation, screen_column};
use super::text_editor::TextEditor;

/// Narrower than this, nobody could read it.
const LEAST: usize = 16;

/// A part of a line that fits on the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Piece {
    /// Byte and screen column where it starts within the line.
    pub start: usize,
    pub first: usize,
    /// Empty columns before it, so that it stands below the line's text.
    pub indent: usize,
}

/// Breaks a line behind a space where that is possible. `hints` are byte and
/// columns of what stands between its characters.
pub(crate) fn pieces(line: &[u8], tab: usize, width: usize, hints: &[(usize, usize)]) -> Vec<Piece> {
    let mut all = alloc::vec![Piece::default()];
    if line.len().saturating_mul(tab.max(1)) + hints.iter().map(|h| h.1).sum::<usize>() <= width {
        return all;
    }
    let text = indentation(line);
    let own = screen_column(line, text, tab);
    let indent = if own * 2 <= width { own } else { 0 };
    let mut space = None;
    // Tabs only count the text before them.
    let (mut plain, mut before) = (0, 0);
    for (i, b) in line.iter().enumerate() {
        if b & 0xC0 == 0x80 {
            continue;
        }
        let column = plain + before;
        plain = if *b == b'\t' { plain + tab.max(1) - plain % tab.max(1) } else { plain + 1 };
        before += hints.iter().filter(|h| h.0 == i).map(|h| h.1).sum::<usize>();
        let next = plain + before;
        let last = all[all.len() - 1];
        // Spaces may stand beyond the edge, nobody sees them.
        if next - last.first + last.indent > width && !matches!(b, b' ' | b'\t') {
            let (start, first) = space.filter(|(at, _)| *at > last.start.max(text)).unwrap_or((i, column));
            all.push(Piece { start, first, indent });
            space = None;
        }
        if matches!(b, b' ' | b'\t' | b'-' | b',' | b';' | b'/') {
            space = Some((i + 1, next));
        }
    }
    all
}

impl TextEditor {
    /// Columns that fit beside the line numbers, None without wrapping.
    fn wrap_width(&self) -> Option<usize> {
        let room = (self.base.w as i32 - self.gutter_width as i32 - 14).max(0) as usize;
        self.wraps.then(|| (room / self.char_width.max(1) as usize).max(LEAST))
    }

    pub(super) fn pieces_of(&self, row: usize) -> Vec<Piece> {
        match (self.wrap_width(), self.lines.get(row)) {
            (Some(width), Some(line)) => pieces(line, self.tab_width as usize, width, &self.hint_widths(row)),
            _ => alloc::vec![Piece::default()],
        }
    }

    pub(super) fn count_pieces(&self, row: usize) -> usize {
        if self.wraps { self.pieces_of(row).len() } else { 1 }
    }

    /// The part of the line that has the byte, and its number.
    pub(super) fn piece_at(&self, row: usize, col: usize) -> (usize, Piece) {
        let all = self.pieces_of(row);
        let at = all.iter().rposition(|p| p.start <= col).unwrap_or(0);
        (at, all[at])
    }

    /// Row on the screen, counted from the top of the text.
    pub(super) fn screen_row(&self, row: usize, col: usize) -> usize {
        self.visible_index_for_row(row) + if self.wraps { self.piece_at(row, col).0 } else { 0 }
    }

    /// Column on the screen without scrolling.
    pub(super) fn shown_at(&self, row: usize, col: usize) -> usize {
        let piece = self.piece_at(row, col).1;
        self.screen_column(row, col) - piece.first + piece.indent
    }

    /// The byte below a column of a row on the screen, and the row of the text.
    pub(super) fn text_at(&self, screen_row: usize, column: usize) -> (usize, usize) {
        let (row, number) = self.place_for_visible_index(screen_row);
        let line = &self.lines[row];
        let all = self.pieces_of(row);
        let piece = all[number.min(all.len() - 1)];
        let col = self.byte_at(row, column.saturating_sub(piece.indent) + piece.first);
        match all.get(number + 1) {
            // Its end already belongs to the next part.
            Some(next) if col >= next.start => (row, super::text_columns::previous_char(line, next.start)),
            _ => (row, col),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts<'a>(line: &'a str, width: usize) -> Vec<&'a str> {
        let all = pieces(line.as_bytes(), 4, width, &[]);
        let ends = all.iter().skip(1).map(|p| p.start).chain([line.len()]);
        all.iter().zip(ends).map(|(p, end)| &line[p.start..end]).collect()
    }

    #[test]
    fn lines_break_behind_words() {
        assert_eq!(parts("one two three four", 9), ["one two ", "three ", "four"]);
        assert_eq!(parts("short", 9), ["short"]);
        assert_eq!(parts("", 9), [""]);
        // Without a space it breaks anywhere, but never inside a character.
        assert_eq!(parts("äöüäöüäöüäöü", 5), ["äöüäö", "üäöüä", "öü"]);
        // Spaces at the edge do not begin a row.
        assert_eq!(parts("12345    6", 5), ["12345    ", "6"]);
    }

    #[test]
    fn the_rest_stands_below_the_text() {
        let all = pieces(b"    let value = other + more;", 4, 16, &[]);
        assert_eq!(all[1], Piece { start: 16, first: 16, indent: 4 });
        assert!(all.iter().skip(1).all(|p| p.indent == 4));
        // A deep line gets the whole width.
        assert!(pieces(b"            abc def ghi jkl", 4, 16, &[]).iter().all(|p| p.indent == 0));
    }

    #[test]
    fn every_place_is_found_where_it_is_shown() {
        let mut editor = TextEditor::new(crate::control::ControlBase::new(1, 0, 0, 0, 220, 200));
        editor.set_text("short\n\n    one two\tthree four five six seven eight nine ten eleven äöü\nend".as_bytes());
        editor.wraps = true;
        assert!(editor.count_pieces(2) > 2);
        let rows = editor.screen_row(3, 0) + 1;
        assert_eq!(rows, 3 + editor.count_pieces(2));
        for (row, line) in editor.lines.clone().iter().enumerate() {
            for col in (0..=line.len()).filter(|c| line.get(*c).is_none_or(|b| b & 0xC0 != 0x80)) {
                let shown = (editor.screen_row(row, col), editor.shown_at(row, col));
                assert_eq!(editor.text_at(shown.0, shown.1), (row, col));
            }
        }
        // Down goes through the parts of a long line, up comes back.
        (editor.cursor_row, editor.cursor_col) = (2, 6);
        for _ in 0..2 {
            editor.move_caret(crate::control::KEY_DOWN, false, false);
        }
        assert_eq!((editor.cursor_row, editor.screen_row(2, editor.cursor_col)), (2, 4));
        for _ in 0..2 {
            editor.move_caret(crate::control::KEY_UP, false, false);
        }
        assert_eq!((editor.cursor_row, editor.cursor_col), (2, 6));
    }
}
