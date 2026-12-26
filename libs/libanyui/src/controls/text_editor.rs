//! TextEditor — code editor control with syntax highlighting, line numbers,
//! auto-indent, and smooth scrolling.

use super::text_columns::{
    block_end, class, indentation, next_char, next_word, opening_row, opens_block, previous_char, previous_word,
    realigns,
};
use super::chrome::Symbol;
use super::text_carets::{Caret, CaretCommand, Drag};
use super::text_find::{Place, Query, Search, Step};
use super::text_lines::{self, LineCommand, Signs};
use super::text_store::{Change, Lines};
use crate::control::{Control, ControlBase, ControlKind, EventResponse};
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;

// ── Selection ────────────────────────────────────────────────────────

#[derive(Clone)]
pub(super) struct Selection {
    pub(super) start_row: usize,
    pub(super) start_col: usize,
    pub(super) end_row: usize,
    pub(super) end_col: usize,
}

impl Selection {
    /// Return (start_row, start_col, end_row, end_col) in reading order.
    pub(super) fn ordered(&self) -> (usize, usize, usize, usize) {
        if self.start_row < self.end_row
            || (self.start_row == self.end_row && self.start_col <= self.end_col)
        {
            (self.start_row, self.start_col, self.end_row, self.end_col)
        } else {
            (self.end_row, self.end_col, self.start_row, self.start_col)
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.start_row == self.end_row && self.start_col == self.end_col
    }
}

// ── Color span for syntax-highlighted text ───────────────────────────

pub(super) struct ColorSpan {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) color: u32,
}

/// Colours of a line from outside. They belong to the text they were made for.
struct LineColors {
    text: u64,
    /// End in bytes and colour, 0 for the usual one.
    spans: Vec<(u32, u32)>,
}

pub(super) fn text_key(line: &[u8]) -> u64 {
    line.iter()
        .fold(0xcbf29ce484222325, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3))
}

// ── Syntax definition ────────────────────────────────────────────────

pub(crate) struct SyntaxDef {
    keywords: Vec<Vec<u8>>,
    types: Vec<Vec<u8>>,
    builtins: Vec<Vec<u8>>,
    line_comment: Vec<u8>,
    block_comment_start: Vec<u8>,
    block_comment_end: Vec<u8>,
    string_delimiters: Vec<u8>,
    char_delimiter: u8,
    /// Names behind `<` and `</` are keywords.
    tags: bool,
    pub(super) keyword_color: u32,
    pub(super) type_color: u32,
    pub(super) builtin_color: u32,
    string_color: u32,
    pub(super) comment_color: u32,
    pub(super) number_color: u32,
    operator_color: u32,
}

impl SyntaxDef {
    pub fn parse(data: &[u8]) -> Option<SyntaxDef> {
        let mut syn = SyntaxDef {
            keywords: Vec::new(),
            types: Vec::new(),
            builtins: Vec::new(),
            line_comment: Vec::new(),
            block_comment_start: Vec::new(),
            block_comment_end: Vec::new(),
            string_delimiters: Vec::new(),
            char_delimiter: b'\'',
            tags: false,
            keyword_color: 0xFFFF6B6B,
            type_color: 0xFF4ECDC4,
            builtin_color: 0xFFDCDCAA,
            string_color: 0xFFE2B93D,
            comment_color: 0xFF6A737D,
            number_color: 0xFF9B59B6,
            operator_color: 0xFF56B6C2,
        };

        // Split data into lines
        let mut start = 0;
        let len = data.len();
        while start <= len {
            let end = {
                let mut e = start;
                while e < len && data[e] != b'\n' {
                    e += 1;
                }
                e
            };
            let line = &data[start..end];
            // Find the '=' separator
            if let Some(eq_pos) = line.iter().position(|&b| b == b'=') {
                let key = &line[..eq_pos];
                let val = &line[eq_pos + 1..];
                if key == b"keywords" {
                    syn.keywords = split_csv(val);
                } else if key == b"types" {
                    syn.types = split_csv(val);
                } else if key == b"builtins" {
                    syn.builtins = split_csv(val);
                } else if key == b"line_comment" {
                    syn.line_comment = val.to_vec();
                } else if key == b"block_comment_start" {
                    syn.block_comment_start = val.to_vec();
                } else if key == b"block_comment_end" {
                    syn.block_comment_end = val.to_vec();
                } else if key == b"string_delimiters" {
                    syn.string_delimiters = val.to_vec();
                } else if key == b"char_delimiter" {
                    if !val.is_empty() {
                        syn.char_delimiter = val[0];
                    }
                } else if key == b"tags" {
                    syn.tags = val == b"1";
                } else if key == b"keyword_color" {
                    if let Some(c) = parse_hex_color(val) {
                        syn.keyword_color = c;
                    }
                } else if key == b"type_color" {
                    if let Some(c) = parse_hex_color(val) {
                        syn.type_color = c;
                    }
                } else if key == b"builtin_color" {
                    if let Some(c) = parse_hex_color(val) {
                        syn.builtin_color = c;
                    }
                } else if key == b"string_color" {
                    if let Some(c) = parse_hex_color(val) {
                        syn.string_color = c;
                    }
                } else if key == b"comment_color" {
                    if let Some(c) = parse_hex_color(val) {
                        syn.comment_color = c;
                    }
                } else if key == b"number_color" {
                    if let Some(c) = parse_hex_color(val) {
                        syn.number_color = c;
                    }
                } else if key == b"operator_color" {
                    if let Some(c) = parse_hex_color(val) {
                        syn.operator_color = c;
                    }
                }
            }
            start = end + 1;
        }

        Some(syn)
    }
}

// ── Undo / Redo ─────────────────────────────────────────────────────

const MAX_UNDO: usize = 50;

struct UndoState {
    /// What has changed since then.
    changes: Vec<Change>,
    cursor_row: usize,
    cursor_col: usize,
    carets: Vec<Caret>,
}

// ── TextEditor ───────────────────────────────────────────────────────

/// A line highlight entry: line index + background color.
struct LineHighlight {
    line: usize,
    color: u32,
}

/// Marks beside the line numbers. They can be combined.
pub const MARK_SET: u32 = 1;
/// A mark that has no effect at the moment.
pub const MARK_IDLE: u32 = 2;
/// The mark has a condition.
pub const MARK_CONDITION: u32 = 4;
/// The line that comes next in a stopped program.
pub const MARK_HERE: u32 = 8;
/// The line that called the one above it on the stack.
pub const MARK_CALLER: u32 = 16;
/// A bookmark.
pub const MARK_NOTED: u32 = 32;
/// Between the line right of the numbers and the text.
const TEXT_GAP: u32 = 8;
const MARK_COLUMN: u32 = 18;

/// A diagnostic range rendered as a colored underline and gutter marker.
struct DiagnosticMark {
    line: usize,
    column: usize,
    end_line: usize,
    end_column: usize,
    severity: u32,
}

#[derive(Clone)]
pub(super) struct FoldRange {
    pub(super) start: usize,
    pub(super) end: usize,
}

pub struct TextEditor {
    pub(crate) base: ControlBase,
    pub(super) lines: Lines,
    pub(crate) cursor_row: usize,
    pub(crate) cursor_col: usize,
    pub(super) scroll_y: i32,
    pub(super) scroll_x: i32,
    focused: bool,
    pub(super) selection: Option<Selection>,
    /// The carets besides the main one, the newest last.
    pub(super) carets: Vec<Caret>,
    drag: Drag,
    syntax: Option<SyntaxDef>,
    pub(crate) show_line_numbers: bool,
    pub(super) marks: Option<Vec<(u32, u32)>>,
    /// Lines that differ from an older text, see `set_changes`.
    pub(super) changes: Vec<(u32, u32)>,
    /// Shows at the right edge where marks are in the whole text.
    pub(crate) overview: bool,
    /// Ctrl and the wheel belong to the application, as the keys + and -.
    pub(crate) wheel_zooms: bool,
    clicked_mark: Option<usize>,
    pub(super) clicked_note: Option<usize>,
    pub(super) gutter_width: u32,
    pub(crate) line_height: u32,
    pub(crate) tab_width: u32,
    /// Whether to indent with tabs. None does as the text does.
    pub(crate) indents_with_tabs: Option<bool>,
    /// Shows spaces and tabs as faint signs.
    pub(crate) show_blanks: bool,
    /// Long lines go on in the next row.
    pub(crate) wraps: bool,
    /// The first lines of the blocks around the text stay at the top.
    pub(crate) keeps_headings: bool,
    /// Shows the caret although nothing can be typed, to move and select with keys.
    pub(crate) reads_with_caret: bool,
    pub(crate) font_id: u16,
    pub(crate) font_size: u16,
    pub(crate) char_width: u32,
    undo_stack: Vec<UndoState>,
    redo_stack: Vec<UndoState>,
    /// Per-line background highlights (e.g., current RIP in a debugger).
    highlighted_lines: Vec<LineHighlight>,
    diagnostic_marks: Vec<DiagnosticMark>,
    pub(super) folded_ranges: Vec<FoldRange>,
    /// When true, text cannot be edited (navigation and copy still work).
    pub(crate) read_only: bool,
    /// A list of suggestions is open next to the caret. Its navigation keys
    /// only reach the key callback.
    pub(crate) suggesting: bool,
    /// Shift+Enter, Ctrl+Enter and Escape belong to the application.
    pub(crate) submits: bool,
    /// Last pointer position within the control.
    pointer: (i32, i32),
    /// Screen column that moving up and down keeps to.
    pub(super) goal: Option<usize>,
    /// Where the last typed character ended, and its kind. Typing on there
    /// belongs to the same undo step.
    pub(super) typed: Option<(usize, usize, u8)>,
    line_colors: Vec<LineColors>,
    pub(super) names: Vec<super::text_names::LineNames>,
    pub(super) notes: Vec<super::text_notes::Note>,
    pub(super) hints: Vec<super::text_hints::LineHints>,
    /// Where Tab leads to in a text that was just inserted.
    pub(super) stops: Option<super::text_stops::Stops>,
    /// So many lines the text had when they were told.
    pub(super) hinted_lines: usize,
    pub(super) noted_lines: usize,
    pub(super) notes_clickable: bool,
    /// Keys that belong to the application: code, sign and what is held.
    app_keys: Vec<[u32; 3]>,
    /// Background, text, selection, current line, line numbers. 0 is unset.
    palette: [u32; 5],
    /// All matches of this are marked.
    find: Option<Query>,
    /// Whether a line begins within a comment, as far as that is known.
    in_comment: RefCell<Vec<bool>>,
    /// The rows with a match, once somebody has asked.
    found: RefCell<Option<Vec<usize>>>,
}

impl TextEditor {
    pub fn new(base: ControlBase) -> Self {
        let (cw, _) = crate::draw::measure_text_ex(b"M", 4, 13);
        let char_width = if cw > 0 { cw } else { 8 };
        Self {
            base,
            lines: Lines::new(vec![Vec::new()]),
            in_comment: RefCell::default(),
            found: RefCell::default(),
            cursor_row: 0,
            cursor_col: 0,
            scroll_y: 0,
            scroll_x: 0,
            focused: false,
            selection: None,
            carets: Vec::new(),
            drag: Drag::None,
            syntax: None,
            show_line_numbers: true,
            gutter_width: 40,
            line_height: 20,
            tab_width: 4,
            indents_with_tabs: None,
            show_blanks: false,
            wraps: false,
            keeps_headings: false,
            reads_with_caret: false,
            font_id: 4,
            font_size: 13,
            char_width,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            highlighted_lines: Vec::new(),
            diagnostic_marks: Vec::new(),
            folded_ranges: Vec::new(),
            read_only: false,
            suggesting: false,
            submits: false,
            pointer: (0, 0),
            goal: None,
            typed: None,
            line_colors: Vec::new(),
            names: Vec::new(),
            notes: Vec::new(),
            hints: Vec::new(),
            stops: None,
            hinted_lines: 0,
            noted_lines: 0,
            notes_clickable: false,
            app_keys: Vec::new(),
            palette: [0; 5],
            find: None,
            marks: None,
            changes: Vec::new(),
            overview: false,
            wheel_zooms: false,
            clicked_mark: None,
            clicked_note: None,
        }
    }

