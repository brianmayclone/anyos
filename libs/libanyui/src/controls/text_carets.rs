//! Several carets at once. The text editor has one main caret; the others wait
//! here and take its place one after the other for each change.

use super::text_columns::class;
use super::text_editor::{Selection, TextEditor};
use super::text_lines::same_names;
use alloc::vec::Vec;
use core::cmp::Reverse;

type Place = (usize, usize);

/// Where new carets come from.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum CaretCommand {
    Above,
    Below,
    /// The next place with the selected text.
    Next,
    /// All places with the selected text.
    All,
}

impl CaretCommand {
    pub(crate) fn from_number(number: u32) -> Option<Self> {
        Some(match number {
            0 => Self::Above,
            1 => Self::Below,
            2 => Self::Next,
            3 => Self::All,
            _ => return None,
        })
    }
}

/// What the pressed mouse button does while it moves.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Drag {
    None,
    Text,
    /// A box from this row and screen column on, and whether it has a size.
    Box(usize, usize, bool),
}

#[derive(Clone)]
pub(super) struct Caret {
    at: Place,
    selection: Option<Selection>,
    goal: Option<usize>,
}

impl Caret {
    fn new(row: usize, from: usize, to: usize) -> Self {
        let selection = Selection { start_row: row, start_col: from, end_row: row, end_col: to };
        Self { at: (row, to), selection: (from != to).then_some(selection), goal: None }
    }

    /// Start and end of what it selects, or its place twice.
    fn range(&self) -> (Place, Place) {
        let selection = self.selection.as_ref().filter(|s| !s.is_empty());
        selection.map_or((self.at, self.at), |s| {
            let (row, col, end_row, end_col) = s.ordered();
            ((row, col), (end_row, end_col))
        })
    }

    fn touches(&self, other: &Self) -> bool {
        let (a, b) = (self.range(), other.range());
        let empty = a.0 == a.1 || b.0 == b.1;
        a.0 < b.1 && b.0 < a.1 || empty && a.0 <= b.1 && b.0 <= a.1
    }

    /// Takes over what the other one selects.
    fn join(&mut self, other: &Self) {
        let (a, b) = (self.range(), other.range());
        let (start, end) = (a.0.min(b.0), a.1.max(b.1));
        if (start, end) == a {
            return;
        }
        let back = self.at == start;
        let (from, to) = if back { (end, start) } else { (start, end) };
        self.selection = Some(Selection { start_row: from.0, start_col: from.1, end_row: to.0, end_col: to.1 });
        self.at = to;
    }
}

impl TextEditor {
    fn main_caret(&self) -> Caret {
        Caret { at: (self.cursor_row, self.cursor_col), selection: self.selection.clone(), goal: self.goal }
    }

    fn put_caret(&mut self, caret: Caret) {
        (self.cursor_row, self.cursor_col) = caret.at;
        self.selection = caret.selection;
        self.goal = caret.goal;
        self.clamp_cursor();
    }

    /// Counts a place from the end of the text and of its line, or back again.
    /// Changes in front of it leave this as it is.
    fn mirror(&self, caret: &mut Caret, back: bool) {
        let place = |(row, col): Place| {
            let other = (self.lines.len() - 1).saturating_sub(row);
            let line = &self.lines[if back { other } else { row.min(self.lines.len() - 1) }];
            (other, line.len().saturating_sub(col))
        };
        caret.at = place(caret.at);
        if let Some(s) = &mut caret.selection {
            (s.start_row, s.start_col) = place((s.start_row, s.start_col));
            (s.end_row, s.end_col) = place((s.end_row, s.end_col));
        }
    }

    /// Runs a change for each caret, from the last to the first one. It gets
    /// the number of the caret in reading order.
    pub(super) fn at_carets(&mut self, mut change: impl FnMut(&mut Self, usize)) {
        if self.carets.is_empty() {
            return change(self, 0);
        }
        let scroll = (self.scroll_x, self.scroll_y);
        let mut all = core::mem::take(&mut self.carets);
        all.push(self.main_caret());
        let mut order: Vec<usize> = (0..all.len()).collect();
        order.sort_by_key(|i| Reverse(all[*i].range()));
        for (done, i) in order.iter().enumerate() {
            self.put_caret(all[*i].clone());
            change(self, order.len() - 1 - done);
            all[*i] = self.main_caret();
            self.mirror(&mut all[*i], false);
        }
        for caret in &mut all {
            self.mirror(caret, true);
        }
        (self.scroll_x, self.scroll_y) = scroll;
        self.set_carets(all);
    }

