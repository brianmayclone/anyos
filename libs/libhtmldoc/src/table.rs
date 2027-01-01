// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Tables: cells of HTML, which leave out what a cell above covers, on a full grid.

use alloc::rc::Rc;
use alloc::vec::Vec;

use libdocument::length::{part, POINT};
use libdocument::{LINE_BREAK, Align, Block, Border, Cell, Length, Merge, Paragraph, Row, Table, TableFormat};

/// As many as Word allows.
const MOST_COLUMNS: usize = 63;
/// Half points of letters that say nothing about their size.
const USUAL_SIZE: u16 = 22;

/// A cell that goes on in the next rows.
struct Down {
    column: usize,
    span: u16,
    rows: u32,
}

pub struct Making {
    pub format: TableFormat,
    /// For cells that say nothing about their lines.
    pub line: Option<Border>,
    /// Of the whole table.
    pub width: Option<Length>,
    rows: Vec<Row>,
    down: Vec<Down>,
    /// The next free column of the open row.
    column: usize,
    /// A cell begins in the open row.
    own: bool,
    columns: usize,
    widths: [Option<Length>; MOST_COLUMNS],
    /// Letters of the longest line in each column.
    letters: [usize; MOST_COLUMNS],
    /// Width of the longest word in each column, as far as it is known without the font.
    words: [Length; MOST_COLUMNS],
    named_columns: usize,
}

impl Default for Making {
    fn default() -> Self {
        Self {
            format: TableFormat::default(),
            line: None,
            width: None,
            rows: Vec::new(),
            down: Vec::new(),
            column: 0,
            own: false,
            columns: 0,
            widths: [None; MOST_COLUMNS],
            letters: [0; MOST_COLUMNS],
            words: [0; MOST_COLUMNS],
            named_columns: 0,
        }
    }
}

impl Making {
    pub fn name_column(&mut self, width: Option<Length>, count: usize) {
        for _ in 0..count.clamp(1, MOST_COLUMNS) {
            if let Some(place) = self.widths.get_mut(self.named_columns) {
                *place = width;
                self.named_columns += 1;
            }
        }
    }

    pub fn begin_row(&mut self, header: bool, height: Length) {
        let header = header && self.rows.iter().all(|r| r.header);
        self.rows.push(Row { header, height, ..Default::default() });
        self.column = 0;
    }

    /// Cells that come from above, as far as they stand at the next column.
    fn cover(&mut self) {
        while let Some(down) = self.down.iter().find(|d| d.column == self.column) {
            let cell = Cell { span: down.span, merge: Merge::Above, ..Default::default() };
            self.column += down.span as usize;
            self.rows.last_mut().unwrap().cells.push(cell);
        }
    }

    pub fn cell(&mut self, mut cell: Cell, columns: i32, rows: i32, width: Option<Length>) {
        self.cover();
        let next = self.down.iter().map(|d| d.column).filter(|c| *c > self.column).min().unwrap_or(MOST_COLUMNS);
        let room = next.min(MOST_COLUMNS).saturating_sub(self.column);
        let Some(row) = self.rows.last_mut() else { return };
        if room == 0 {
            // Too many columns: the text stays, in the last cell.
            if let Some(last) = row.cells.iter_mut().rev().find(|c| c.merge != Merge::Above) {
                last.blocks.append(&mut cell.blocks);
            }
            return;
        }
        let span = columns.clamp(1, room as i32) as u16;
        cell.span = span;
        if span == 1 {
            let longest = cell.blocks.iter().map(|b| if let Block::Paragraph(p) = b { p.text().chars().take(40).count() } else { 20 }).max();
            self.letters[self.column] = self.letters[self.column].max(longest.unwrap_or(0));
            let word = cell.blocks.iter().map(|b| if let Block::Paragraph(p) = b { longest_word(p) } else { 0 }).max();
            self.words[self.column] = self.words[self.column].max(word.unwrap_or(0));
            if self.widths[self.column].is_none() {
                self.widths[self.column] = width;
            }
        }
        // 0 goes to the end of the table.
        let rows = if rows == 0 { u32::MAX } else { rows.max(1) as u32 };
        if rows > 1 {
            cell.merge = Merge::Below;
            self.down.push(Down { column: self.column, span, rows });
        }
        row.cells.push(cell);
        self.own = true;
        self.column += span as usize;
        self.columns = self.columns.max(self.column);
    }