    /// Keys that the text leaves to the application, even if it has a use of its
    /// own for them. Each has a code or a sign. Shift is part of a sign.
    pub fn set_app_keys(&mut self, keys: Vec<[u32; 3]>) {
        self.app_keys = keys;
    }

    fn is_app_key(&self, code: u32, sign: u32, held: u32) -> bool {
        use crate::control::{MOD_ALT, MOD_CTRL, MOD_SHIFT};
        let sign = char::from_u32(sign).unwrap_or('\0');
        self.app_keys.iter().any(|&[own, letter, with]| {
            let mut held = held & (MOD_SHIFT | MOD_CTRL | MOD_ALT);
            if own != 0 {
                return own == code && with == held;
            }
            if !sign.is_alphanumeric() {
                held &= !MOD_SHIFT;
            }
            with == held && char::from_u32(letter).is_some_and(|l| l.to_lowercase().eq(sign.to_lowercase()))
        })
    }

    /// Shows marks for lines and gives them their own column. A click there
    /// calls the click handler instead of moving the caret.
    pub fn set_marks(&mut self, marks: Vec<(u32, u32)>) {
        self.marks = Some(marks);
        self.update_gutter_width();
        self.base.mark_dirty();
    }

    pub fn take_clicked_mark(&mut self) -> Option<u32> {
        self.clicked_mark.take().map(|row| row as u32)
    }

    fn mark_column(&self) -> u32 {
        if self.marks.is_some() && self.show_line_numbers { MARK_COLUMN } else { 0 }
    }

    fn draw_marks(&self, surface: &crate::draw::Surface, row: usize, x: i32, y: i32, line_h: u32) {
        let marks = self.marks.iter().flatten().filter(|m| m.0 as usize == row);
        let kind = marks.fold(0, |all, m| all | m.1);
        if kind == 0 {
            return;
        }
        let tc = crate::theme::colors();
        let size = crate::theme::scale(12);
        let x = x + crate::theme::scale_i32(4);
        let y = y + (line_h as i32 - size as i32) / 2;
        if kind & MARK_NOTED != 0 {
            // A ribbon with a notch. Behind a breakpoint its ends still show.
            let w = crate::theme::scale(8);
            let left = x + (size - w) as i32 / 2;
            let bottom = size + crate::theme::scale(2);
            for i in 0..w {
                let cut = (w / 2).saturating_sub(i.abs_diff((w - 1) / 2));
                crate::draw::fill_rect(surface, left + i as i32, y - crate::theme::scale_i32(1), 1, bottom - cut, tc.accent);
            }
        }
        if kind & MARK_SET != 0 {
            let color = if kind & MARK_IDLE != 0 { tc.text_disabled } else { tc.destructive };
            crate::draw::fill_rounded_rect(surface, x, y, size, size, size / 2, color);
            let edge = crate::theme::scale(2);
            if kind & MARK_IDLE != 0 {
                let inner = size - 2 * edge;
                let at = edge as i32;
                crate::draw::fill_rounded_rect(
                    surface, x + at, y + at, inner, inner, inner / 2, tc.editor_bg,
                );
            }
            if kind & MARK_CONDITION != 0 {
                let color = if kind & MARK_IDLE != 0 { color } else { tc.editor_bg };
                let (w, at) = (size / 2, (size / 4) as i32);
                let middle = (size / 2) as i32;
                let bar = crate::theme::scale(1);
                crate::draw::fill_rect(surface, x + at, y + middle - 2 * bar as i32, w, bar, color);
                crate::draw::fill_rect(surface, x + at, y + middle + bar as i32, w, bar, color);
            }
        }
        if kind & (MARK_HERE | MARK_CALLER) != 0 {
            // An arrow head, row by row. It leaves the mark below visible.
            let color = if kind & MARK_HERE != 0 { tc.warning } else { tc.success };
            let half = crate::theme::scale_i32(5);
            let left = x + crate::theme::scale_i32(3);
            let middle = y + size as i32 / 2;
            for i in -half..=half {
                let w = (half - i.abs()) as u32 + crate::theme::scale(2);
                crate::draw::fill_rect(surface, left, middle + i, w, 1, color);
            }
        }
    }

    /// Text without its tabs, each part at its place.
    fn draw_run(
        &self,
        surface: &crate::draw::Surface,
        row: usize,
        range: core::ops::Range<usize>,
        (x, y): (i32, i32),
        char_width: u32,
        size: u16,
        color: u32,
    ) {
        let line = &self.lines[row];
        let mut start = range.start;
        for part in line[range].split(|b| *b == b'\t') {
            if !part.is_empty() {
                // The hints lie between its pieces. Behind an emoji the text
                // goes on in its own column.
                let end = start + part.len();
                let hints = self.hints_of(row);
                let mut cuts: Vec<usize> = hints.iter().map(|h| h.0).filter(|at| (start + 1..end).contains(at)).collect();
                if !part.is_ascii() {
                    cuts.extend((start + 1..end).filter(|at| realigns(line, *at)));
                    cuts.sort_unstable();
                }
                let mut from = start;
                for cut in cuts.into_iter().chain([end]) {
                    if from < cut {
                        let x = x + (self.letter_column(row, from) as u32 * char_width) as i32;
                        crate::draw::draw_text_ex(surface, x, y, color, &line[from..cut], self.font_id, size);
                    }
                    from = cut;
                }
            }
            start += part.len() + 1;
        }
    }

    /// A dot for each space and a line for each tab.
    fn draw_blanks(&self, surface: &crate::draw::Surface, row: usize, (x, y): (i32, i32), char_width: u32, height: u32, color: u32) {
        let dot = crate::theme::scale(2).max(1);
        let middle = y + (height as i32 - dot as i32) / 2;
        let line = &self.lines[row];
        for (i, b) in line.iter().enumerate().filter(|(_, b)| matches!(b, b' ' | b'\t')) {
            let from = self.letter_column(row, i);
            let left = x + (from as u32 * char_width) as i32;
            if *b == b' ' {
                crate::draw::fill_rect(surface, left + (char_width as i32 - dot as i32) / 2, middle, dot, dot, color);
            } else {
                let columns = self.screen_column(row, i + 1) - from;
                let width = (columns as u32 * char_width).saturating_sub(2 * dot);
                crate::draw::fill_rect(surface, left + dot as i32, middle, width, (dot / 2).max(1), color);
            }
        }
    }

    /// Row and column of the character under the pointer, None beside text.
    pub fn hovered_position(&self) -> Option<(usize, usize)> {
        let (x, y) = self.pointer;
        let left = self.gutter_width as i32 + 1;
        if x < left || y < 1 || y - 1 + self.scroll_y >= self.content_height() || self.heading_at(y).is_some() {
            return None;
        }
        let (row, _) = self.pixel_to_cursor(x, y);
        let shown = ((x - left + self.scroll_x) / self.char_width.max(1) as i32) as usize;
        let (_, column) = self.text_at(((y - 1 + self.scroll_y) / self.line_height as i32) as usize, shown);
        (column < self.lines[row].len()).then_some((row, column))
    }

    /// Lower left corner of the caret within the control, unscaled.
    pub fn caret_position(&self) -> (i32, i32) {
        let row = self.screen_row(self.cursor_row, self.cursor_col) as i32 + 1;
        (
            1 + self.gutter_width as i32
                + self.shown_at(self.cursor_row, self.cursor_col) as i32 * self.char_width as i32
                - self.scroll_x,
            1 + row * self.line_height as i32 - self.scroll_y,
        )
    }

    /// Replace a range as one undoable step. The caret follows the new text.
    pub fn replace_range(&mut self, start: (usize, usize), end: (usize, usize), text: &[u8]) {
        if start > end || start.0 >= self.lines.len() {
            return;
        }
        self.push_undo();
        let caret = (self.cursor_row, self.cursor_col);
        if !self.carets.is_empty() && end == caret && start.0 == end.0 && self.selections().next().is_none() {
            let old = self.lines[start.0][start.1..end.1].to_vec();
            return self.replace_before_carets(&old, text);
        }
        self.drop_carets();
        self.selection = Some(Selection {
            start_row: start.0,
            start_col: start.1,
            end_row: end.0.min(self.lines.len() - 1),
            end_col: end.1,
        });
        if !self.delete_selection() {
            self.set_cursor(start.0, start.1);
        }
        self.insert_text_at_cursor(text);
    }

    /// Marks all matches of a text, none if it is empty. False if it is a
    /// pattern that is not valid.
    pub fn set_find(&mut self, text: &[u8], flags: u32) -> bool {
        self.find = Query::new(text, flags);
        self.found.take();
        self.base.mark_dirty();
        text.is_empty() || self.find.is_some()
    }

    /// Selects a match. Returns its number from 1 on, 0 without one, and how
    /// many there are.
    pub(crate) fn find(&mut self, step: Step) -> (usize, usize) {
        let Some(query) = &self.find else { return (0, 0) };
        let caret = (self.cursor_row, self.cursor_col);
        let at = self.selection.as_ref().map(Selection::ordered).map_or((caret, caret), |s| ((s.0, s.1), (s.2, s.3)));
        let mut search = Search::new(at, step);
        for (row, line) in self.lines.iter().enumerate() {
            query.all(line).for_each(|found| search.add(row, found));
        }
        let (count, place) = (search.count, search.result());
        if let Some(place) = place.filter(|_| step != Step::Stay) {
            self.select_match(place);
        }
        (place.map_or(0, |p| p.0), count)
    }

    fn select_match(&mut self, (_, row, start, end): Place) {
        self.folded_ranges.retain(|fold| row <= fold.start || row > fold.end);
        self.ensure_line_visible(row as u32);
        self.set_cursor(row, start);
        self.set_cursor(row, end);
        self.selection = Some(Selection { start_row: row, start_col: start, end_row: row, end_col: end });
    }

    /// Replaces the selected match and selects the next one, or replaces all
    /// of them as one undoable step. Returns how many were replaced.
    pub fn replace_found(&mut self, text: &[u8], all: bool) -> usize {
        if self.read_only {
            return 0;
        }
        if !all {
            let chosen = self.find(Step::Stay).0 != 0;
            if let (true, Some(s)) = (chosen, &self.selection) {
                let (row, start, _, end) = s.ordered();
                let edits = self.find.as_ref().map_or(Vec::new(), |q| q.edits(&self.lines[row], text));
                if let Some(edit) = edits.into_iter().find(|e| (e.0, e.1) == (start, end)) {
                    self.replace_range((row, start), (row, end), &edit.2);
                }
            }
            self.find(Step::Here);
            return chosen as usize;
        }
        let count = self.find(Step::Stay).1;
        if count == 0 {
            return 0;
        }
        self.push_undo();
        if let Some(query) = &self.find {
            let mut lines = Vec::with_capacity(self.lines.len());
            for line in self.lines.iter() {
                let (mut new, mut done) = (Vec::new(), 0);
                for (start, end, text) in query.edits(line, text) {
                    new.extend_from_slice(&line[done..start]);
                    new.extend_from_slice(&text);
                    done = end;
                }
                if done == 0 {
                    lines.push(line.clone());
                    continue;
                }
                new.extend_from_slice(&line[done..]);
                // A pattern can put in new lines.
                lines.extend(new.split(|b| *b == b'\n').map(<[u8]>::to_vec));
            }
            if lines.len() != self.lines.len() {
                self.folded_ranges.clear();
            }
            self.lines.replace(lines);
        }
        self.selection = None;
        self.set_cursor(self.cursor_row, self.cursor_col);
        count
    }