    /// The last one becomes the main caret. Those that meet become one.
    fn set_carets(&mut self, all: Vec<Caret>) {
        let main = all.len() - 1;
        let mut order: Vec<usize> = (0..all.len()).collect();
        order.sort_by_key(|i| all[*i].range());
        let mut kept: Vec<(usize, Caret)> = Vec::with_capacity(all.len());
        for i in order {
            match kept.last_mut() {
                Some((last, caret)) if caret.touches(&all[i]) => {
                    if i == main {
                        let mut joined = all[i].clone();
                        joined.join(caret);
                        (*last, *caret) = (i, joined);
                    } else {
                        caret.join(&all[i]);
                    }
                }
                _ => kept.push((i, all[i].clone())),
            }
        }
        kept.sort_by_key(|(i, _)| *i);
        self.carets = kept.into_iter().map(|(_, caret)| caret).collect();
        if let Some(caret) = self.carets.pop() {
            self.put_caret(caret);
        }
        self.ensure_cursor_visible();
        self.base.mark_dirty();
    }

    /// Selects several ranges. The first one has the main caret.
    pub(super) fn select_ranges(&mut self, ranges: &[(Place, Place)]) {
        let caret = |&(from, to): &(Place, Place)| {
            let selection = Selection { start_row: from.0, start_col: from.1, end_row: to.0, end_col: to.1 };
            Caret { at: to, selection: (from != to).then_some(selection), goal: None }
        };
        if let Some((first, others)) = ranges.split_first() {
            for &((row, _), _) in ranges {
                self.folded_ranges.retain(|fold| row <= fold.start || row > fold.end);
            }
            self.set_carets(others.iter().chain([first]).map(caret).collect());
        }
    }

    /// Back to the main caret. Tells whether there were others.
    pub(super) fn drop_carets(&mut self) -> bool {
        self.base.mark_dirty();
        !core::mem::take(&mut self.carets).is_empty()
    }

    pub(super) fn deselect(&mut self) {
        self.selection = None;
        self.carets.iter_mut().for_each(|c| c.selection = None);
    }

    pub(super) fn selections(&self) -> impl Iterator<Item = &Selection> {
        self.carets.iter().filter_map(|c| c.selection.as_ref()).chain(&self.selection).filter(|s| !s.is_empty())
    }

