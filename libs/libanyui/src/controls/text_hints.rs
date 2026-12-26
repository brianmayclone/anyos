//! Small hints between the characters of a line, such as the name of a
//! parameter or the type of a variable. They take up room on the screen but
//! are no part of the text.
//!
//! A hint stands before the character of its byte. The caret at this byte
//! stands before the hint, the character behind it.

use alloc::vec::Vec;

use super::text_columns::{byte_at, class, screen_column};
use super::text_editor::TextEditor;

/// The hints of one line and the text they were made for.
pub(super) struct LineHints {
    row: usize,
    text: Vec<u8>,
    hints: Vec<(usize, Vec<u8>)>,
}

/// Its characters, and half a column on both sides.
pub(super) fn width(hint: &[u8]) -> usize {
    1 + hint.iter().filter(|b| **b & 0xC0 != 0x80).count()
}

/// Where a byte is after the line has changed at one place. None if it was in
/// the part that is gone.
fn moved(old: &[u8], new: &[u8], at: usize) -> Option<usize> {
    let same = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let rest = old[same..].iter().rev().zip(new[same..].iter().rev()).take_while(|(a, b)| a == b).count();
    let word = |line: &[u8], i: usize| line.get(i).is_some_and(|b| class(*b) == 1);
    // A longer name takes the hint behind it along.
    let grown = at == same && new.len() > old.len() && at > 0 && word(new, at - 1) && word(new, at) && !word(old, at);
    match at {
        _ if at <= same && !grown => Some(at),
        _ if old.len() - at <= rest => Some(at + new.len() - old.len()),
        _ => None,
    }
}

impl TextEditor {
    /// Replaces all hints. `data` has a line "row byte text" for each of them.
    pub fn set_hints(&mut self, data: &[u8]) {
        let had = !self.hints.is_empty();
        self.hints.clear();
        self.hinted_lines = self.lines.len();
        let number = |part: &[u8]| core::str::from_utf8(part).ok()?.parse::<usize>().ok();
        let mut all: Vec<(usize, usize, &[u8])> = data
            .split(|b| *b == b'\n')
            .filter_map(|line| {
                let mut parts = line.splitn(3, |b| *b == b' ');
                let (row, at) = (number(parts.next()?)?, number(parts.next()?)?);
                let text = parts.next().filter(|t| !t.is_empty())?;
                let line = self.lines.get(row)?;
                let inside = at <= line.len() && line.get(at).is_none_or(|b| b & 0xC0 != 0x80);
                inside.then_some((row, at, text))
            })
            .collect();
        all.sort_by_key(|(row, at, _)| (*row, *at));
        for (row, at, text) in all {
            if self.hints.last().is_none_or(|l| l.row != row) {
                self.hints.push(LineHints { row, text: self.lines[row].clone(), hints: Vec::new() });
            }
            if let Some(line) = self.hints.last_mut() {
                line.hints.push((at, text.to_vec()));
            }
        }
        if had || !self.hints.is_empty() {
            self.base.mark_dirty();
        }
    }

    /// Byte and text of the hints of a row. While it is edited they move along
    /// until they are told again.
    pub(super) fn hints_of(&self, row: usize) -> Vec<(usize, &[u8])> {
        let Some(line) = self.lines.get(row).filter(|_| !self.hints.is_empty()) else { return Vec::new() };
        let find = |row: usize| self.hints.binary_search_by_key(&row, |l| l.row).ok().map(|i| &self.hints[i]);
        // Those below an edit have moved by the lines it added.
        let below = (row + self.hinted_lines).checked_sub(self.lines.len()).and_then(find);
        let known = [find(row), below];
        let Some(own) = known.iter().flatten().find(|l| l.text == *line).or(known.iter().flatten().next()) else {
            return Vec::new();
        };
        own.hints.iter().filter_map(|(at, text)| Some((moved(&own.text, line, *at)?, &text[..]))).collect()
    }

    /// Byte and columns of the hints of a row.
    pub(super) fn hint_widths(&self, row: usize) -> Vec<(usize, usize)> {
        self.hints_of(row).iter().map(|(at, text)| (*at, width(text))).collect()
    }

    /// Screen column of the caret before a byte.
    pub(super) fn screen_column(&self, row: usize, col: usize) -> usize {
        let hints: usize = self.hints_of(row).iter().filter(|h| h.0 < col).map(|h| width(h.1)).sum();
        self.text_column(row, col) + hints
    }

    /// Screen column of the character at a byte, behind its hints.
    pub(super) fn letter_column(&self, row: usize, col: usize) -> usize {
        let hints: usize = self.hints_of(row).iter().filter(|h| h.0 <= col).map(|h| width(h.1)).sum();
        self.text_column(row, col) + hints
    }