    /// Snapshot current state onto the undo stack before a mutation.
    pub(crate) fn push_undo(&mut self) {
        self.keep_changes();
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(UndoState {
            changes: Vec::new(),
            cursor_row: self.cursor_row,
            cursor_col: self.cursor_col,
            carets: self.carets.clone(),
        });
        // Any new edit clears the redo history.
        self.redo_stack.clear();
        self.typed = None;
    }

    /// Undo the last edit.
    fn undo(&mut self) -> bool {
        self.typed = None;
        self.stops = None;
        self.keep_changes();
        let Some(state) = self.undo_stack.pop() else { return false };
        let other = self.go_to(state);
        self.redo_stack.push(other);
        true
    }

    /// Redo the last undone edit.
    fn redo(&mut self) -> bool {
        self.keep_changes();
        let Some(state) = self.redo_stack.pop() else { return false };
        let other = self.go_to(state);
        self.undo_stack.push(other);
        true
    }

    /// The changes up to now belong to the last step.
    fn keep_changes(&mut self) {
        let changes = self.lines.take_changes();
        if changes.is_empty() {
            return;
        }
        // Steps that were taken back do not fit to another text.
        self.redo_stack.clear();
        if let Some(step) = self.undo_stack.last_mut() {
            step.changes.extend(changes);
        }
    }

    /// Takes the changes of a step back. Returns the step that makes them again.
    fn go_to(&mut self, state: UndoState) -> UndoState {
        let (cursor_row, cursor_col) = (self.cursor_row, self.cursor_col);
        let carets = core::mem::replace(&mut self.carets, state.carets);
        for change in state.changes.into_iter().rev() {
            if !self.folded_ranges.is_empty() {
                self.move_folds(change.at, change.count, change.lines.len());
            }
            self.lines.splice(change.at..change.at + change.count, change.lines);
        }
        let changes = self.lines.take_changes();
        self.cursor_row = state.cursor_row;
        self.cursor_col = state.cursor_col;
        self.deselect();
        self.update_gutter_width();
        self.ensure_cursor_visible();
        self.base.mark_dirty();
        UndoState { changes, cursor_row, cursor_col, carets }
    }

    /// Takes the last change back or makes it again. Returns whether the text
    /// is another one now.
    pub fn step(&mut self, forward: bool) -> bool {
        !self.read_only && if forward { self.redo() } else { self.undo() }
    }

    pub fn set_text(&mut self, text: &[u8]) {
        self.stops = None;
        let lines = text.split(|b| *b == b'\n').map(|line| {
            if line.contains(&b'\r') { line.iter().copied().filter(|b| *b != b'\r').collect() } else { line.to_vec() }
        });
        let lines = lines.collect();
        self.lines = Lines::new(lines);
        self.cursor_row = 0;
        self.cursor_col = 0;
        self.scroll_y = 0;
        self.scroll_x = 0;
        self.selection = None;
        self.carets.clear();
        self.folded_ranges.clear();
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.typed = None;
        self.goal = None;
        self.update_gutter_width();
        self.base.mark_dirty();
    }

    /// Highlight a specific line with the given background color (ARGB).
    /// Multiple lines can be highlighted. Call `clear_highlights()` first
    /// to reset, then add highlights.
    pub fn highlight_line(&mut self, line: u32, color: u32) {
        self.highlighted_lines.push(LineHighlight {
            line: line as usize,
            color,
        });
        self.base.mark_dirty();
    }

    /// Remove all line highlights.
    pub fn clear_highlights(&mut self) {
        if !self.highlighted_lines.is_empty() {
            self.highlighted_lines.clear();
            self.base.mark_dirty();
        }
    }

    pub fn add_diagnostic(
        &mut self,
        line: u32,
        column: u32,
        end_line: u32,
        end_column: u32,
        severity: u32,
    ) {
        let line = line as usize;
        let end_line = end_line.max(line as u32) as usize;
        self.diagnostic_marks.push(DiagnosticMark {
            line,
            column: column as usize,
            end_line,
            end_column: end_column as usize,
            severity,
        });
        self.base.mark_dirty();
    }

    pub fn clear_diagnostics(&mut self) {
        if !self.diagnostic_marks.is_empty() {
            self.diagnostic_marks.clear();
            self.base.mark_dirty();
        }
    }

    /// Scroll the view so that the given line is visible (centered if possible).
    fn cursor_in_view(&self) -> bool {
        let line_h = self.line_height as i32;
        let top = self.screen_row(self.cursor_row, self.cursor_col) as i32 * line_h - self.scroll_y;
        top >= self.covered_above(self.cursor_row).min(self.scroll_y) && top + line_h <= self.base.h as i32 - 2
    }

    pub fn ensure_line_visible(&mut self, line: u32) {
        let row = line as usize;
        if row >= self.lines.len() {
            return;
        }
        let line_h = self.line_height as i32;
        let visible_h = self.base.h as i32 - 2;
        let row_top = self.visible_index_for_row(row) as i32 * line_h;
        let row_bottom = row_top + line_h;
        let covered = self.covered_above(row).min(self.scroll_y);
        if row_top < self.scroll_y + covered || row_bottom > self.scroll_y + visible_h {
            // Center the line
            self.scroll_y = (row_top - visible_h / 2).max(0);
            self.base.mark_dirty();
        }
    }

    pub fn get_text(&self) -> Vec<u8> {
        let mut out = vec![0; self.text_length()];
        self.copy_text(&mut out);
        out
    }

    /// Copies as much of the text as there is room for. Returns how much that is.
    pub fn copy_text(&self, out: &mut [u8]) -> usize {
        let mut at = 0;
        for (i, line) in self.lines.iter().enumerate() {
            for part in [if i > 0 { &b"\n"[..] } else { b"" }, line] {
                let count = part.len().min(out.len() - at);
                out[at..at + count].copy_from_slice(&part[..count]);
                at += count;
            }
            if at == out.len() {
                break;
            }
        }
        at
    }

    pub fn line(&self, row: usize) -> Option<&[u8]> {
        self.lines.get(row).map(Vec::as_slice)
    }

    pub fn set_syntax(&mut self, data: &[u8]) {
        crate::log!(
            "[SYNTAX-SERVER] set_syntax called with {} bytes",
            data.len()
        );
        self.syntax = SyntaxDef::parse(data);
        self.in_comment.borrow_mut().clear();
        if let Some(ref syn) = self.syntax {
            crate::log!(
                "[SYNTAX-SERVER] parsed OK: {} keywords, {} types, {} builtins",
                syn.keywords.len(),
                syn.types.len(),
                syn.builtins.len()
            );
        } else {
            crate::log!("[SYNTAX-SERVER] parse returned None");
        }
        self.base.mark_dirty();
    }

    pub fn set_palette(&mut self, colors: [u32; 5]) {
        self.palette = colors;
        self.base.mark_dirty();
    }

    pub fn set_line_colors(&mut self, first: usize, gone: usize, data: &[u32]) {
        let first = first.min(self.line_colors.len());
        let end = first.saturating_add(gone).min(self.line_colors.len());
        let mut fresh = Vec::new();
        let mut rest = data;
        while let Some((&count, tail)) = rest.split_first() {
            let Some(line) = self.lines.get(first + fresh.len()) else { break };
            let (pairs, tail) = tail.split_at((count as usize).saturating_mul(2).min(tail.len()));
            fresh.push(LineColors {
                text: text_key(line),
                spans: pairs.chunks_exact(2).map(|p| (p[0], p[1])).collect(),
            });
            rest = tail;
        }
        self.line_colors.splice(first..end, fresh);
        self.base.mark_dirty();
    }

    /// The colours of a row if they were made for its text. Rows below an edit
    /// have moved by the number of lines it added.
    fn colors_of(&self, row: usize) -> Option<&LineColors> {
        if self.line_colors.is_empty() {
            return None;
        }
        let key = text_key(&self.lines[row]);
        let moved = (row + self.line_colors.len()).checked_sub(self.lines.len());
        [Some(row), moved]
            .into_iter()
            .flatten()
            .filter_map(|at| self.line_colors.get(at))
            .find(|c| c.text == key)
    }

    /// Puts the caret at a place. Nothing is selected any more: typing there
    /// must not replace text somewhere else.
    pub fn set_cursor(&mut self, row: usize, col: usize) {
        self.carets.clear();
        self.selection = None;
        self.cursor_row = row.min(self.lines.len().saturating_sub(1));
        self.cursor_col = col.min(self.lines[self.cursor_row].len());
        self.goal = None;
        self.typed = None;
        self.ensure_cursor_visible();
        self.base.mark_dirty();
    }

    pub fn cursor(&self) -> (usize, usize) {
        (self.cursor_row, self.cursor_col)
    }

    pub fn insert_text_at_cursor(&mut self, text: &[u8]) {
        self.carets.clear();
        let rest = self.lines[self.cursor_row].split_off(self.cursor_col);
        let mut parts = text.split(|b| *b == b'\n').map(|l| l.strip_suffix(b"\r").unwrap_or(l));
        self.lines[self.cursor_row].extend_from_slice(parts.next().unwrap_or(b""));
        let added: Vec<Vec<u8>> = parts.map(<[u8]>::to_vec).collect();
        let below = self.cursor_row + 1;
        if !added.is_empty() {
            self.move_folds(self.cursor_row, 0, added.len());
        }
        self.cursor_row += added.len();
        self.lines.splice(below..below, added);
        self.cursor_col = self.lines[self.cursor_row].len();
        self.lines[self.cursor_row].extend_from_slice(&rest);
        self.update_gutter_width();
        self.ensure_cursor_visible();
        self.base.mark_dirty();
    }

    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    pub fn toggle_fold_at_cursor(&mut self) {
        let start = self
            .fold_start_for_row(self.cursor_row)
            .unwrap_or(self.cursor_row);
        self.toggle_fold(start);
        self.ensure_cursor_visible();
    }

    /// Lines came or went at `row`: folds below move along, those the change
    /// touches open.
    fn move_folds(&mut self, row: usize, removed: usize, added: usize) {
        self.folded_ranges.retain_mut(|fold| {
            if fold.start > row + removed {
                fold.start = fold.start - removed + added;
                fold.end = fold.end - removed + added;
                return true;
            }
            fold.end < row
        });
    }

    /// Moves the folds after all lines were replaced.
    pub(super) fn move_folds_from(&mut self, old: &[Vec<u8>]) {
        if self.folded_ranges.is_empty() {
            return;
        }
        let same = old.iter().zip(self.lines.iter()).take_while(|(a, b)| a == b).count();
        let rest = old.len().min(self.lines.len()) - same;
        let after = old.iter().rev().zip(self.lines.iter().rev()).take(rest).take_while(|(a, b)| a == b).count();
        self.move_folds(same, old.len() - same - after, self.lines.len() - same - after);
    }

    fn toggle_fold(&mut self, start: usize) {
        if let Some(pos) = self.folded_ranges.iter().position(|r| r.start == start) {
            self.folded_ranges.remove(pos);
            self.base.mark_dirty();
            return;
        }

        let Some(end) = self.fold_end_for_start(start) else {
            return;
        };
        if end <= start {
            return;
        }
        self.folded_ranges.push(FoldRange { start, end });
        if self.cursor_row > start && self.cursor_row <= end {
            self.cursor_row = start;
            self.cursor_col = self.cursor_col.min(self.lines[start].len());
        }
        let max_scroll = (self.content_height() - (self.base.h as i32 - 2)).max(0);
        self.scroll_y = self.scroll_y.min(max_scroll);
        self.base.mark_dirty();
    }

