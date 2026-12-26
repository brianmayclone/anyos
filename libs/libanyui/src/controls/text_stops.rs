//! Places in an inserted text that Tab leads to, one after the other. The same
//! place can stand in the text several times; each then gets a caret.

use alloc::boxed::Box;
use alloc::vec::Vec;

use super::text_editor::TextEditor;

/// Row and byte.
type Position = (usize, usize);
/// Start and end, counted in bytes from the start of the whole text.
type Range = (usize, usize);

/// Changes since the last step only happened at the present place, so that the
/// length of the text tells where the others are.
#[derive(Clone)]
pub(super) struct Stops {
    length: usize,
    groups: Vec<Vec<Range>>,
    current: usize,
    /// The ones around it, which go on afterwards.
    outer: Option<Box<Stops>>,
}

impl Stops {
    /// Moves everything by what was typed. False if it was typed elsewhere.
    fn follow(&mut self, length: usize, caret: usize) -> bool {
        let own = self.groups[self.current].clone();
        let grown = length as isize - self.length as isize;
        if own.is_empty() || grown % own.len() as isize != 0 {
            return false;
        }
        let each = grown / own.len() as isize;
        if own.iter().any(|r| ((r.1 - r.0) as isize) < -each) {
            return false;
        }
        let moved = |at: usize, times: usize| (at as isize + each * times as isize) as usize;
        for (number, group) in self.groups.iter_mut().enumerate() {
            group.retain_mut(|(a, b)| {
                if number == self.current {
                    let before = own.iter().filter(|r| r.0 < *a).count();
                    (*a, *b) = (moved(*a, before), moved(*b, before + 1));
                    return true;
                }
                // Two empty places can stand side by side.
                let behind = own.iter().filter(|r| *a >= r.1 && (*a > r.0 || number > self.current)).count();
                let within = own.iter().filter(|r| r.0 <= *a && *b <= r.1 && (*a, *b) != **r && r.0 < r.1).count();
                if within > 0 && each != 0 && own.iter().any(|r| r.0 <= *a && *b <= r.1 && *a < r.1) {
                    // It stood in what was typed over.
                    return false;
                }
                let around = own.iter().filter(|r| *a <= r.0 && r.1 <= *b && *a < *b).count();
                (*a, *b) = (moved(*a, behind), moved(*b, behind + around));
                true
            });
        }
        self.length = length;
        self.groups[self.current].iter().any(|r| (r.0..=r.1).contains(&caret))
    }
}

impl TextEditor {
    pub(crate) fn text_length(&self) -> usize {
        self.lines.iter().map(|l| l.len() + 1).sum::<usize>() - 1
    }

    fn offset(&self, (row, col): Position) -> usize {
        self.lines[..row].iter().map(|l| l.len() + 1).sum::<usize>() + col
    }

    fn position(&self, mut offset: usize) -> Position {
        for (row, line) in self.lines.iter().enumerate() {
            if offset <= line.len() {
                return (row, offset);
            }
            offset -= line.len() + 1;
        }
        let row = self.lines.len() - 1;
        (row, self.lines[row].len())
    }

    /// Replaces a range by a text with places to fill in, as one undoable
    /// step. `groups` holds the ranges within the text, in the order of Tab.
    pub fn insert_with_stops(&mut self, start: Position, end: Position, text: &[u8], groups: Vec<Vec<Range>>) {
        if start > end || end.0 >= self.lines.len() || end.1 > self.lines[end.0].len() {
            return;
        }
        let (length, caret) = (self.text_length(), self.offset((self.cursor_row, self.cursor_col)));
        let outer = self.stops.take().filter(|s| s.clone().follow(length, caret)).map(Box::new);
        self.drop_carets();
        self.selection = None;
        self.replace_range(start, end, text);
        let base = self.offset(start);
        let inside = |r: &Range| r.0 <= r.1 && r.1 <= text.len();
        let groups: Vec<Vec<Range>> = groups
            .into_iter()
            .map(|g| g.into_iter().filter(inside).map(|r| (base + r.0, base + r.1)).collect())
            .filter(|g: &Vec<Range>| !g.is_empty())
            .collect();
        if let Some(first) = groups.first() {
            self.select_offsets(first);
        }
        self.stops = if groups.len() > 1 {
            Some(Stops { length: self.text_length(), groups, current: 0, outer })
        } else {
            outer.map(|o| *o)
        };
    }

    fn select_offsets(&mut self, ranges: &[Range]) {
        let ranges: Vec<_> = ranges.iter().map(|r| (self.position(r.0), self.position(r.1))).collect();
        self.select_ranges(&ranges);
    }

