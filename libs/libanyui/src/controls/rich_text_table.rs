//! Tables of the `RichTextEditor`. A cell is one paragraph or more with the
//! same `Para::cell`. Each cell keeps at least one, and text follows a table.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use librtf::{CellFormat, CellPlace, Control, Row};

use super::rich_text_doc::*;
use super::rich_text_editor::*;

/// Width of a new table in twips, six inches.
const WIDTH: i32 = 8640;
pub(super) const MOST_ROWS: usize = 200;
pub(super) const MOST_COLUMNS: usize = 20;

fn control(word: &str, value: Option<i32>) -> Control {
    Control { word: String::from(word), value }
}

fn new_row(columns: usize) -> Rc<Row> {
    let mut lines = Vec::new();
    for side in ["clbrdrt", "clbrdrl", "clbrdrb", "clbrdrr"] {
        lines.extend([control(side, None), control("brdrs", None), control("brdrw", Some(10))]);
    }
    let cells = (1..=columns as i32).map(|n| CellFormat { right: WIDTH * n / columns as i32, controls: lines.clone() });
    Rc::new(Row { controls: vec![control("trgaph", Some(108)), control("trleft", Some(0))], cells: cells.collect() })
}

impl RichTextEditor {
    fn cell_at(&self, pos: usize) -> Option<CellPlace> {
        self.doc.paras.get(self.doc.para_index(pos))?.cell
    }

    pub(super) fn in_table(&self) -> bool {
        self.cell_at(self.cursor).is_some()
    }

    /// The paragraphs of the row at the caret, or of its whole table.
    fn row_span(&self, whole: bool) -> Option<(usize, usize)> {
        let paras = &self.doc.paras;
        let at = self.doc.para_index(self.cursor);
        let row = paras[at].cell?.row;
        let same = |p: &&Para| p.cell.is_some_and(|c| whole || c.row == row);
        let from = at - paras[..at].iter().rev().take_while(same).count();
        Some((from, at + paras[at..].iter().take_while(same).count()))
    }

    pub(crate) fn insert_table(&mut self, rows: usize, columns: usize) -> bool {
        if self.read_only || self.plain || rows == 0 || columns == 0 || rows > MOST_ROWS || columns > MOST_COLUMNS
            || self.in_table() || self.doc.chars.len() + rows * columns >= MAX_CHARS {
            return false;
        }
        self.snapshot(EditKind::None);
        self.delete_selection();
        let (start, end) = self.doc.para_range(self.doc.para_index(self.cursor));
        // The text behind the caret goes on after the table.
        if start != end {
            self.insert_at_cursor('\n');
        }
        let at = self.doc.para_index(self.cursor);
        let first = self.doc.rows.len();
        let all = Rc::make_mut(&mut self.doc.rows);
        all.extend(core::iter::repeat(new_row(columns)).take(rows));
        let places = (0..rows * columns).map(|n| Para {
            cell: Some(CellPlace { row: first + n / columns, column: n % columns }),
            ..Para::DEFAULT
        });
        self.doc.paras.splice(at..at, places);
        let position = self.cursor;
        let count = rows * columns;
        self.doc.chars.splice(position..position, core::iter::repeat('\n').take(count));
        let style = Style { link: 0, ..self.cur_style };
        self.doc.styles.splice(position..position, core::iter::repeat(style).take(count));
        self.pref_x = None;
        self.anchor = self.cursor;
        self.after_edit();
        true
    }