    pub(crate) fn update_gutter_width(&mut self) {
        if !self.show_line_numbers {
            self.gutter_width = 0;
            return;
        }
        let digits = if self.lines.len() < 10 {
            1
        } else if self.lines.len() < 100 {
            2
        } else if self.lines.len() < 1000 {
            3
        } else if self.lines.len() < 10000 {
            4
        } else {
            5
        };
        // Marks, the arrow that folds, the number and some space.
        self.gutter_width = self.mark_column() + 15 + digits * self.char_width + 8 + TEXT_GAP;
    }

    pub(super) fn ensure_cursor_visible(&mut self) {
        let cursor_y = self.screen_row(self.cursor_row, self.cursor_col) as i32 * self.line_height as i32;
        let visible_h = self.base.h as i32 - 2;
        let covered = self.covered_above(self.cursor_row);
        if cursor_y < self.scroll_y + covered {
            self.scroll_y = (cursor_y - covered).max(0);
        }
        if cursor_y + self.line_height as i32 > self.scroll_y + visible_h {
            self.scroll_y = cursor_y + self.line_height as i32 - visible_h;
        }
        let cursor_x =
            self.screen_column(self.cursor_row, self.cursor_col) as i32 * self.char_width as i32;
        let text_area_w = self.base.w as i32 - self.gutter_width as i32 - 10;
        if self.wraps {
            self.scroll_x = 0;
            self.scroll_y = self.scroll_y.max(0);
            return;
        }
        if cursor_x < self.scroll_x {
            self.scroll_x = cursor_x;
        }
        if cursor_x + self.char_width as i32 > self.scroll_x + text_area_w {
            self.scroll_x = cursor_x + self.char_width as i32 - text_area_w;
        }
        self.scroll_y = self.scroll_y.max(0);
        self.scroll_x = self.scroll_x.max(0);
    }

    fn content_height(&self) -> i32 {
        (self.visible_line_count() as i32) * self.line_height as i32
    }

    pub fn clamp_cursor(&mut self) {
        if self.cursor_row >= self.lines.len() {
            self.cursor_row = self.lines.len().saturating_sub(1);
        }
        if self.cursor_col > self.lines[self.cursor_row].len() {
            self.cursor_col = self.lines[self.cursor_row].len();
        }
    }

    /// Convert local pixel coordinates to (row, col) in the buffer.
    pub(super) fn pixel_to_cursor(&self, lx: i32, ly: i32) -> (usize, usize) {
        let visible_row = ((ly - 1 + self.scroll_y) / self.line_height as i32).max(0) as usize;
        let text_lx = lx - self.gutter_width as i32 - 1 + self.scroll_x;
        let shown = (text_lx / self.char_width as i32).max(0) as usize;
        let (row, col) = self.text_at(visible_row, shown);
        let line = &self.lines[row];
        let piece = self.piece_at(row, col).1;
        let text_lx = text_lx + (piece.first as i32 - piece.indent as i32) * self.char_width as i32;
        // The caret goes to the nearer side of the character.
        let next = next_char(line, col);
        let away = |column: usize| (column as i32 * self.char_width as i32 - text_lx).abs();
        // Both sides of a hint belong to its place.
        let side = |col| away(self.screen_column(row, col)).min(away(self.letter_column(row, col)));
        (row, if side(next) < side(col) { next } else { col })
    }

    /// The screen column at whose left side the pointer is nearest.
    pub(super) fn shown_column(&self, lx: i32) -> usize {
        let width = self.char_width.max(1) as i32;
        ((lx - self.gutter_width as i32 - 1 + self.scroll_x + width / 2) / width).max(0) as usize
    }

    /// The place one character or word to the left or right of the caret.
    fn beside(&self, keycode: u32, word: bool) -> (usize, usize) {
        let (row, col) = (self.cursor_row, self.cursor_col);
        let line = &self.lines[row];
        if keycode == crate::control::KEY_LEFT {
            match col {
                0 if row > 0 => (row - 1, self.lines[row - 1].len()),
                _ if word => (row, previous_word(line, col)),
                _ => (row, previous_char(line, col)),
            }
        } else if col >= line.len() && row + 1 < self.lines.len() {
            (row + 1, 0)
        } else if word {
            (row, next_word(line, col))
        } else {
            (row, next_char(line, col))
        }
    }

    pub(super) fn move_caret(&mut self, keycode: u32, ctrl: bool, extend: bool) {
        use crate::control::*;
        self.typed = None;
        self.clamp_cursor();
        let (row, col) = (self.cursor_row, self.cursor_col);
        let page = (self.base.h / self.line_height).max(1) as usize;
        let selected = self.selection.as_ref().filter(|s| !s.is_empty()).map(Selection::ordered);
        let up_or_down = match keycode {
            KEY_UP if row > 0 => Some(self.previous_visible_row(row)),
            KEY_DOWN if row + 1 < self.lines.len() => Some(self.next_visible_row(row)),
            KEY_PAGE_UP => {
                Some(self.row_for_visible_index(self.visible_index_for_row(row).saturating_sub(page)))
            }
            KEY_PAGE_DOWN => {
                let last = self.visible_line_count().saturating_sub(1);
                Some(self.row_for_visible_index((self.visible_index_for_row(row) + page).min(last)))
            }
            KEY_UP | KEY_DOWN => Some(row),
            _ => None,
        };
        let (to_row, to_col) = if let Some(to) = up_or_down.filter(|_| self.wraps) {
            let column = self.goal.unwrap_or_else(|| self.shown_at(row, col));
            self.goal = Some(column);
            let (here, last) = (self.screen_row(row, col), self.visible_line_count().saturating_sub(1));
            match keycode {
                KEY_UP => self.text_at(here.saturating_sub(1), column),
                KEY_DOWN => self.text_at((here + 1).min(last), column),
                _ => self.text_at(self.visible_index_for_row(to), column),
            }
        } else if let Some(to) = up_or_down {
            let column = self.goal.unwrap_or_else(|| self.screen_column(row, col));
            self.goal = Some(column);
            (to, self.byte_at(to, column))
        } else {
            self.goal = None;
            match (keycode, selected) {
                // The first press only leaves the selection, on that side.
                (KEY_LEFT, Some((r, c, _, _))) if !extend && !ctrl => (r, c),
                (KEY_RIGHT, Some((_, _, r, c))) if !extend && !ctrl => (r, c),
                (KEY_LEFT | KEY_RIGHT, _) => self.beside(keycode, ctrl),
                (KEY_HOME, _) if ctrl => (0, 0),
                (KEY_HOME, _) => {
                    let text = indentation(&self.lines[row]);
                    (row, if col == text { 0 } else { text })
                }
                _ if ctrl => (self.lines.len() - 1, self.lines[self.lines.len() - 1].len()),
                _ => (row, self.lines[row].len()),
            }
        };
        if extend {
            let sel = self.selection.get_or_insert(Selection {
                start_row: row,
                start_col: col,
                end_row: row,
                end_col: col,
            });
            sel.end_row = to_row;
            sel.end_col = to_col;
            if sel.is_empty() {
                self.selection = None;
            }
        } else {
            self.selection = None;
        }
        self.cursor_row = to_row;
        self.cursor_col = to_col;
        self.ensure_cursor_visible();
        self.base.mark_dirty();
    }

    /// Writes a sign at the caret in place of the selection.
    fn type_sign(&mut self, text: &[u8]) {
        self.delete_selection();
        // A closing bracket at the start of a line stands below the line it ends.
        if indentation(&self.lines[self.cursor_row]) >= self.cursor_col {
            if let Some(row) = opening_row(&self.lines, self.cursor_row, text[0]) {
                let line = &self.lines[row];
                let space = line[..indentation(line)].to_vec();
                let col = space.len();
                self.lines[self.cursor_row].splice(..self.cursor_col, space);
                self.cursor_col = col;
            }
        }
        let at = self.cursor_col;
        self.lines[self.cursor_row].splice(at..at, text.iter().copied());
        self.cursor_col += text.len();
    }

    /// The Enter key.
    fn new_line(&mut self) {
        self.delete_selection();
        let line = &mut self.lines[self.cursor_row];
        let mut next = line[..indentation(line).min(self.cursor_col)].to_vec();
        // The content of a block stands further in than the line that opens it.
        let before = line[..self.cursor_col].trim_ascii_end();
        if matches!(before.last(), Some(b'{' | b'[' | b'(')) {
            let tab = match next.first() {
                Some(b) => *b == b'\t',
                None => self.indents_with_tabs == Some(true),
            };
            next.extend_from_slice(&if tab { vec![b'\t'] } else { vec![b' '; self.tab_width.max(1) as usize] });
        }
        let rest = line.split_off(self.cursor_col);
        self.cursor_col = next.len();
        next.extend_from_slice(&rest);
        self.move_folds(self.cursor_row, 0, 1);
        self.cursor_row += 1;
        self.lines.insert(self.cursor_row, next);
        self.update_gutter_width();
    }

    /// Deletes the selection, or the sign or word on this side.
    fn erase(&mut self, side: u32, word: bool) -> bool {
        if self.selection.as_ref().is_none_or(Selection::is_empty) {
            let (row, col) = (self.cursor_row, self.cursor_col);
            let (end_row, end_col) = self.beside(side, word);
            self.selection = Some(Selection { start_row: row, start_col: col, end_row, end_col });
        }
        self.delete_selection()
    }

    /// The Tab key: moves selected lines, otherwise fills up to the next stop.
    /// Files that indent with tabs, such as a Makefile, get tabs.
    fn indent(&mut self, back: bool) {
        let tab = self.tab_width.max(1) as usize;
        let tabs = self.indents_with_tabs.unwrap_or_else(|| {
            let indented = self.lines.iter().find(|l| l.starts_with(b"\t") || l.starts_with(b"  "));
            indented.is_some_and(|l| l[0] == b'\t')
        });
        let rows = match self.selection.as_ref().map(Selection::ordered) {
            Some((first, _, last, end)) if last > first => first..last + (end > 0) as usize,
            _ if back => self.cursor_row..self.cursor_row + 1,
            _ => {
                self.delete_selection();
                let column = self.text_column(self.cursor_row, self.cursor_col);
                let space = if tabs { vec![b'\t'] } else { vec![b' '; tab - column % tab] };
                self.insert_text_at_cursor(&space);
                return;
            }
        };
        for row in rows {
            let line = &mut self.lines[row];
            let (old, added) = if back {
                let spaces = line.iter().take(tab).take_while(|b| **b == b' ').count();
                (if line.starts_with(b"\t") { 1 } else { spaces }, Vec::new())
            } else if line.is_empty() {
                continue;
            } else {
                (0, if tabs { vec![b'\t'] } else { vec![b' '; tab] })
            };
            let grown = added.len();
            line.splice(..old, added);
            let shift = |r: usize, c: &mut usize| {
                if r == row && *c > 0 {
                    *c = (*c + grown).saturating_sub(old);
                }
            };
            shift(self.cursor_row, &mut self.cursor_col);
            if let Some(sel) = &mut self.selection {
                shift(sel.start_row, &mut sel.start_col);
                shift(sel.end_row, &mut sel.end_col);
            }
        }
    }

