//! Names coloured by what they stand for. The syntax file only knows words;
//! somebody who understands the program tells the rest.

use alloc::vec::Vec;

use super::text_editor::{text_key, ColorSpan, SyntaxDef, TextEditor};

/// Start and end in bytes, and the kind: 1 text, 2 type, 3 function,
/// 4 constant, 5 keyword, 6 comment.
type Name = (u32, u32, u32);

/// The names of a line. They belong to the text they were made for.
pub(super) struct LineNames {
    text: u64,
    names: Vec<Name>,
}

impl TextEditor {
    /// Replaces the names of all lines. For each line `data` holds a count,
    /// then as many names of three numbers.
    pub fn set_names(&mut self, data: &[u32]) {
        self.names.clear();
        let mut rest = data;
        while let Some((&count, tail)) = rest.split_first() {
            let Some(line) = self.lines.get(self.names.len()) else { break };
            let (own, tail) = tail.split_at((count as usize).saturating_mul(3).min(tail.len()));
            let names = own.chunks_exact(3).map(|n| (n[0], n[1], n[2])).collect();
            self.names.push(LineNames { text: text_key(line), names });
            rest = tail;
        }
        self.base.mark_dirty();
    }

    /// The names of a row. A changed line has none until they are told again,
    /// and those below an edit have moved by the lines it added.
    pub(super) fn names_of(&self, row: usize) -> &[Name] {
        if self.names.is_empty() {
            return &[];
        }
        let key = text_key(&self.lines[row]);
        let moved = (row + self.names.len()).checked_sub(self.lines.len());
        let known = [Some(row), moved].into_iter().flatten().filter_map(|at| self.names.get(at));
        known.into_iter().find(|n| n.text == key).map_or(&[], |n| &n.names)
    }
}

/// Lays the names over the parts that the syntax file gave.
pub(super) fn over(parts: Vec<ColorSpan>, names: &[Name], syntax: &SyntaxDef, usual: u32) -> Vec<ColorSpan> {
    if names.is_empty() {
        return parts;
    }
    let color = |kind: u32| match kind {
        2 => syntax.type_color,
        3 => syntax.builtin_color,
        4 => syntax.number_color,
        5 => syntax.keyword_color,
        6 => syntax.comment_color,
        _ => usual,
    };
    let mut all = Vec::with_capacity(parts.len() + names.len());
    for part in parts {
        let mut at = part.start;
        for &(start, end, kind) in names {
            let (start, end) = ((start as usize).max(at), (end as usize).min(part.end));
            if start >= end {
                continue;
            }
            if at < start {
                all.push(ColorSpan { start: at, end: start, color: part.color });
            }
            all.push(ColorSpan { start, end, color: color(kind) });
            at = end;
        }
        if at < part.end {
            all.push(ColorSpan { start: at, end: part.end, color: part.color });
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_lie_over_the_words() {
        let syntax = SyntaxDef::parse(b"type_color=0xFF000002\nbuiltin_color=0xFF000003\n").unwrap();
        let part = |start, end, color| ColorSpan { start, end, color };
        let parts = alloc::vec![part(0, 4, 9), part(4, 12, 1)];
        // One name crosses two parts, one stands inside of the second.
        let all = over(parts, &[(2, 6, 2), (8, 10, 3)], &syntax, 1);
        let got: Vec<_> = all.iter().map(|p| (p.start, p.end, p.color)).collect();
        assert_eq!(got, [(0, 2, 9), (2, 4, 0xFF000002), (4, 6, 0xFF000002), (6, 8, 1), (8, 10, 0xFF000003), (10, 12, 1)]);
    }

    #[test]
    fn names_follow_their_line() {
        let mut editor = TextEditor::new(crate::control::ControlBase::new(1, 0, 0, 0, 200, 200));
        editor.set_text(b"one\ntwo\nthree");
        editor.set_names(&[1, 0, 3, 2, 0, 1, 0, 5, 3]);
        assert_eq!((editor.names_of(0), editor.names_of(1)), (&[(0, 3, 2)][..], &[][..]));
        editor.lines.insert(1, b"new".to_vec());
        assert_eq!(editor.names_of(3), [(0, 5, 3)]);
        editor.lines[3].push(b'!');
        assert!(editor.names_of(3).is_empty());
    }
}