    /// The places of the other carets in a row.
    pub(super) fn other_carets(&self, row: usize) -> impl Iterator<Item = usize> + '_ {
        self.carets.iter().filter(move |c| c.at.0 == row).map(|c| c.at.1)
    }

    /// The rows of all carets in reading order.
    pub(super) fn caret_rows(&self) -> Vec<usize> {
        let mut rows: Vec<usize> = self.carets.iter().map(|c| c.at.0).chain([self.cursor_row]).collect();
        rows.sort();
        rows
    }

    /// What all carets select, one below the other.
    pub(super) fn selected_texts(&self) -> Option<Vec<u8>> {
        let mut all: Vec<&Selection> = self.selections().collect();
        all.sort_by_key(|s| s.ordered());
        let texts: Vec<Vec<u8>> = all.iter().filter_map(|s| self.text_of(s)).collect();
        (!texts.is_empty()).then(|| texts.join(&b'\n'))
    }

    /// Copies what is selected. False without a selection.
    pub fn copy(&self) -> bool {
        let text = self.selected_texts();
        if let Some(text) = &text {
            crate::compositor::clipboard_set(text);
        }
        text.is_some()
    }

    pub fn cut(&mut self) -> bool {
        if self.read_only || !self.copy() {
            return false;
        }
        self.push_undo();
        self.at_carets(|t, _| {
            t.delete_selection();
        });
        true
    }

    /// Writes the text at every caret as one undoable step. Each one gets its
    /// own line if there are as many lines as carets.
    pub fn paste(&mut self, data: &[u8]) {
        if self.read_only {
            return;
        }
        self.push_undo();
        let text = data.strip_suffix(b"\n").unwrap_or(data);
        let lines: Vec<&[u8]> = text.split(|b| *b == b'\n').collect();
        let each = !self.carets.is_empty() && lines.len() == self.carets.len() + 1;
        self.at_carets(|t, nth| {
            t.delete_selection();
            t.clamp_cursor();
            t.insert_text_at_cursor(if each { lines[nth] } else { data });
        });
    }

    /// Replaces what stands before each caret, if it is the same everywhere.
    pub(super) fn replace_before_carets(&mut self, old: &[u8], new: &[u8]) {
        self.at_carets(|t, _| {
            let (row, col) = (t.cursor_row, t.cursor_col);
            if t.lines[row][..col].ends_with(old) {
                t.selection = Caret::new(row, col - old.len(), col).selection;
                t.delete_selection();
                t.insert_text_at_cursor(new);
            }
        });
    }

    /// Adds carets. Returns how many there are now.
    pub fn add_carets(&mut self, command: CaretCommand) -> usize {
        self.clamp_cursor();
        self.typed = None;
        match command {
            CaretCommand::Above | CaretCommand::Below => self.caret_beside(command == CaretCommand::Above),
            _ => self.carets_at_matches(command == CaretCommand::All),
        }
        self.carets.len() + 1
    }

    /// One in the row above or below. Going back takes the last one away.
    fn caret_beside(&mut self, above: bool) {
        let row = self.cursor_row;
        let to = if above { self.previous_visible_row(row) } else { self.next_visible_row(row) };
        if to == row || to >= self.lines.len() {
            return;
        }
        let mut all = core::mem::take(&mut self.carets);
        if all.last().is_some_and(|c| c.at.0 == to) {
            return self.set_carets(all);
        }
        let goal = self.goal.unwrap_or_else(|| self.screen_column(row, self.cursor_col));
        self.goal = Some(goal);
        all.push(self.main_caret());
        let col = self.byte_at(to, goal);
        all.push(Caret { goal: Some(goal), ..Caret::new(to, col, col) });
        self.set_carets(all);
    }

    fn carets_at_matches(&mut self, every: bool) {
        let main = self.main_caret().range();
        let (row, from, to) = (main.0 .0, main.0 .1, main.1 .1);
        if main.1 .0 != row {
            return;
        }
        let line = &self.lines[row];
        let start = from - line[..from].iter().rev().take_while(|b| class(**b) == 1).count();
        let end = to + line[to..].iter().take_while(|b| class(**b) == 1).count();
        if from == to {
            // The first step selects the name.
            if start == end {
                return;
            }
            self.put_caret(Caret::new(row, start, end));
            self.base.mark_dirty();
            if !every {
                return;
            }
        }
        let (from, to) = if from == to { (start, end) } else { (from, to) };
        let text = self.lines[row][from..to].to_vec();
        let whole = (from, to) == (start, end) && text.iter().all(|b| class(*b) == 1);
        let mut found = Vec::new();
        for (row, line) in self.lines.iter().enumerate() {
            if whole {
                found.extend(same_names(line, &text).map(|(a, b)| (row, a, b)));
                continue;
            }
            let mut at = 0;
            while at + text.len() <= line.len() {
                if line[at..].starts_with(&text) {
                    found.push((row, at, at + text.len()));
                    at += text.len();
                } else {
                    at += 1;
                }
            }
        }
        let here = Caret::new(row, from, to);
        let mut all = core::mem::take(&mut self.carets);
        if every {
            all = found.iter().filter(|f| **f != (row, from, to)).map(|f| Caret::new(f.0, f.1, f.2)).collect();
            all.push(here);
        } else {
            let after = found.partition_point(|f| *f <= (row, from, to));
            found.rotate_left(after);
            let next = found.iter().map(|f| Caret::new(f.0, f.1, f.2)).find(|new| !new.touches(&here) && !all.iter().any(|c| c.touches(new)));
            all.push(here);
            all.extend(next);
        }
        for caret in &all {
            let row = caret.at.0;
            self.folded_ranges.retain(|fold| row <= fold.start || row > fold.end);
        }
        self.set_carets(all);
    }

    /// Sets a caret with the mouse, or takes the one there away.
    pub(super) fn toggle_caret(&mut self, (row, col): Place) {
        let new = Caret::new(row, col, col);
        let mut all = core::mem::take(&mut self.carets);
        all.push(self.main_caret());
        let before = all.len();
        all.retain(|c| !c.touches(&new));
        if all.len() == before || all.is_empty() {
            all.push(new);
        }
        self.set_carets(all);
    }

    /// Selects the same columns in all rows between two places. Lines that end
    /// before the box are left out.
    pub(super) fn select_box(&mut self, from: Place, to: Place) {
        let mut all = Vec::new();
        let mut row = from.0;
        loop {
            let line = &self.lines[row];
            if row == to.0 || self.screen_column(row, line.len()) >= from.1.min(to.1) {
                all.push(Caret::new(row, self.byte_at(row, from.1), self.byte_at(row, to.1)));
            }
            if row == to.0 {
                break;
            }
            let next = if to.0 < row { self.previous_visible_row(row) } else { self.next_visible_row(row) };
            if next == row {
                break;
            }
            row = next;
        }
        if !all.is_empty() {
            self.set_carets(all);
        }
    }
}