    /// Changes the selected lines or the one with the caret as one undoable
    /// step. Tells whether the text is another one now.
    pub fn edit_lines(&mut self, command: LineCommand) -> bool {
        if self.read_only {
            return false;
        }
        self.clamp_cursor();
        let (first, last) = match self.selection.as_ref().map(Selection::ordered) {
            Some((first, _, last, end)) if last > first => (first, last - (end == 0) as usize),
            _ => (self.cursor_row, self.cursor_row),
        };
        let last = last.min(self.lines.len() - 1);
        let mut ends = [(self.cursor_row, self.cursor_col); 3];
        if let Some(s) = &self.selection {
            ends[1] = (s.start_row, s.start_col);
            ends[2] = (s.end_row, s.end_col);
        }
        let mut new = self.lines.to_vec();
        if command == LineCommand::Comment {
            let signs = self.syntax.as_ref().map(|s| Signs {
                line: &s.line_comment,
                start: &s.block_comment_start,
                end: &s.block_comment_end,
            });
            let changes = signs.map_or(Vec::new(), |signs| text_lines::toggle_comment(&mut new, first, last, signs));
            if changes.is_empty() {
                return false;
            }
            for (row, col) in &mut ends {
                *col = changes.iter().fold(*col, |col, change| change.follow(*row, col));
            }
        } else {
            let Some(rows) = text_lines::arrange(&mut new, first, last, command) else { return false };
            for (row, _) in &mut ends {
                *row = row.saturating_add_signed(rows);
            }
        }
        self.push_undo();
        self.carets.clear();
        let old = self.lines.replace(new);
        self.move_folds_from(&old);
        if command == LineCommand::Delete {
            self.selection = None;
            ends[0].0 = first;
        }
        for (row, col) in &mut ends {
            if *row >= self.lines.len() {
                (*row, *col) = (self.lines.len() - 1, usize::MAX);
            }
            *col = (*col).min(self.lines[*row].len());
        }
        (self.cursor_row, self.cursor_col) = ends[0];
        if let Some(s) = &mut self.selection {
            (s.start_row, s.start_col) = ends[1];
            (s.end_row, s.end_col) = ends[2];
        }
        self.clamp_cursor();
        self.update_gutter_width();
        self.ensure_cursor_visible();
        self.base.mark_dirty();
        true
    }

    /// The name at the caret whose other places in the text are shown.
    pub(super) fn found_rows(&self) -> core::cell::Ref<'_, [usize]> {
        self.forget_changed();
        let mut found = self.found.borrow_mut();
        found.get_or_insert_with(|| {
            let Some(query) = &self.find else { return Vec::new() };
            let rows = self.lines.iter().enumerate().filter(|(_, line)| query.all(line).next().is_some());
            rows.map(|(row, _)| row).collect()
        });
        drop(found);
        core::cell::Ref::map(self.found.borrow(), |found| found.as_deref().unwrap_or(&[]))
    }

    /// What was worked out for lines that have changed since is not valid.
    fn forget_changed(&self) {
        if let Some(same) = self.lines.take_same() {
            self.in_comment.borrow_mut().truncate(same.saturating_add(1));
            self.found.take();
        }
    }

    /// Whether a line begins within a comment.
    pub(crate) fn begins_in_comment(&self, row: usize) -> bool {
        let Some(syntax) = &self.syntax else { return false };
        self.forget_changed();
        let mut known = self.in_comment.borrow_mut();
        if known.is_empty() {
            known.push(false);
        }
        for line in known.len() - 1..row.min(self.lines.len()) {
            let inside = tokenize_line(&self.lines[line], known[line], syntax).1;
            known.push(inside);
        }
        known.get(row).is_some_and(|inside| *inside)
    }

    /// Hints are not worth a mark.
    pub(super) fn diagnostic_rows(&self) -> impl Iterator<Item = (usize, u32)> + '_ {
        self.diagnostic_marks.iter().filter(|d| d.severity < 2).map(|d| (d.line, diagnostic_color(d.severity)))
    }

    /// A blinking caret says that one can type.
    pub(super) fn shows_caret(&self) -> bool {
        self.focused && (!self.read_only || self.reads_with_caret)
    }

    /// Only code has headings.
    pub(super) fn shows_headings(&self) -> bool {
        self.keeps_headings && (self.syntax.is_some() || !self.line_colors.is_empty())
    }

    fn name_at_caret(&self) -> Option<&[u8]> {
        let syntax = self.syntax.as_ref().filter(|_| self.focused)?;
        let line = self.lines.get(self.cursor_row)?;
        let (from, to) = match self.selection.as_ref().map(Selection::ordered) {
            Some((first, from, last, to)) if first == last => (from, to),
            Some(_) => return None,
            None => (self.cursor_col, self.cursor_col),
        };
        text_lines::name_at(line, from, to).filter(|name| !syntax.keywords.iter().chain(&syntax.types).any(|k| k == name))
    }

    fn is_line_hidden(&self, row: usize) -> bool {
        self.folded_ranges
            .iter()
            .any(|range| row > range.start && row <= range.end)
    }

    pub(super) fn folded_range_at_start(&self, row: usize) -> Option<&FoldRange> {
        self.folded_ranges.iter().find(|range| range.start == row)
    }

    /// The rows that folds hide, from the top, each with the row behind it.
    fn hidden(&self) -> Vec<(usize, usize)> {
        let mut all: Vec<(usize, usize)> = Vec::new();
        let folds = self.folded_ranges.iter().map(|f| (f.start + 1, (f.end + 1).min(self.lines.len())));
        let mut folds: Vec<_> = folds.filter(|f| f.0 < f.1).collect();
        folds.sort_unstable();
        for (start, end) in folds {
            match all.last_mut() {
                Some(last) if start <= last.1 => last.1 = last.1.max(end),
                _ => all.push((start, end)),
            }
        }
        all
    }

    /// The rows that show, from this one on.
    fn shown_rows(&self, from: usize) -> impl Iterator<Item = usize> + '_ {
        let mut hidden = self.hidden().into_iter().peekable();
        (from..self.lines.len()).filter(move |row| {
            while hidden.next_if(|h| h.1 <= *row).is_some() {}
            hidden.peek().is_none_or(|h| *row < h.0)
        })
    }

    pub(super) fn visible_line_count(&self) -> usize {
        let count = if self.wraps {
            self.shown_rows(0).map(|row| self.count_pieces(row)).sum()
        } else {
            self.lines.len() - self.hidden().iter().map(|h| h.1 - h.0).sum::<usize>()
        };
        count.max(1)
    }

    pub(super) fn row_for_visible_index(&self, visible_index: usize) -> usize {
        self.place_for_visible_index(visible_index).0
    }

    /// Second, which part of a long line it is.
    pub(super) fn place_for_visible_index(&self, visible_index: usize) -> (usize, usize) {
        let last = self.lines.len().saturating_sub(1);
        if !self.wraps {
            let mut row = visible_index;
            for (start, end) in self.hidden().into_iter() {
                if row < start {
                    break;
                }
                row += end - start;
            }
            return (row.min(last), 0);
        }
        let mut visible = 0usize;
        for row in self.shown_rows(0) {
            let count = self.count_pieces(row);
            if visible_index < visible + count {
                return (row, visible_index - visible);
            }
            visible += count;
        }
        (last, self.count_pieces(last) - 1)
    }

    /// The places from one of the rows on the screen on.
    pub(crate) fn places_from(&self, visible_index: usize) -> impl Iterator<Item = (usize, usize)> + '_ {
        let (first, part) = self.place_for_visible_index(visible_index);
        self.shown_rows(first).flat_map(move |row| {
            let from = if row == first { part } else { 0 };
            (from..self.count_pieces(row)).map(move |part| (row, part))
        })
    }

    pub(super) fn visible_index_for_row(&self, row: usize) -> usize {
        let hidden = self.hidden();
        // A hidden row is where its fold is.
        let target = hidden.iter().find(|h| (h.0..h.1).contains(&row)).map_or(row, |h| h.0 - 1);
        if self.wraps {
            return self.shown_rows(0).take_while(|r| *r < target).map(|r| self.count_pieces(r)).sum();
        }
        let above: usize = hidden.iter().take_while(|h| h.1 <= target).map(|h| h.1 - h.0).sum();
        target.min(self.lines.len().saturating_sub(1)).saturating_sub(above)
    }

    pub(super) fn previous_visible_row(&self, row: usize) -> usize {
        let mut candidate = row.saturating_sub(1);
        while candidate > 0 && self.is_line_hidden(candidate) {
            candidate = candidate.saturating_sub(1);
        }
        candidate
    }

    pub(super) fn next_visible_row(&self, row: usize) -> usize {
        let mut candidate = row + 1;
        while candidate < self.lines.len() && self.is_line_hidden(candidate) {
            candidate += 1;
        }
        if candidate < self.lines.len() {
            candidate
        } else {
            row
        }
    }

    fn fold_start_for_row(&self, row: usize) -> Option<usize> {
        let mut current = row.min(self.lines.len().saturating_sub(1));
        loop {
            if self.line_can_start_fold(current) {
                return Some(current);
            }
            if current == 0 {
                return None;
            }
            current -= 1;
        }
    }

    fn line_can_start_fold(&self, row: usize) -> bool {
        opens_block(&self.lines, row)
    }

    fn fold_end_for_start(&self, start: usize) -> Option<usize> {
        block_end(&self.lines, start)
    }

    /// Extract selected text as bytes. Returns None if no selection.
    pub fn extract_selected_text(&self) -> Option<Vec<u8>> {
        self.selection.as_ref().and_then(|s| self.text_of(s))
    }

    pub(super) fn text_of(&self, sel: &Selection) -> Option<Vec<u8>> {
        if sel.is_empty() {
            return None;
        }
        let (sr, sc, er, ec) = sel.ordered();
        let mut out = Vec::new();
        for row in sr..=er {
            if row >= self.lines.len() {
                break;
            }
            let line = &self.lines[row];
            let c0 = if row == sr { sc.min(line.len()) } else { 0 };
            let c1 = if row == er {
                ec.min(line.len())
            } else {
                line.len()
            };
            if c0 <= c1 {
                out.extend_from_slice(&line[c0..c1]);
            }
            if row < er {
                out.push(b'\n');
            }
        }
        if out.is_empty() {
            None
        } else {
            Some(out)
        }
    }

    /// Select all text.
    pub fn select_all(&mut self) {
        self.drop_carets();
        let last_row = self.lines.len().saturating_sub(1);
        let last_col = self.lines[last_row].len();
        self.selection = Some(Selection {
            start_row: 0,
            start_col: 0,
            end_row: last_row,
            end_col: last_col,
        });
        self.cursor_row = last_row;
        self.cursor_col = last_col;
    }

    /// Delete the selected text and place cursor at the start of the selection.
    pub fn delete_selection(&mut self) -> bool {
        self.carets.clear();
        let sel = match self.selection.take() {
            Some(s) if !s.is_empty() => s,
            _ => return false,
        };
        let (sr, sc, er, ec) = sel.ordered();
        if sr == er {
            // Single line deletion
            if sr < self.lines.len() {
                let end = ec.min(self.lines[sr].len());
                let start = sc.min(end);
                self.lines[sr].drain(start..end);
            }
        } else {
            // Multi-line deletion
            let end_col = ec.min(self.lines.get(er).map_or(0, |l| l.len()));
            // Keep tail of last line
            let tail: Vec<u8> = if er < self.lines.len() {
                self.lines[er][end_col..].to_vec()
            } else {
                Vec::new()
            };
            // Remove lines from sr+1 to er (inclusive)
            let remove_end = (er + 1).min(self.lines.len());
            if sr + 1 <= remove_end {
                self.lines.splice(sr + 1..remove_end, None);
            }
            // Truncate first line at sc and append tail
            if sr < self.lines.len() {
                let start = sc.min(self.lines[sr].len());
                self.lines[sr].truncate(start);
                self.lines[sr].extend_from_slice(&tail);
            }
        }
        if er > sr {
            self.move_folds(sr, er - sr, 0);
        }
        self.cursor_row = sr.min(self.lines.len().saturating_sub(1));
        self.cursor_col = sc.min(self.lines[self.cursor_row].len());
        self.update_gutter_width();
        self.ensure_cursor_visible();
        self.base.mark_dirty();
        true
    }
}

// ── Control trait ────────────────────────────────────────────────────

