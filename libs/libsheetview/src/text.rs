//! Breaks the text of a cell into lines.
use crate::frame::{Face, Letters};
use alloc::vec::Vec;

/// At spaces, and inside of words that are wider than the cell.
pub fn lines<'a>(letters: &dyn Letters, face: Face, text: &'a str, room: i32) -> Vec<&'a str> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let paragraph = paragraph.strip_suffix('\r').unwrap_or(paragraph);
        let mut rest = paragraph;
        loop {
            // Most cells have one line
            if room <= 0 || letters.width(face, rest) <= room {
                lines.push(rest);
                break;
            }
            let (mut end, mut width) = (0, 0);
            for word in rest.split_inclusive(' ') {
                width += letters.width(face, word);
                let bare = width - (word.len() - word.trim_end().len()) as i32 * letters.width(face, " ");
                if bare > room {
                    break;
                }
                end += word.len();
            }
            if end == 0 {
                end = longest(letters, face, rest, room);
            }
            lines.push(rest[..end].trim_end());
            rest = &rest[end..];
            if rest.is_empty() || lines.len() > 2000 {
                break;
            }
        }
    }
    lines
}

/// How much of a text fits, at least one letter.
fn longest(letters: &dyn Letters, face: Face, text: &str, room: i32) -> usize {
    let ends: Vec<usize> = text.char_indices().map(|(at, c)| at + c.len_utf8()).collect();
    let fits = ends.partition_point(|&end| letters.width(face, &text[..end]) <= room);
    ends[fits.saturating_sub(1).min(ends.len() - 1)]
}
