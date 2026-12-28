//! Text marked with the mouse: cells, words and the marked text.

use anyos_std::String;
use libterminal::*;

use crate::panes::Rect;
use crate::style::TEXT_PAD;

#[derive(Clone, Copy)]
pub(crate) struct CellPos {
    pub(crate) row: usize, // absolute line index in TerminalBuffer.lines[]
    pub(crate) col: usize, // column index within that line
}

pub(crate) struct Selection {
    pub(crate) dragging: bool,
    pub(crate) anchor: CellPos, // where the drag started
    pub(crate) active: CellPos, // current drag endpoint
}

impl Selection {
    /// Return (start, end) in reading order.
    pub(crate) fn ordered(&self) -> (CellPos, CellPos) {
        if self.anchor.row < self.active.row
            || (self.anchor.row == self.active.row && self.anchor.col <= self.active.col)
        {
            (self.anchor, self.active)
        } else {
            (self.active, self.anchor)
        }
    }
}

/// Convert pixel coordinates to a cell position in the buffer.
pub(crate) fn pixel_to_cell_in_rect(
    px: u32,
    py: u32,
    buf: &TerminalBuffer,
    rect: Rect,
    cell_w: u16,
    cell_h: u16,
) -> CellPos {
    let cell_w = cell_w as u32;
    let cell_h = cell_h as u32;
    let local_x = px.saturating_sub(rect.x as u32);
    let local_y = py.saturating_sub(rect.y as u32);
    let col = if local_x > TEXT_PAD as u32 {
        ((local_x - TEXT_PAD as u32) / cell_w) as usize
    } else {
        0
    };
    let screen_row = if local_y > TEXT_PAD as u32 {
        ((local_y - TEXT_PAD as u32) / cell_h) as usize
    } else {
        0
    };
    let row = buf.scroll_offset + screen_row;
    let row = row.min(buf.lines.len().saturating_sub(1));
    let col = col.min(buf.cols.saturating_sub(1));
    CellPos { row, col }
}

/// Extract the word at a given cell position from the terminal buffer.
/// A "word" is a contiguous run of non-space characters.
pub(crate) fn word_at_cell(buf: &TerminalBuffer, row: usize, col: usize) -> String {
    if row >= buf.lines.len() {
        return String::new();
    }
    let line = &buf.lines[row];
    if col >= line.len() {
        return String::new();
    }
    if line[col].ch == ' ' {
        return String::new();
    }
    // Find word boundaries
    let mut start = col;
    while start > 0 && line[start - 1].ch != ' ' {
        start -= 1;
    }
    let mut end = col;
    while end + 1 < line.len() && line[end + 1].ch != ' ' {
        end += 1;
    }
    let mut word = String::new();
    for i in start..=end {
        word.push(line[i].ch);
    }
    word
}

/// Extract the selected text from the terminal buffer.
pub(crate) fn extract_selected_text(buf: &TerminalBuffer, sel: &Selection) -> String {
    let (start, end) = sel.ordered();
    let mut result = String::new();
    for row in start.row..=end.row {
        if row >= buf.lines.len() {
            break;
        }
        let line = &buf.lines[row];
        let c0 = if row == start.row { start.col } else { 0 };
        let c1 = if row == end.row {
            end.col + 1
        } else {
            line.len()
        };
        let c1 = c1.min(line.len());
        let mut line_text = String::new();
        for col in c0..c1 {
            line_text.push(line[col].ch);
        }
        // Trim trailing spaces
        while line_text.ends_with(' ') {
            line_text.pop();
        }
        if row > start.row {
            result.push('\n');
        }
        result.push_str(&line_text);
    }
    result
}
