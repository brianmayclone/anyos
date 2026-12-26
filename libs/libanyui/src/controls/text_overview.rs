//! What is where in a text: a bar beside changed lines, and marks at the right
//! edge that stand for the whole length of the text.

use alloc::vec::Vec;

use super::text_columns::{block_end, opens_block};
use super::text_editor::{FoldRange, Selection, TextEditor, MARK_HERE, MARK_NOTED, MARK_SET};
use crate::draw::{fill_rect, Surface};
use crate::theme::{scale, scale_i32, ThemeColors};

/// Kinds of changed lines.
const NEW: u32 = 1;
const GONE: u32 = 3;
/// Width of the marks at the right edge.
const EDGE: u32 = 4;

impl TextEditor {
    /// Pairs of line and kind: 1 is a new line, 2 a changed one, 3 a place
    /// above which lines are gone.
    pub fn set_changes(&mut self, changes: Vec<(u32, u32)>) {
        self.changes = changes;
        self.base.mark_dirty();
    }

    pub(super) fn draw_change(&self, surface: &Surface, row: usize, (x, y): (i32, i32), height: u32, colors: &ThemeColors) {
        let Ok(at) = self.changes.binary_search_by_key(&(row as u32), |c| c.0) else { return };
        let kind = self.changes[at].1;
        let width = scale(3);
        if kind == GONE {
            return fill_rect(surface, x, y - scale_i32(1), width * 3, scale(3), colors.destructive);
        }
        fill_rect(surface, x, y, width, height, if kind == NEW { colors.success } else { colors.accent });
    }

    /// Marks of the whole text at the right edge. `(x, y, w, h)` is the inside
    /// of the control.
    pub(super) fn draw_overview(&self, surface: &Surface, (x, y, w, h): (i32, i32, u32, u32), content: u32, colors: &ThemeColors) {
        if !self.overview {
            return;
        }
        // A short text is not stretched over the whole height.
        let height = h.min(content) as usize;
        let shown = self.visible_line_count();
        let plain = self.folded_ranges.is_empty() && !self.wraps;
        let mut last = (u32::MAX, i32::MIN);
        let mut mark = |row: usize, color: u32, left: u32, width: u32, tall: u32| {
            let index = if plain { row } else { self.visible_index_for_row(row) };
            let top = y + (index.min(shown - 1) * height / shown) as i32;
            // Many lines can share one place.
            if last != (color, top) {
                last = (color, top);
                fill_rect(surface, x + w as i32 - scale_i32((EDGE * 2 + 1 - left) as i32), top, scale(width), scale(tall), color);
            }
        };
        for &(row, kind) in &self.changes {
            let color = match kind {
                NEW => colors.success,
                GONE => colors.destructive,
                _ => colors.accent,
            };
            mark(row as usize, color, 0, EDGE - 1, 2);
        }
        for &(row, kind) in self.marks.iter().flatten() {
            let color = match kind {
                k if k & MARK_HERE != 0 => colors.warning,
                k if k & MARK_SET != 0 => colors.destructive,
                k if k & MARK_NOTED != 0 => colors.accent,
                _ => continue,
            };
            mark(row as usize, color, EDGE, EDGE, 3);
        }
        for &row in self.found_rows().iter() {
            mark(row, colors.warning, EDGE, EDGE, 2);
        }
        for (row, color) in self.diagnostic_rows() {
            mark(row, color, EDGE, EDGE, 3);
        }
        mark(self.cursor_row, colors.text_secondary, 0, EDGE * 2, 1);
    }

    /// Folds every block, or opens all.
    pub fn fold_all(&mut self, fold: bool) {
        self.folded_ranges.clear();
        if fold {
            let mut row = 0;
            while row < self.lines.len() {
                let end = if opens_block(&self.lines, row) { block_end(&self.lines, row) } else { None };
                match end.filter(|end| *end > row) {
                    Some(end) => {
                        self.folded_ranges.push(FoldRange { start: row, end });
                        row = end + 1;
                    }
                    None => row += 1,
                }
            }
            if let Some(fold) = self.folded_ranges.iter().find(|f| self.cursor_row > f.start && self.cursor_row <= f.end) {
                self.cursor_row = fold.start;
                self.cursor_col = self.cursor_col.min(self.lines[fold.start].len());
                self.selection = None;
            }
            self.carets.clear();
        }
        self.ensure_cursor_visible();
        self.base.mark_dirty();
    }

    /// Selects from one place to another, the caret stands at the second.
    pub fn select(&mut self, from: (usize, usize), to: (usize, usize)) {
        let place = |(row, col): (usize, usize)| {
            let row = row.min(self.lines.len() - 1);
            (row, col.min(self.lines[row].len()))
        };
        let (from, to) = (place(from), place(to));
        // What is selected has to be seen.
        self.folded_ranges.retain(|f| to.0 <= f.start || to.0 > f.end);
        self.carets.clear();
        (self.cursor_row, self.cursor_col) = to;
        self.selection = (from != to).then_some(Selection { start_row: from.0, start_col: from.1, end_row: to.0, end_col: to.1 });
        self.goal = None;
        self.typed = None;
        self.ensure_cursor_visible();
        self.base.mark_dirty();
    }

    /// Start and end of the selection, both at the caret if there is none.
    pub fn selected_range(&self) -> [u32; 4] {
        let caret = (self.cursor_row, self.cursor_col, self.cursor_row, self.cursor_col);
        let (a, b, c, d) = self.selection.as_ref().map_or(caret, Selection::ordered);
        [a as u32, b as u32, c as u32, d as u32]
    }
}