    /// The column that a file knows, without hints.
    pub(super) fn text_column(&self, row: usize, col: usize) -> usize {
        self.lines.get(row).map_or(0, |line| screen_column(line, col, self.tab_width as usize))
    }

    /// The byte at a column of the screen. A hint counts to the byte behind it.
    pub(super) fn byte_at(&self, row: usize, column: usize) -> usize {
        let mut before = 0;
        for (at, width) in self.hint_widths(row) {
            let start = self.text_column(row, at) + before;
            if column < start {
                break;
            }
            if column < start + width {
                return at;
            }
            before += width;
        }
        byte_at(&self.lines[row], column - before, self.tab_width as usize)
    }

    pub(super) fn draw_hints(
        &self,
        surface: &crate::draw::Surface,
        row: usize,
        (x, y): (i32, i32),
        (char_width, height): (u32, u32),
        (pad, size): (i32, u16),
        colors: (u32, u32),
    ) {
        let mut before = 0;
        for (at, text) in self.hints_of(row) {
            let width = width(text);
            let left = x + ((self.text_column(row, at) + before) as u32 * char_width) as i32;
            before += width;
            let (gap, radius) = (crate::theme::scale(2), crate::theme::scale(4));
            crate::draw::fill_rounded_rect(
                surface,
                left + 1,
                y + gap as i32,
                (width as u32 * char_width).saturating_sub(2),
                height.saturating_sub(2 * gap),
                radius,
                colors.1,
            );
            crate::draw::draw_text_ex(surface, left + char_width as i32 / 2, y + pad, colors.0, text, self.font_id, size);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor(text: &str, hints: &str) -> TextEditor {
        let mut editor = TextEditor::new(crate::control::ControlBase::new(1, 0, 0, 0, 400, 200));
        editor.set_text(text.as_bytes());
        editor.set_hints(hints.as_bytes());
        editor
    }

    #[test]
    fn hints_take_up_room() {
        let mut e = editor("let x = f(5);\n\tlet \u{e4} = 1;", "0 10 by:\n0 5 : i32\n1 7 : u8\n9 0 no\n0 99 no\n1 6 no\nbad");
        assert_eq!(e.hints_of(0), [(5, &b": i32"[..]), (10, &b"by:"[..])]);
        assert_eq!((e.screen_column(0, 5), e.letter_column(0, 5), e.screen_column(0, 6)), (5, 11, 12));
        assert_eq!((e.screen_column(0, 10), e.letter_column(0, 10)), (16, 20));
        // Every place is found again, and a hint counts to what is behind it.
        for wraps in [false, true] {
            e.wraps = wraps;
            for (row, line) in e.lines.clone().iter().enumerate() {
                for col in (0..=line.len()).filter(|c| line.get(*c).is_none_or(|b| b & 0xC0 != 0x80)) {
                    assert_eq!(e.text_at(e.screen_row(row, col), e.shown_at(row, col)), (row, col), "{wraps}");
                }
            }
        }
        assert_eq!([4, 5, 10, 11, 12].map(|c| e.byte_at(0, c)), [4, 5, 5, 5, 6]);
        assert_eq!(e.byte_at(0, 99), 13);
        e.set_hints(b"");
        assert_eq!(e.screen_column(0, 10), 10);
    }

    #[test]
    fn hints_move_along_while_typing() {
        let e = |now: &str| {
            let mut e = editor("one\nlet x = f(5);", "1 5 : i32\n1 10 by:");
            e.lines.replace(now.lines().map(|l| l.as_bytes().to_vec()).collect());
            let row = e.lines.len() - 1;
            e.hints_of(row).iter().map(|h| h.0).collect::<Vec<_>>()
        };
        assert_eq!(e("one\nlet x = f(5);"), [5, 10]);
        assert_eq!(e("one\nlet xy = f(5);"), [6, 11]);
        assert_eq!(e("one\nlet x = f(15);"), [5, 10]);
        assert_eq!(e("one\nlet x = ff(5);"), [5, 11]);
        assert_eq!(e("one\nlet x = f(5); // more"), [5, 10]);
        assert_eq!(e("new\none\nlet x = f(5);"), [5, 10]);
        assert_eq!(e("one\nlet x;"), [5]);
        assert!(e("one\n").is_empty());
    }

    #[test]
    fn long_lines_break_with_their_hints() {
        let mut e = editor("call(first, second, third, fourth);", "0 5 alpha:\n0 12 beta:\n0 20 gamma:\n0 27 delta:");
        e.base.w = 220;
        e.wraps = true;
        assert!(e.count_pieces(0) > 2);
        for piece in e.pieces_of(0).iter().skip(1) {
            assert_eq!(piece.first, e.screen_column(0, piece.start));
        }
        for col in 0..=35 {
            assert_eq!(e.text_at(e.screen_row(0, col), e.shown_at(0, col)), (0, col));
        }
    }
}