    /// Goes to the next place or back. False if there is none, or if the caret
    /// has gone elsewhere; then it is over.
    pub fn step_stop(&mut self, back: bool) -> bool {
        let Some(mut stops) = self.stops.take() else { return false };
        if !stops.follow(self.text_length(), self.offset((self.cursor_row, self.cursor_col))) {
            self.stops = stops.outer.map(|o| *o);
            return self.step_stop(back);
        }
        let count = stops.groups.len();
        let filled = |i: &usize| !stops.groups[*i].is_empty();
        let next = if back { (0..stops.current).rev().find(filled) } else { (stops.current + 1..count).find(filled) };
        if let Some(next) = next {
            stops.current = next;
        }
        self.select_offsets(&stops.groups[stops.current]);
        // The last one is where the caret stays.
        self.stops = if stops.current + 1 < count { Some(stops) } else { stops.outer.map(|o| *o) };
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::{Control, KEY_BACKSPACE, KEY_ESCAPE, KEY_TAB, MOD_SHIFT};

    fn editor(text: &str) -> TextEditor {
        let mut editor = TextEditor::new(crate::control::ControlBase::new(1, 0, 0, 0, 400, 200));
        editor.set_text(text.as_bytes());
        editor
    }

    fn text(e: &TextEditor) -> String {
        String::from_utf8(e.lines.join(&b'\n')).unwrap()
    }

    fn typed(e: &mut TextEditor, text: &str) {
        text.chars().for_each(|c| {
            e.handle_key_down(0, c as u32, 0);
        });
    }

    fn tab(e: &mut TextEditor, back: bool) {
        e.handle_key_down(KEY_TAB, 9, if back { MOD_SHIFT } else { 0 });
    }

    #[test]
    fn tab_goes_from_place_to_place() {
        let mut e = editor("a\n  fo\nz");
        let body = "for (i = 0; i < n; i++) {\n    \n  }";
        let at = |s: &str, from: usize| body[from..].find(s).unwrap() + from;
        let i = [at("i =", 0), at("i <", 0), at("i++", 0)].map(|x| (x, x + 1)).to_vec();
        let n = vec![(at("n;", 0), at("n;", 0) + 1)];
        let end = vec![(at("\n  }", 0), at("\n  }", 0))];
        e.insert_with_stops((1, 2), (1, 4), body.as_bytes(), vec![i, n, end]);
        typed(&mut e, "row");
        assert_eq!(e.lines[1], b"  for (row = 0; row < n; row++) {");
        tab(&mut e, false);
        typed(&mut e, "10");
        tab(&mut e, true);
        // Back at the first one it can be typed again.
        typed(&mut e, "y");
        tab(&mut e, false);
        tab(&mut e, false);
        typed(&mut e, "x");
        assert_eq!(text(&e), "a\n  for (y = 0; y < 10; y++) {\n    x\n  }\nz");
        // It is over, Tab indents again.
        tab(&mut e, false);
        assert!(e.lines[2].starts_with(b"    x "));
    }

    #[test]
    fn places_side_by_side_and_within_each_other() {
        let mut e = editor("");
        e.insert_with_stops((0, 0), (0, 0), b"()", vec![vec![(1, 1)], vec![(1, 1)], vec![(2, 2)]]);
        typed(&mut e, "a");
        tab(&mut e, false);
        typed(&mut e, "b");
        tab(&mut e, false);
        typed(&mut e, ";");
        assert_eq!(text(&e), "(ab);");
        // The second place lies within the first.
        for (over, want) in [(true, "[x]!"), (false, "[one y]!")] {
            let mut e = editor("");
            e.insert_with_stops((0, 0), (0, 0), b"[one two]", vec![vec![(1, 8)], vec![(5, 8)], vec![(9, 9)]]);
            if over {
                typed(&mut e, "x");
            } else {
                tab(&mut e, false);
                typed(&mut e, "y");
            }
            tab(&mut e, false);
            typed(&mut e, "!");
            assert_eq!(text(&e), want);
        }
    }

    #[test]
    fn one_within_another() {
        let mut e = editor("");
        e.insert_with_stops((0, 0), (0, 0), b"if a {  }", vec![vec![(3, 4)], vec![(7, 7)], vec![(9, 9)]]);
        typed(&mut e, "f");
        e.insert_with_stops((0, 3), (0, 4), b"foo(x, y)", vec![vec![(4, 5)], vec![(7, 8)], vec![(9, 9)]]);
        for word in ["1", "2", "?", "z", ";"] {
            typed(&mut e, word);
            tab(&mut e, false);
        }
        assert!(text(&e).starts_with("if foo(1, 2)? { z };"), "{}", text(&e));
    }

    #[test]
    fn it_ends_when_the_caret_leaves() {
        let start = || {
            let mut e = editor("one\n");
            e.insert_with_stops((1, 0), (1, 0), b"f(a, b)", vec![vec![(2, 3)], vec![(5, 6)], vec![(7, 7)]]);
            e
        };
        let mut e = start();
        e.handle_key_down(KEY_BACKSPACE, 0, 0);
        tab(&mut e, false);
        typed(&mut e, "c");
        assert_eq!(text(&e), "one\nf(, c)");
        let mut e = start();
        e.set_cursor(0, 0);
        e.selection = None;
        tab(&mut e, false);
        assert!(e.lines[0].ends_with(b" one"));
        let mut e = start();
        e.handle_key_down(KEY_ESCAPE, 0, 0);
        assert!(!e.step_stop(false));
    }
}