    /// A row like the one at the caret below it, with the caret in it.
    pub(super) fn add_row(&mut self) -> bool {
        let Some((from, to)) = self.row_span(false).filter(|_| !self.read_only) else { return false };
        self.snapshot(EditKind::None);
        let old = self.doc.paras[from].cell.map_or(0, |c| c.row);
        let format = self.doc.rows.get(old).cloned().unwrap_or_default();
        let columns = format.cells.len().max(1);
        let row = self.doc.rows.len();
        Rc::make_mut(&mut self.doc.rows).push(format);
        let position = self.doc.para_range(to - 1).1 + 1;
        let new = (0..columns).map(|column| Para { cell: Some(CellPlace { row, column }), ..Para::DEFAULT });
        self.doc.paras.splice(to..to, new);
        let style = Style { link: 0, image: 0, object: 0, ..self.cur_style };
        self.doc.chars.splice(position..position, core::iter::repeat('\n').take(columns));
        self.doc.styles.splice(position..position, core::iter::repeat(style).take(columns));
        self.cursor = position;
        self.anchor = position;
        self.after_edit();
        true
    }

    pub(super) fn delete_rows(&mut self, whole: bool) -> bool {
        let Some((from, to)) = self.row_span(whole).filter(|_| !self.read_only) else { return false };
        self.snapshot(EditKind::None);
        let start = self.doc.para_range(from).0;
        let end = (self.doc.para_range(to - 1).1 + 1).min(self.doc.chars.len());
        self.doc.chars.drain(start..end);
        self.doc.styles.drain(start..end);
        self.doc.paras.drain(from..to);
        self.cursor = start;
        self.anchor = start;
        self.after_edit();
        true
    }

    /// Selects nothing and goes to the start of the next or previous cell. A
    /// new row follows the last cell.
    pub(super) fn next_cell(&mut self, back: bool) {
        let at = self.doc.para_index(self.cursor);
        let here = self.doc.paras[at].cell;
        let other = |p: &Para| p.cell.is_some() && p.cell != here;
        let target = if back {
            let before = (0..at).rev().find(|n| self.doc.paras[*n].cell != here).filter(|n| other(&self.doc.paras[*n]));
            before.map(|n| {
                let cell = self.doc.paras[n].cell;
                n + 1 - self.doc.paras[..=n].iter().rev().take_while(|p| p.cell == cell).count()
            })
        } else {
            let after = (at..self.doc.paras.len()).find(|n| self.doc.paras[*n].cell != here);
            after.filter(|n| other(&self.doc.paras[*n]))
        };
        match target {
            Some(para) => self.move_cursor(self.doc.para_range(para).0, false),
            None if !back => {
                self.add_row();
            }
            None => {}
        }
    }

    pub(super) fn insert_page_break(&mut self) -> bool {
        if self.read_only || self.plain || self.in_table() {
            return false;
        }
        self.snapshot(EditKind::None);
        self.delete_selection();
        self.doc.objects.push(Rc::new(librtf::Object {
            kind: librtf::ObjectKind::PageBreak,
            label: String::new(),
            raw: b"\\page ".to_vec(),
        }));
        let kept = self.cur_style;
        self.cur_style = Style { object: self.doc.objects.len().min(u16::MAX as usize) as u16, ..Style::DEFAULT };
        self.insert_at_cursor(OBJ_CHAR);
        self.cur_style = kept;
        self.insert_at_cursor('\n');
        self.after_edit();
        true
    }

    /// Removes text. Cells stay unless the range holds their whole row.
    pub(super) fn delete_range(&mut self, a: usize, b: usize) {
        let b = b.min(self.doc.chars.len());
        if a >= b {
            return;
        }
        let (first, last) = (self.doc.para_index(a), self.doc.para_index(b));
        let cell = self.doc.paras[first].cell;
        let next = self.doc.paras.get(last + 1).and_then(|p| p.cell);
        let one = self.doc.paras[first..=last].iter().all(|p| p.cell == cell);
        if !one || cell.is_none() && next.is_some() && self.doc.paras[last].cell.is_some() {
            self.delete_across(a, b, first, last);
            return;
        }
        let nl = self.doc.chars[a..b].iter().filter(|&&c| c == '\n').count();
        let pa = self.doc.para_index(a);
        self.doc.chars.drain(a..b);
        self.doc.styles.drain(a..b);
        if nl > 0 {
            let from = (pa + 1).min(self.doc.paras.len());
            let to = (pa + 1 + nl).min(self.doc.paras.len());
            self.doc.paras.drain(from..to);
        }
        if self.doc.paras.is_empty() {
            self.doc.paras.push(Para::DEFAULT);
        }
    }