impl Control for TextEditor {
    fn base(&self) -> &ControlBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }

    fn kind(&self) -> ControlKind {
        ControlKind::TextEditor
    }

    fn is_interactive(&self) -> bool {
        true
    }

    fn has_caret(&self) -> bool {
        true
    }

    fn accepts_focus(&self) -> bool {
        true
    }

    fn set_size(&mut self, w: u32, h: u32) {
        let seen = self.cursor_in_view();
        let b = &mut self.base;
        if (b.w, b.h) == (w, h) {
            return;
        }
        if !b.dirty {
            (b.prev_w, b.prev_h) = (b.w, b.h);
        }
        (b.w, b.h) = (w, h);
        b.mark_dirty();
        // A field that grew shows no empty space below its last line.
        let last = (self.content_height() - (h as i32 - 2)).max(0);
        self.scroll_y = self.scroll_y.min(last);
        // A panel that opens below must not cover the line in use.
        if seen {
            self.ensure_line_visible(self.cursor_row as u32);
        }
    }

    fn render(&self, surface: &crate::draw::Surface, ax: i32, ay: i32) {
        let b = self.base();
        let ctx = crate::control::prepare_render(b, ax, ay);
        let (x, y, w, h) = (ctx.x, ctx.y, ctx.w, ctx.h);
        let mut tc = *crate::theme::colors();
        let [background, text, selection, line, numbers] = self.palette;
        let usual = tc.text;
        for (color, wanted) in [
            (&mut tc.editor_bg, background),
            (&mut tc.text, text),
            (&mut tc.editor_selection, selection),
            (&mut tc.editor_line_hl, line),
            (&mut tc.text_disabled, numbers),
        ] {
            if wanted != 0 {
                *color = wanted;
            }
        }
        if numbers != 0 {
            tc.text_secondary = tc.text;
        }

        // Scaled metrics for the monospace editor
        let s_font_size = crate::draw::scale_font(self.font_size);
        let s_line_h = crate::theme::scale(self.line_height);
        let (s_char_w, _) = crate::draw::measure_text_ex(b"M", self.font_id, s_font_size);
        let s_char_w = if s_char_w > 0 {
            s_char_w
        } else {
            crate::theme::scale(8)
        };
        let s_gutter_w = crate::theme::scale(self.gutter_width);
        let s_scroll_y = crate::theme::scale_i32(self.scroll_y);
        let s_scroll_x = crate::theme::scale_i32(self.scroll_x);
        let s_text_pad = crate::theme::scale_i32(2);

        // Background
        crate::draw::fill_rect(surface, x, y, w, h, tc.editor_bg);

        // Clipped surface for content
        let clipped = surface.with_clip(x + 1, y + 1, w.saturating_sub(2), h.saturating_sub(2));

        let visible_start = (s_scroll_y / s_line_h as i32).max(0) as usize;
        let visible_end = ((s_scroll_y + h as i32) / s_line_h as i32 + 1)
            .min(self.visible_line_count() as i32) as usize;

        let text_x_base = x + 1 + s_gutter_w as i32;
        // Text moved sideways ends at the line numbers.
        let inside = clipped.with_clip(text_x_base, y + 1, w.saturating_sub(s_gutter_w + 2), h.saturating_sub(2));

        let same_name = self.name_at_caret();

        let mut in_block_comment = self.begins_in_comment(self.row_for_visible_index(visible_start));

        let mut before = (usize::MAX, false);
        // The headings come last, they cover the lines below them.
        let headings = self.headings();
        let places = (visible_start..visible_end).zip(self.places_from(visible_start)).map(|(index, place)| {
            (place, y + 1 + index as i32 * s_line_h as i32 - s_scroll_y, false)
        });
        let kept = headings.iter().enumerate().map(|(i, row)| ((*row, 0), y + 1 + i as i32 * s_line_h as i32, true));
        for ((row, number), row_y, heading) in places.chain(kept) {
            if heading {
                crate::draw::fill_rect(&clipped, x + 1, row_y, w.saturating_sub(2), s_line_h, tc.editor_bg);
                in_block_comment = false;
            }
            // Each part of a long line is drawn as the whole line, moved to
            // the left. Only this part shows.
            let pieces = self.pieces_of(row);
            let piece = pieces[number.min(pieces.len() - 1)];
            let s_scroll_x = s_scroll_x + (piece.first as i32 - piece.indent as i32) * s_char_w as i32;
            let mut inside = inside.with_clip(text_x_base + (piece.indent as u32 * s_char_w) as i32, y + 1, w, h);
            if let Some(next) = pieces.get(number + 1) {
                inside = inside.with_clip(text_x_base, y + 1, (next.first - piece.first + piece.indent) as u32 * s_char_w, h);
            }
            if before.0 == row {
                in_block_comment = before.1;
            }
            before = (row, in_block_comment);

            // Per-line highlights (debugger breakpoints, current RIP, etc.)
            for hl in &self.highlighted_lines {
                if hl.line == row {
                    crate::draw::fill_rect(
                        &clipped,
                        x + 1,
                        row_y,
                        w.saturating_sub(2),
                        s_line_h,
                        hl.color,
                    );
                }
            }

            // Current line highlight (cursor line, only when focused)
            if row == self.cursor_row && !heading && self.focused && tc.editor_line_hl >> 24 != 0 {
                crate::draw::fill_rect(
                    &clipped,
                    x + 1 + s_gutter_w as i32,
                    row_y,
                    w.saturating_sub(2).saturating_sub(s_gutter_w),
                    s_line_h,
                    tc.editor_line_hl,
                );
            }

            if let Some(name) = same_name {
                for (start, end) in text_lines::same_names(&self.lines[row], name) {
                    let from = self.letter_column(row, start);
                    let columns = self.screen_column(row, end).saturating_sub(from);
                    let sx = text_x_base + from as i32 * s_char_w as i32 - s_scroll_x;
                    let color = tc.text & 0xFF_FFFF | 0x2000_0000;
                    crate::draw::fill_rect(&inside, sx, row_y, columns as u32 * s_char_w, s_line_h, color);
                }
            }

            if let Some(query) = &self.find {
                for (start, end) in query.all(&self.lines[row]) {
                    let from = self.letter_column(row, start);
                    let columns = self.screen_column(row, end).saturating_sub(from);
                    let sx = text_x_base + from as i32 * s_char_w as i32 - s_scroll_x;
                    let color = tc.warning & 0xFF_FFFF | 0x5000_0000;
                    crate::draw::fill_rect(&inside, sx, row_y, columns as u32 * s_char_w, s_line_h, color);
                }
            }

            // Selection highlight
            for sel in self.selections() {
                let (sr, sc, er, ec) = sel.ordered();
                if row >= sr && row <= er {
                    let line_len = self.lines[row].len();
                    let sel_start = if row == sr { sc.min(line_len) } else { 0 };
                    let sel_end = if row == er {
                        ec.min(line_len)
                    } else {
                        line_len
                    };
                    if sel_start < sel_end || (row > sr && row < er) {
                        let from = self.letter_column(row, sel_start);
                        let sx = text_x_base + from as i32 * s_char_w as i32 - s_scroll_x;
                        let sel_chars = self.screen_column(row, sel_end).saturating_sub(from);
                        // For middle lines of multiline selection, extend to edge
                        let sw = if row > sr && row < er && sel_chars == 0 {
                            w.saturating_sub(s_gutter_w).saturating_sub(2)
                        } else {
                            (sel_chars as u32) * s_char_w
                        };
                        if sw > 0 {
                            crate::draw::fill_rect(
                                &inside,
                                sx,
                                row_y,
                                sw,
                                s_line_h,
                                tc.editor_selection,
                            );
                        }
                    }
                }
            }

            // Line number (gutter)
            if self.show_line_numbers {
                let first = number == 0;
                if first {
                    self.draw_marks(&clipped, row, x, row_y, s_line_h);
                }
                let bar = x + s_gutter_w as i32 - crate::theme::scale_i32(TEXT_GAP as i32 + 3);
                self.draw_change(&clipped, row, (bar, row_y), s_line_h, &tc);
                let mut num_buf = [0u8; 8];
                let num_len = format_line_number(row + 1, &mut num_buf);
                let num_text = &num_buf[..if first { num_len } else { 0 }];
                let (nw, _) = crate::draw::measure_text_ex(num_text, self.font_id, s_font_size);
                let gutter_pad = crate::theme::scale_i32(8 + TEXT_GAP as i32);
                let gutter_text_x = x + 1 + s_gutter_w as i32 - nw as i32 - gutter_pad;
                let line_num_color = if row == self.cursor_row {
                    tc.text_secondary
                } else {
                    tc.text_disabled
                };
                crate::draw::draw_text_ex(
                    &clipped,
                    gutter_text_x,
                    row_y + s_text_pad,
                    line_num_color,
                    num_text,
                    self.font_id,
                    s_font_size,
                );

                if first && self.line_can_start_fold(row) {
                    let folded = self.folded_range_at_start(row).is_some();
                    super::chrome::draw_symbol(
                        &clipped,
                        x + crate::theme::scale_i32(8 + self.mark_column() as i32),
                        row_y + s_line_h as i32 / 2,
                        if folded { Symbol::Right } else { Symbol::Down },
                        if folded { tc.text_secondary } else { tc.text_disabled },
                    );
                }
            }

            // Text content
            let line = &self.lines[row];
            let text_at = (text_x_base - s_scroll_x, row_y + s_text_pad);
            if self.show_blanks {
                self.draw_blanks(&inside, row, (text_at.0, row_y), s_char_w, s_line_h, tc.text_disabled);
            }
            if !line.is_empty() {
                let mut spans = Vec::new();
                if let Some(ref syn) = self.syntax {
                    let (found, still_in) = tokenize_line(line, in_block_comment, syn);
                    in_block_comment = still_in;
                    spans = super::text_names::over(found, self.names_of(row), syn, usual);
                }
                {
                    if let Some(colors) = self.colors_of(row) {
                        let mut start = 0;
                        let rest = (line.len() as u32, 0);
                        for &(end, color) in colors.spans.iter().chain([&rest]) {
                            let end = (end as usize).min(line.len());
                            if start < end {
                                let color = if color == 0 { tc.text } else { color };
                                self.draw_run(&inside, row, start..end, text_at, s_char_w, s_font_size, color);
                                start = end;
                            }
                        }
                    } else if self.syntax.is_none() {
                        self.draw_run(&inside, row, 0..line.len(), text_at, s_char_w, s_font_size, tc.text);
                    } else {
                        for span in &spans {
                            let color = if span.color == usual { tc.text } else { span.color };
                            self.draw_run(&inside, row, span.start..span.end, text_at, s_char_w, s_font_size, color);
                        }
                    }
                }
                if self.folded_range_at_start(row).is_some() {
                    let suffix = b"  ...";
                    let suffix_x = text_x_base
                        + self.letter_column(row, line.len()) as i32 * s_char_w as i32
                        - s_scroll_x;
                    crate::draw::draw_text_ex(
                        &inside,
                        suffix_x,
                        row_y + s_text_pad,
                        tc.text_secondary,
                        suffix,
                        self.font_id,
                        s_font_size,
                    );
                }
            } else if let Some(ref syn) = self.syntax {
                let (_, still_in) = tokenize_line(line, in_block_comment, syn);
                in_block_comment = still_in;
            }

            let faint = tc.text & 0xFF_FFFF | 0x1400_0000;
            self.draw_hints(
                &inside,
                row,
                (text_at.0, row_y),
                (s_char_w, s_line_h),
                (s_text_pad, s_font_size),
                (tc.text_secondary, faint),
            );

            if let Some(note) = self.note_of(row) {
                let column = self.note_columns(row).map_or(0, |c| c.0);
                let note_x = text_x_base + column as i32 * s_char_w as i32 - s_scroll_x;
                let hovered = self.note_at(self.pointer.0, self.pointer.1) == Some(row);
                let color = if hovered { tc.text } else { tc.text_secondary };
                crate::draw::draw_text_ex(&inside, note_x, row_y + s_text_pad, color, note, self.font_id, s_font_size);
            }

            for diag in &self.diagnostic_marks {
                if row < diag.line || row > diag.end_line {
                    continue;
                }
                let line_len = self.lines[row].len();
                let start_col = if row == diag.line {
                    diag.column.min(line_len)
                } else {
                    0
                };
                let end_col = if row == diag.end_line {
                    diag.end_column.min(line_len).max(start_col + 1)
                } else {
                    line_len.max(start_col + 1)
                };
                let mark_color = diagnostic_color(diag.severity);
                let from = self.letter_column(row, start_col);
                let to = self.screen_column(row, end_col).max(from + 1);
                let mark_x = text_x_base + from as i32 * s_char_w as i32 - s_scroll_x;
                let mark_w = (to - from) as u32 * s_char_w;
                let mark_h = crate::theme::scale(2);
                let mark_y = row_y + s_line_h as i32 - mark_h as i32 - 1;
                crate::draw::fill_rect(&inside, mark_x, mark_y, mark_w, mark_h, mark_color);

                if row == diag.line && number == 0 && self.show_line_numbers && s_gutter_w > 0 {
                    let marker_size = crate::theme::scale(5);
                    let marker_x = x + crate::theme::scale_i32(4 + self.mark_column() as i32);
                    let marker_y = row_y + (s_line_h as i32 - marker_size as i32) / 2;
                    crate::draw::fill_rect(
                        &clipped,
                        marker_x,
                        marker_y,
                        marker_size,
                        marker_size,
                        mark_color,
                    );
                }
            }

            for col in self.other_carets(row).filter(|_| self.focused) {
                let left = text_x_base + self.screen_column(row, col) as i32 * s_char_w as i32 - s_scroll_x;
                let height = s_line_h.saturating_sub(crate::theme::scale(2));
                crate::draw::fill_rect(&inside, left, row_y + 1, crate::theme::scale(2), height, tc.accent);
            }

            // Cursor
            if row == self.cursor_row && !heading && self.shows_caret() && self.piece_at(row, self.cursor_col).0 == number {
                let column = self.screen_column(row, self.cursor_col);
                let cursor_x = text_x_base + column as i32 * s_char_w as i32 - s_scroll_x;
                let cursor_w = crate::theme::scale(2);
                crate::caret::draw(
                    &inside,
                    cursor_x,
                    row_y + 1,
                    cursor_w,
                    s_line_h.saturating_sub(crate::theme::scale(2)),
                    tc.accent,
                );
            }
        }

        if !headings.is_empty() {
            let below = y + 1 + headings.len() as i32 * s_line_h as i32;
            crate::draw::fill_rect(&clipped, x + 1, below, w.saturating_sub(2), 1, tc.separator);
        }

        // Gutter separator
        if self.show_line_numbers && self.gutter_width > 0 {
            crate::draw::fill_rect(
                &clipped,
                x + s_gutter_w as i32 - crate::theme::scale_i32(TEXT_GAP as i32),
                y + 1,
                1,
                h.saturating_sub(2),
                tc.separator,
            );
        }

        // The caret and the marked line show the focus. A document that fills
        // its place meets its neighbours without a frame.
        if b.dock != crate::control::DockStyle::Fill && !(b.color_set && b.color >> 24 == 0) {
            crate::draw::draw_border(surface, x, y, w, h, tc.card_border);
        }

        let s_content_h = crate::theme::scale_i32(self.content_height());
        let inner = (x + 1, y + 1, w.saturating_sub(2), h.saturating_sub(2));
        self.draw_overview(&clipped, inner, s_content_h as u32, &tc);

        // Vertical scrollbar
        let visible_h = h as i32 - 2;
        if b.hovered && s_content_h > visible_h && visible_h > 0 {
            let bar_w = crate::theme::scale(8);
            let track_x = x + w as i32 - bar_w as i32 - 1;
            let track_h = h.saturating_sub(2);
            let max_scroll = (s_content_h - visible_h).max(1) as u32;
            let min_thumb = crate::theme::scale(20);
            let thumb_h = ((visible_h as u32 * track_h) / s_content_h as u32).max(min_thumb);
            let thumb_y =
                y + 1 + (s_scroll_y as u32 * (track_h.saturating_sub(thumb_h)) / max_scroll) as i32;
            let inner_bar = if bar_w > 2 { bar_w - 2 } else { bar_w };
            crate::draw::fill_rounded_rect(
                surface,
                track_x + 1,
                thumb_y,
                inner_bar,
                thumb_h,
                inner_bar / 2,
                tc.scrollbar,
            );
        }
    }

    fn handle_mouse_down(&mut self, lx: i32, ly: i32, button: u32) -> EventResponse {
        if button & 1 != 0 {
            if let Some(row) = self.heading_at(ly) {
                if lx < self.mark_column() as i32 {
                    self.clicked_mark = Some(row);
                } else {
                    self.go_to_heading(row);
                }
                return EventResponse::CONSUMED;
            }
            // Left button: start selection
            let fold = 4 + self.mark_column() as i32;
            if lx < self.gutter_width as i32 && (fold - 3..fold + 11).contains(&lx) {
                let row = self.pixel_to_cursor(lx, ly).0;
                if self.line_can_start_fold(row) {
                    self.selection = None;
                    self.toggle_fold(row);
                    return EventResponse::CONSUMED;
                }
            }
            if lx < self.gutter_width as i32 && self.marks.is_some() {
                self.clicked_mark = Some(self.pixel_to_cursor(lx, ly).0);
                self.selection = None;
                return EventResponse::CONSUMED;
            }
            self.clicked_note = self.note_at(lx, ly);
            if self.clicked_note.is_some() {
                return EventResponse::CONSUMED;
            }
            let (row, col) = self.pixel_to_cursor(lx, ly);
            self.typed = None;
            if crate::state().last_modifiers & crate::control::MOD_ALT != 0 {
                self.drag = Drag::Box(row, self.shown_column(lx), false);
                return EventResponse::CONSUMED;
            }
            self.goal = None;
            self.carets.clear();
            self.drag = Drag::Text;
            self.cursor_row = row;
            self.cursor_col = col;
            self.selection = Some(Selection {
                start_row: row,
                start_col: col,
                end_row: row,
                end_col: col,
            });
            self.base.mark_dirty();
            return EventResponse::CONSUMED;
        }
        if button & 4 != 0 && !self.read_only {
            // Middle button: paste clipboard
            if let Some(data) = crate::compositor::clipboard_get() {
                self.paste(&data);
                return EventResponse::CHANGED;
            }
        }
        EventResponse::CONSUMED
    }

    fn handle_mouse_move(&mut self, lx: i32, ly: i32) -> EventResponse {
        let before = self.note_at(self.pointer.0, self.pointer.1);
        self.pointer = (lx, ly);
        if self.note_at(lx, ly) != before {
            self.base.mark_dirty();
        }
        if let Drag::Box(from, column, moved) = self.drag {
            let to = (self.pixel_to_cursor(lx, ly).0, self.shown_column(lx));
            if moved || to != (from, column) {
                self.drag = Drag::Box(from, column, true);
                self.select_box((from, column), to);
            }
            return EventResponse::CONSUMED;
        }
        if self.drag == Drag::Text && self.selection.is_some() {
            let (row, col) = self.pixel_to_cursor(lx, ly);
            if let Some(ref mut sel) = self.selection {
                sel.end_row = row;
                sel.end_col = col;
            }
            self.cursor_row = row;
            self.cursor_col = col;
            self.ensure_cursor_visible();
            self.base.mark_dirty();
            return EventResponse::CONSUMED;
        }
        EventResponse::IGNORED
    }

    fn handle_mouse_up(&mut self, lx: i32, ly: i32, _button: u32) -> EventResponse {
        match core::mem::replace(&mut self.drag, Drag::None) {
            Drag::Box(_, _, false) => {
                self.toggle_caret(self.pixel_to_cursor(lx, ly));
                return EventResponse::CONSUMED;
            }
            Drag::Box(..) if self.selection.is_none() => {
                self.copy();
            }
            _ => {}
        }
        if let Some(ref sel) = self.selection {
            if sel.is_empty() {
                // Single click, no drag — just position cursor
                self.selection = None;
            } else {
                // Copy selected text to clipboard
                self.copy();
            }
            self.base.mark_dirty();
        }
        EventResponse::CONSUMED
    }

    fn handle_click(&mut self, _lx: i32, _ly: i32, _button: u32) -> EventResponse {
        // Selection is already handled by mouse_down/move/up
        if self.clicked_mark.is_some() || self.clicked_note.is_some() {
            return EventResponse::CLICK;
        }
        EventResponse::CONSUMED
    }

    fn handle_key_down(&mut self, keycode: u32, char_code: u32, modifiers: u32) -> EventResponse {
        use crate::control::*;
        let has_ctrl = (modifiers & MOD_CTRL) != 0;
        let has_shift = (modifiers & MOD_SHIFT) != 0;
        let has_alt = (modifiers & MOD_ALT) != 0;

        if self.is_app_key(keycode, char_code, modifiers) {
            return EventResponse::IGNORED;
        }
        if self.suggesting
            && matches!(keycode, KEY_UP | KEY_DOWN | KEY_ENTER | KEY_TAB | KEY_ESCAPE)
        {
            return EventResponse::CONSUMED;
        }
        if self.submits && ((has_shift || has_ctrl) && keycode == KEY_ENTER || keycode == KEY_ESCAPE) {
            return EventResponse::CONSUMED;
        }

        if keycode == KEY_TAB && !has_ctrl && !has_alt && self.step_stop(has_shift) {
            return EventResponse::CONSUMED;
        }
        if keycode == KEY_ESCAPE && (self.stops.take().is_some() | self.drop_carets()) {
            return EventResponse::CONSUMED;
        }

        if has_alt && !has_ctrl {
            let carets = match (keycode, char::from_u32(char_code)) {
                _ if !has_shift => None,
                (KEY_UP, _) => Some(CaretCommand::Above),
                (KEY_DOWN, _) => Some(CaretCommand::Below),
                // What Shift makes of these keys depends on the layout.
                (_, Some('.' | ':' | '>')) => Some(CaretCommand::Next),
                (_, Some(',' | ';' | '<')) => Some(CaretCommand::All),
                _ => None,
            };
            if let Some(command) = carets {
                self.add_carets(command);
                return EventResponse::CONSUMED;
            }
            match keycode {
                KEY_UP | KEY_DOWN => {
                    let command = if keycode == KEY_UP { LineCommand::Up } else { LineCommand::Down };
                    return if self.edit_lines(command) { EventResponse::CHANGED } else { EventResponse::CONSUMED };
                }
                // Back and forward belong to the application.
                KEY_LEFT | KEY_RIGHT => return EventResponse::IGNORED,
                _ => {}
            }
        }

        // ── Ctrl shortcuts ──
        if has_ctrl {
            // Ctrl+C: copy
            if char_code == b'c' as u32 || char_code == b'C' as u32 {
                self.copy();
                return EventResponse::CONSUMED;
            }
            // Ctrl+X: cut (blocked in read-only)
            if char_code == b'x' as u32 || char_code == b'X' as u32 {
                return if self.cut() { EventResponse::CHANGED } else { EventResponse::CONSUMED };
            }
            // Ctrl+V: paste (blocked in read-only)
            if char_code == b'v' as u32 || char_code == b'V' as u32 {
                if self.read_only {
                    return EventResponse::CONSUMED;
                }
                if let Some(data) = crate::compositor::clipboard_get() {
                    self.paste(&data);
                }
                return EventResponse::CHANGED;
            }
            // Ctrl+Z: undo (blocked in read-only)
            if char_code == b'z' as u32 || char_code == b'Z' as u32 {
                if self.read_only {
                    return EventResponse::CONSUMED;
                }
                if self.undo() {
                    return EventResponse::CHANGED;
                }
                return EventResponse::CONSUMED;
            }
            // Ctrl+Y: redo (blocked in read-only)
            if char_code == b'y' as u32 || char_code == b'Y' as u32 {
                if self.read_only {
                    return EventResponse::CONSUMED;
                }
                if self.redo() {
                    return EventResponse::CHANGED;
                }
                return EventResponse::CONSUMED;
            }
            // Ctrl+A: select all
            if char_code == b'a' as u32 || char_code == b'A' as u32 {
                self.select_all();
                self.base.mark_dirty();
                return EventResponse::CONSUMED;
            }
            // As Ctrl+Alt some layouts write signs.
            if !has_alt {
                let command = match (char_code as u8).to_ascii_lowercase() {
                    _ if char_code > 127 => None,
                    b'/' => Some(LineCommand::Comment),
                    b'd' if !has_shift => Some(LineCommand::Duplicate),
                    b'l' if has_shift => Some(LineCommand::Delete),
                    _ => None,
                };
                if let Some(command) = command {
                    return if self.edit_lines(command) { EventResponse::CHANGED } else { EventResponse::CONSUMED };
                }
            }
            // Ctrl+key is a command of the application, not text.
            if !matches!(
                keycode,
                KEY_LEFT | KEY_RIGHT | KEY_HOME | KEY_END | KEY_BACKSPACE | KEY_DELETE
            ) {
                return EventResponse::IGNORED;
            }
        }

        if matches!(
            keycode,
            KEY_LEFT
                | KEY_RIGHT
                | KEY_UP
                | KEY_DOWN
                | KEY_HOME
                | KEY_END
                | KEY_PAGE_UP
                | KEY_PAGE_DOWN
        ) {
            self.at_carets(|t, _| t.move_caret(keycode, has_ctrl, has_shift));
            return EventResponse::CONSUMED;
        }
        self.goal = None;

        let typed = char::from_u32(char_code).filter(|c| !has_ctrl && !c.is_control() && *c != '\0');
        if typed.is_none() && !matches!(keycode, KEY_ENTER | KEY_TAB | KEY_BACKSPACE | KEY_DELETE) {
            return EventResponse::IGNORED;
        }
        if self.read_only {
            return EventResponse::CONSUMED;
        }
        self.clamp_cursor();
        if let Some(c) = typed {
            let mut buf = [0u8; 4];
            let text = c.encode_utf8(&mut buf).as_bytes();
            let kind = class(text[0]);
            // One undo step per word, with the spaces behind it.
            let goes_on = self.typed.is_some_and(|(row, col, last)| {
                (row, col) == (self.cursor_row, self.cursor_col) && (kind == last || kind == 0)
            });
            if self.selections().next().is_some() || !goes_on {
                self.push_undo();
            }
            self.at_carets(|t, _| t.type_sign(text));
            self.typed = Some((self.cursor_row, self.cursor_col, kind));
        } else if keycode == KEY_TAB {
            self.push_undo();
            let rows = self.caret_rows();
            self.at_carets(|t, nth| {
                // A line moves back only once, with its first caret.
                if !has_shift || nth == 0 || rows[nth - 1] != rows[nth] {
                    t.indent(has_shift);
                }
            });
        } else if keycode == KEY_ENTER {
            self.push_undo();
            self.at_carets(|t, _| t.new_line());
        } else {
            self.push_undo();
            let key = if keycode == KEY_BACKSPACE { KEY_LEFT } else { KEY_RIGHT };
            let mut changed = false;
            self.at_carets(|t, _| changed |= t.erase(key, has_ctrl));
            if !changed {
                self.undo_stack.pop();
                return EventResponse::CONSUMED;
            }
        }
        self.ensure_cursor_visible();
        self.base.mark_dirty();
        EventResponse::CHANGED
    }

    fn handle_scroll(&mut self, delta: i32) -> EventResponse {
        let max_scroll = (self.content_height() - (self.base.h as i32 - 2)).max(0);
        if max_scroll == 0 && self.scroll_y == 0 {
            // Leave the wheel to a view around this one.
            return EventResponse::IGNORED;
        }
        self.scroll_y = (self.scroll_y - delta * self.line_height as i32).clamp(0, max_scroll);
        self.base.mark_dirty();
        EventResponse::CONSUMED
    }

    fn handle_focus(&mut self) {
        self.focused = true;
        self.base.mark_dirty();
    }

    fn handle_blur(&mut self) {
        self.focused = false;
        self.base.mark_dirty();
    }
}