    /// Gives the number of cells that this row has, for the limit of all parts.
    pub fn end_row(&mut self) -> usize {
        loop {
            self.cover();
            let Some(next) = self.down.iter().map(|d| d.column).filter(|c| *c > self.column).min() else { break };
            let blank = Cell { span: (next - self.column) as u16, ..Default::default() };
            self.rows.last_mut().unwrap().cells.push(blank);
            self.column = next;
        }
        for down in &mut self.down {
            down.rows = down.rows.saturating_sub(1);
        }
        self.down.retain(|d| d.rows > 0);
        let cells = self.rows.last().map_or(0, |r| r.cells.len());
        // Browsers give a row without cells of its own no height.
        if !core::mem::take(&mut self.own) {
            self.rows.pop();
        }
        cells
    }

    /// `room` is the width of the text around the table.
    pub fn finish(mut self, room: Length) -> Option<Table> {
        if self.columns == 0 || self.rows.is_empty() {
            return None;
        }
        for row in &mut self.rows {
            let used: usize = row.cells.iter().map(|c| c.span as usize).sum();
            if used < self.columns {
                row.cells.push(Cell { span: (self.columns - used) as u16, ..Default::default() });
            }
        }
        let mut table = Table { format: self.format.clone(), grid: self.grid(room), rows: self.rows };
        if let Some(line) = self.line {
            (table.format.between_rows, table.format.between_columns) = (line, line);
        }
        // Cells that go down further than there are rows.
        for number in 0..table.rows.len() {
            let below: Vec<usize> = table.starts(number + 1).filter(|(_, c)| c.merge == Merge::Above).map(|(at, _)| at).collect();
            let mut at = 0;
            for cell in &mut table.rows[number].cells {
                if cell.merge == Merge::Below && !below.contains(&at) {
                    cell.merge = Merge::None;
                }
                at += cell.span as usize;
            }
        }
        Some(table)
    }

    fn grid(&self, room: Length) -> Vec<Length> {
        let around = self.format.padding[1] + self.format.padding[3];
        let guess = |n: usize| self.letters[n].max(4) as Length * 6 * POINT + around;
        // A word is not broken for a width that the file names. One that is longer than
        // an even share of the room must not press the other columns together.
        let share = room / self.columns as Length;
        let least: Vec<Length> = self.words[..self.columns].iter().map(|w| if *w > 0 { (w + around).min(share) } else { 0 }).collect();
        let mut grid: Vec<Length> = (0..self.columns).map(|n| self.widths[n].filter(|w| *w > 0).unwrap_or(guess(n)).max(1)).collect();
        let whole: Length = grid.iter().sum();
        let needed = || grid.iter().zip(&least).map(|(w, l)| *w.max(l)).sum();
        let wanted = self.width.unwrap_or_else(needed).max(least.iter().sum()).min(room);
        if self.width.is_some() || whole > wanted {
            grid.iter_mut().for_each(|w| *w = part(*w, wanted, whole).max(1));
        }
        // What narrow columns lack comes from those that have more than they need.
        let lack: Length = grid.iter().zip(&least).map(|(w, l)| (l - w).max(0)).sum();
        let free = wanted - grid.iter().sum::<Length>();
        let spare: Length = grid.iter().zip(&least).map(|(w, l)| (w - l).max(0)).sum();
        let taken = (lack - free.max(0)).max(0);
        for (width, least) in grid.iter_mut().zip(&least) {
            if *width < *least {
                *width = *least;
            } else if taken > 0 && spare > 0 {
                *width -= (part(*width - least, taken, spare) + 1).min(*width - least);
            }
        }
        grid
    }
}

/// Roughly, as this library knows no fonts, and rather too wide than too narrow.
fn longest_word(paragraph: &Paragraph) -> Length {
    let (mut longest, mut word) = (0, 0);
    for (range, span) in paragraph.runs() {
        let size = span.own.size.unwrap_or(USUAL_SIZE) as Length * POINT / 2;
        let bold = span.own.bold == Some(true);
        for c in paragraph.text()[range].chars() {
            // Lines also end between the letters of East Asia.
            if c.is_whitespace() && c != '\u{a0}' || c == LINE_BREAK || c >= '\u{2e80}' {
                word = 0;
                continue;
            }
            let share = match c {
                'i' | 'j' | 'l' | 'I' | '.' | ',' | ':' | ';' | '\'' | '|' | '!' => 32,
                'f' | 'r' | 't' | '(' | ')' | '[' | ']' | '-' | '\u{a0}' => 42,
                'm' | 'w' | 'M' | 'W' | '%' | '@' => 95,
                c if c.is_uppercase() => 76,
                _ => 65,
            };
            word += size * (share + if bold { 4 } else { 0 }) / 100;
            longest = longest.max(word);
            if c == '-' {
                word = 0;
            }
        }
    }
    longest
}

pub fn align(name: &str) -> Option<Align> {
    crate::state::align(name).filter(|a| *a != Align::Justify)
}

pub fn blank() -> Block {
    Block::Paragraph(Rc::new(Paragraph::default()))
}