    /// `[a, b)` begins and ends in different cells, or outside of a table.
    fn delete_across(&mut self, a: usize, b: usize, first: usize, last: usize) {
        // Start and end of each paragraph, without its line end.
        let mut spans = Vec::new();
        let mut start = self.doc.para_range(first).0;
        for _ in first..=last {
            let length = self.doc.chars[start..].iter().take_while(|c| **c != '\n').count();
            spans.push((start, start + length));
            start += length + 1;
        }
        let cells: Vec<Option<CellPlace>> = self.doc.paras[first..=last].iter().map(|p| p.cell).collect();
        // Whole paragraphs go: rows with all cells, and lines beside a table.
        let mut gone = vec![false; spans.len()];
        let mut n = 0;
        while n < spans.len() {
            let row = cells[n].map(|c| c.row);
            let mut end = n + 1;
            while row.is_some() && end < spans.len() && cells[end].map(|c| c.row) == row {
                end += 1;
            }
            let begins = n > 0 || first == 0 || self.doc.paras[first - 1].cell.map(|c| c.row) != row || row.is_none();
            if begins && a <= spans[n].0 && b > spans[end - 1].1 {
                gone[n..end].fill(true);
            }
            n = end;
        }
        let mut keep_chars = Vec::new();
        let mut keep_paras = Vec::new();
        for n in 0..spans.len() {
            let (start, end) = spans[n];
            if gone[n] {
                continue;
            }
            keep_chars.extend((start..end).filter(|at| *at < a || *at >= b));
            let after = (n + 1..spans.len()).find(|n| !gone[*n]);
            let joined = end >= a && end < b && after.is_some_and(|other| cells[other] == cells[n]);
            if end < self.doc.chars.len() && !joined {
                keep_chars.push(end);
            }
            // The first of joined paragraphs gives its format.
            let joins = keep_paras.last().is_some_and(|(_, joined)| *joined);
            if joins {
                if let Some(last) = keep_paras.last_mut() {
                    last.1 = joined;
                }
            } else {
                keep_paras.push((self.doc.paras[first + n], joined));
            }
        }
        let from = spans[0].0;
        let to = (spans[spans.len() - 1].1 + 1).min(self.doc.chars.len());
        let chars: Vec<char> = keep_chars.iter().map(|at| self.doc.chars[*at]).collect();
        let styles: Vec<Style> = keep_chars.iter().map(|at| self.doc.styles[*at]).collect();
        self.doc.chars.splice(from..to, chars);
        self.doc.styles.splice(from..to, styles);
        self.doc.paras.splice(first..=last, keep_paras.into_iter().map(|(para, _)| para));
        if self.doc.paras.is_empty() {
            self.doc.paras.push(Para::DEFAULT);
        }
    }

    pub(super) fn vertical_move(&mut self, dir: i32, extend: bool) {
        self.ensure_layout();
        let index = self.line_index_of(self.cursor);
        let layout = self.layout.borrow();
        let Some(line) = layout.lines.get(index).cloned() else { return };
        let x = self.pref_x.unwrap_or_else(|| self.x_in_line(&line, self.cursor));
        let cell = |line: &Line| self.doc.paras[line.para].cell;
        let here = cell(&line);
        // The cells beside this one are not above or below it.
        let other = |l: &&Line| cell(l) == here || cell(l).map(|c| c.row) != here.map(|c| c.row);
        let y = if dir < 0 {
            layout.lines[..index].iter().rev().find(other).map(|l| l.y + l.h - 1)
        } else {
            layout.lines[index + 1..].iter().find(other).map(|l| l.y)
        };
        drop(layout);
        let position = match y {
            Some(y) => self.hit_at(x, y),
            None if dir < 0 => 0,
            None => self.doc.chars.len(),
        };
        self.move_cursor(position, extend);
        self.pref_x = y.map(|_| x);
    }
}