fn diagnostic_color(severity: u32) -> u32 {
    match severity {
        0 => 0xFFF44747,
        1 => 0xFFCCA700,
        2 => 0xFF3794FF,
        _ => 0xFF75BEFF,
    }
}

// ── Tokenizer ────────────────────────────────────────────────────────

fn tokenize_line(line: &[u8], in_block_comment: bool, syn: &SyntaxDef) -> (Vec<ColorSpan>, bool) {
    let mut spans = Vec::new();
    let mut i = 0;
    let mut in_comment = in_block_comment;
    let default_color = crate::theme::colors().text;

    while i < line.len() {
        // Block comment continuation
        if in_comment {
            let start = i;
            if let Some(pos) = find_subsequence(&line[i..], &syn.block_comment_end) {
                i += pos + syn.block_comment_end.len();
                spans.push(ColorSpan {
                    start,
                    end: i,
                    color: syn.comment_color,
                });
                in_comment = false;
            } else {
                spans.push(ColorSpan {
                    start,
                    end: line.len(),
                    color: syn.comment_color,
                });
                i = line.len();
            }
            continue;
        }

        // Block comment start
        if !syn.block_comment_start.is_empty() && starts_with_at(line, i, &syn.block_comment_start)
        {
            let start = i;
            i += syn.block_comment_start.len();
            if let Some(pos) = find_subsequence(&line[i..], &syn.block_comment_end) {
                i += pos + syn.block_comment_end.len();
                spans.push(ColorSpan {
                    start,
                    end: i,
                    color: syn.comment_color,
                });
            } else {
                spans.push(ColorSpan {
                    start,
                    end: line.len(),
                    color: syn.comment_color,
                });
                i = line.len();
                in_comment = true;
            }
            continue;
        }

        // Line comment
        if !syn.line_comment.is_empty() && starts_with_at(line, i, &syn.line_comment) {
            spans.push(ColorSpan {
                start: i,
                end: line.len(),
                color: syn.comment_color,
            });
            i = line.len();
            continue;
        }

        // String literal
        if syn.string_delimiters.contains(&line[i]) {
            let delim = line[i];
            let start = i;
            i += 1;
            while i < line.len() {
                if line[i] == b'\\' && i + 1 < line.len() {
                    i += 2;
                } else if line[i] == delim {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            spans.push(ColorSpan {
                start,
                end: i,
                color: syn.string_color,
            });
            continue;
        }

        // Char literal
        if line[i] == syn.char_delimiter {
            let start = i;
            i += 1;
            while i < line.len() {
                if line[i] == b'\\' && i + 1 < line.len() {
                    i += 2;
                } else if line[i] == syn.char_delimiter {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            spans.push(ColorSpan {
                start,
                end: i,
                color: syn.string_color,
            });
            continue;
        }

        // Number
        if line[i].is_ascii_digit()
            || (line[i] == b'.' && i + 1 < line.len() && line[i + 1].is_ascii_digit())
        {
            let start = i;
            if line[i] == b'0' && i + 1 < line.len() && (line[i + 1] == b'x' || line[i + 1] == b'X')
            {
                i += 2;
                while i < line.len() && (line[i].is_ascii_hexdigit() || line[i] == b'_') {
                    i += 1;
                }
            } else {
                while i < line.len()
                    && (line[i].is_ascii_digit() || line[i] == b'.' || line[i] == b'_')
                {
                    i += 1;
                }
            }
            // Type suffix (u32, i64, f64, etc.)
            if i < line.len() && (line[i] == b'u' || line[i] == b'i' || line[i] == b'f') {
                i += 1;
                while i < line.len() && line[i].is_ascii_digit() {
                    i += 1;
                }
            }
            spans.push(ColorSpan {
                start,
                end: i,
                color: syn.number_color,
            });
            continue;
        }

        // Identifier (keyword, type, builtin, or default)
        if line[i].is_ascii_alphabetic() || line[i] == b'_' {
            let start = i;
            while i < line.len() && (line[i].is_ascii_alphanumeric() || line[i] == b'_') {
                i += 1;
            }
            let word = &line[start..i];
            let tag = syn.tags && (line[..start].ends_with(b"<") || line[..start].ends_with(b"</"));
            let color = if tag || syn.keywords.iter().any(|k| k.as_slice() == word) {
                syn.keyword_color
            } else if syn.types.iter().any(|t| t.as_slice() == word) {
                syn.type_color
            } else if syn.builtins.iter().any(|b| b.as_slice() == word) {
                syn.builtin_color
            } else {
                default_color
            };
            spans.push(ColorSpan {
                start,
                end: i,
                color,
            });
            continue;
        }

        // Operator
        if is_operator(line[i]) {
            spans.push(ColorSpan {
                start: i,
                end: i + 1,
                color: syn.operator_color,
            });
            i += 1;
            continue;
        }

        // Default (whitespace and other)
        let start = i;
        while i < line.len()
            && !line[i].is_ascii_alphanumeric()
            && line[i] != b'_'
            && !is_operator(line[i])
            && !syn.string_delimiters.contains(&line[i])
            && line[i] != syn.char_delimiter
        {
            i += 1;
        }
        if start < i {
            spans.push(ColorSpan {
                start,
                end: i,
                color: default_color,
            });
        }
    }

    (spans, in_comment)
}

// ── Helpers ──────────────────────────────────────────────────────────

fn find_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn starts_with_at(data: &[u8], offset: usize, prefix: &[u8]) -> bool {
    if offset + prefix.len() > data.len() {
        return false;
    }
    &data[offset..offset + prefix.len()] == prefix
}

fn is_operator(b: u8) -> bool {
    matches!(
        b,
        b'+' | b'-'
            | b'*'
            | b'/'
            | b'%'
            | b'='
            | b'<'
            | b'>'
            | b'!'
            | b'&'
            | b'|'
            | b'^'
            | b'~'
            | b':'
            | b';'
            | b','
            | b'.'
            | b'('
            | b')'
            | b'{'
            | b'}'
            | b'['
            | b']'
            | b'@'
            | b'#'
            | b'?'
    )
}

fn format_line_number(n: usize, buf: &mut [u8; 8]) -> usize {
    if n == 0 {
        buf[0] = b'0';
        return 1;
    }
    let mut v = n;
    let mut len = 0;
    while v > 0 && len < 8 {
        buf[len] = b'0' + (v % 10) as u8;
        v /= 10;
        len += 1;
    }
    buf[..len].reverse();
    len
}

fn split_csv(data: &[u8]) -> Vec<Vec<u8>> {
    let mut result = Vec::new();
    let mut start = 0;
    for i in 0..data.len() {
        if data[i] == b',' {
            if i > start {
                result.push(data[start..i].to_vec());
            }
            start = i + 1;
        }
    }
    if start < data.len() {
        result.push(data[start..].to_vec());
    }
    result
}

fn parse_hex_color(s: &[u8]) -> Option<u32> {
    // Expect "0xNNNNNNNN" or "0XNNNNNNNN"
    if s.len() < 3 {
        return None;
    }
    let start = if s[0] == b'0' && (s[1] == b'x' || s[1] == b'X') {
        2
    } else {
        0
    };
    let mut val = 0u32;
    for &b in &s[start..] {
        let digit = if b >= b'0' && b <= b'9' {
            b - b'0'
        } else if b >= b'a' && b <= b'f' {
            b - b'a' + 10
        } else if b >= b'A' && b <= b'F' {
            b - b'A' + 10
        } else {
            return None;
        };
        val = val * 16 + digit as u32;
    }
    Some(val)
}
