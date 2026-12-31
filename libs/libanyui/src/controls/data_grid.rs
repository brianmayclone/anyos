//! DataGrid — full-featured data grid with sorting, resizing, reordering.

#[path = "data_grid_remap.rs"]
mod remap;

use crate::sort_key::sort_key;
use super::text_columns::{next_char, previous_char};
use crate::control::{Control, ControlBase, ControlKind, EventResponse};
use alloc::vec::Vec;

/// Scrollbar track width in logical pixels.
const SCROLLBAR_W: u32 = 10;
/// Padding around scrollbar edges.
const SCROLLBAR_PAD: i32 = 2;
/// Minimum thumb height in pixels.
const MIN_THUMB: i32 = 20;
/// The visible thumb is a slim capsule centred in the pointer target.
const THUMB_W: u32 = 6;
const THUMB_INSET: i32 = (SCROLLBAR_W - THUMB_W) as i32 / 2;
/// Logical space reserved by a visible scrollbar, including its edge padding.
const SCROLLBAR_EXTENT: u32 = SCROLLBAR_W + (SCROLLBAR_PAD as u32 * 2);

/// Text alignment within a cell.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CellAlign {
    Left = 0,
    Center = 1,
    Right = 2,
}

impl CellAlign {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Center,
            2 => Self::Right,
            _ => Self::Left,
        }
    }
}

const DOTS: &[u8] = "…".as_bytes();

/// How much of a line stays in front of "…" if it is wider than `width`.
fn shortened(line: &[u8], font: u16, size: u16, width: u32) -> Option<usize> {
    if crate::draw::measure_text_ex(line, font, size).0 <= width {
        return None;
    }
    let dots = crate::draw::measure_text_ex(DOTS, font, size).0;
    let (mut lo, mut hi) = (0, line.len());
    while lo < hi {
        let mut mid = (lo + hi + 1) / 2;
        while mid > lo && mid < line.len() && line[mid] & 0xc0 == 0x80 {
            mid -= 1;
        }
        if mid == lo {
            break;
        }
        if crate::draw::measure_text_ex(&line[..mid], font, size).0 + dots <= width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    Some(lo)
}

/// Half the way to white, with the same transparency.
fn lighter(pixel: u32) -> u32 {
    pixel & 0xFF00_0000 | 0x0080_8080 + ((pixel >> 1) & 0x007F_7F7F)
}

/// Per-cell icon (ARGB pixel data).
pub struct CellIcon {
    pub pixels: Vec<u32>,
    pub width: u16,
    pub height: u16,
}

/// Sort direction for a column.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SortDirection {
    None,
    Ascending,
    Descending,
}

/// How a column's data should be compared when sorting.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum SortType {
    /// Lexicographic byte comparison (default).
    String = 0,
    /// Numeric comparison — parses leading digits, falls back to lexicographic.
    Numeric = 1,
}

impl SortType {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Numeric,
            _ => Self::String,
        }
    }
}

/// A single column definition.
#[derive(Clone)]
pub struct Column {
    pub header: Vec<u8>,
    pub width: u32,
    pub min_width: u32,
    pub align: CellAlign,
    pub sort_type: SortType,
    /// Takes the room that the other columns leave, but at least this much
    pub fill: Option<u32>,
}

/// Row selection mode.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SelectionMode {
    Single,
    Multi,
}

/// Drag interaction state machine.
#[derive(Clone, Copy, PartialEq, Eq)]
enum DragMode {
    None,
    Resizing {
        col_index: usize,
        drag_start_x: i32,
        original_width: u32,
    },
    Reordering {
        col_index: usize,
        drag_start_x: i32,
        current_x: i32,
    },
}

/// Connector line between rows (drawn in a specific column).
pub struct ConnectorLine {
    pub start_row: usize,
    pub end_row: usize,
    pub color: u32,
    pub filled: bool,
}

pub struct DataGrid {
    pub(crate) base: ControlBase,
    columns: Vec<Column>,
    display_order: Vec<usize>,
    cell_data: Vec<Vec<u8>>,
    /// Shown in the middle while there are no rows.
    empty_text: Vec<u8>,
    cell_colors: Vec<u32>,
    cell_bg_colors: Vec<u32>,
    /// Per-character text colors. Flat array of u32 ARGB values.
    char_colors: Vec<u32>,
    /// Per-cell offset into `char_colors`. One entry per cell.
    /// `u32::MAX` means no per-char colors (use cell default).
    char_color_offsets: Vec<u32>,
    /// One mark per cell, see `mark.rs`.
    cell_marks: Vec<u8>,
    cell_icons: Vec<Option<CellIcon>>,
    pub(crate) row_count: usize,
    sort_column: Option<usize>,
    sort_direction: SortDirection,
    sorted_rows: Vec<usize>,
    pub(crate) scroll_y: i32,
    scroll_x: i32,
    selection_mode: SelectionMode,
    selected_rows: Vec<u8>,
    anchor_row: Option<usize>,
    collapse_on_click: bool,
    drag_mode: DragMode,
    hovered_row: Option<usize>,
    pub(crate) header_height: u32,
    pub(crate) row_height: u32,
    pub(crate) font_size: u16,
    /// Per-row minimap colors (one u32 per row, 0 = no marker). Shown in scrollbar.
    minimap_colors: Vec<u32>,
    /// Last clicked column (display index), set by handle_click.
    pub(crate) last_click_col: i32,
    /// Connector lines drawn over a column (visual only).
    connector_lines: Vec<ConnectorLine>,
    /// Column index (display) in which connector lines are drawn.
    connector_column: usize,
    /// Per-row left indent in pixels. Applied to the column specified by `indent_column`.
    /// Used for tree-like indentation in process lists etc.
    row_indents: Vec<u16>,
    /// Logical column index to which row_indents are applied (default: 0).
    indent_column: usize,
    /// True while the user is dragging the scrollbar thumb.
    dragging_scrollbar: bool,
    dragging_h_scrollbar: bool,
    /// Mouse-Y offset from thumb top when scrollbar drag started.
    scrollbar_drag_anchor: i32,
    /// Bitmask of logical columns that can be edited in-place.
    editable_columns: u32,
    editing_row: Option<usize>,
    editing_col: Option<usize>,
    edit_buffer: Vec<u8>,
    edit_cursor: usize,
    /// The whole text of the cell is selected: typing replaces it.
    edit_all: bool,
    /// The mouse button that is down has ended the editing of a cell.
    ended_edit: bool,
    /// Per data-row editor kind used by property-grid style value columns.
    /// 0=text, 1=int, 2=bool, 3=color, 4=enum.
    row_editor_kinds: Vec<u8>,
    /// Per data-row pipe-separated option list for enum-like editors.
    row_editor_options: Vec<Vec<u8>>,
    /// The program sorts its rows. A click on a header only changes the arrow.
    manual_sort: bool,
    /// One entry per data row: 0 no triangle, 1 closed, 2 open. Drawn in
    /// `indent_column`. Empty for grids without a tree.
    disclosure: Vec<u8>,
    toggled: Option<usize>,
}

/// Width of a triangle, before scaling.
/// Size of the check box in a cell.
const CHECK_BOX: u32 = 16;
const DISCLOSURE_WIDTH: i32 = 16;

impl DataGrid {
    pub fn new(base: ControlBase) -> Self {
        Self {
            base,
            columns: Vec::new(),
            display_order: Vec::new(),
            cell_data: Vec::new(),
            empty_text: Vec::new(),
            cell_colors: Vec::new(),
            cell_bg_colors: Vec::new(),
            char_colors: Vec::new(),
            char_color_offsets: Vec::new(),
            cell_marks: Vec::new(),
            cell_icons: Vec::new(),
            row_count: 0,
            sort_column: None,
            sort_direction: SortDirection::None,
            sorted_rows: Vec::new(),
            scroll_y: 0,
            scroll_x: 0,
            selection_mode: SelectionMode::Single,
            selected_rows: Vec::new(),
            anchor_row: None,
            collapse_on_click: false,
            drag_mode: DragMode::None,
            hovered_row: None,
            header_height: 32,
            row_height: 28,
            font_size: 0,
            minimap_colors: Vec::new(),
            last_click_col: -1,
            connector_lines: Vec::new(),
            connector_column: 2,
            row_indents: Vec::new(),
            indent_column: 0,
            dragging_scrollbar: false,
            dragging_h_scrollbar: false,
            scrollbar_drag_anchor: 0,
            editable_columns: 0,
            editing_row: None,
            editing_col: None,
            edit_buffer: Vec::new(),
            edit_cursor: 0,
            edit_all: false,
            ended_edit: false,
            row_editor_kinds: Vec::new(),
            row_editor_options: Vec::new(),
            manual_sort: false,
            disclosure: Vec::new(),
            toggled: None,
        }
    }

    // ── Column API ─────────────────────────────────────────────────

    pub fn set_columns_from_data(&mut self, data: &[u8]) {
        self.columns.clear();
        self.display_order.clear();
        // Format: header\x1Fwidth\x1Falign[\x1Fsort_type[\x1Ffill]]\x1E...
        for (i, col_data) in data.split(|&b| b == 0x1E).enumerate() {
            let parts: Vec<&[u8]> = col_data.split(|&b| b == 0x1F).collect();
            let header = parts.first().copied().unwrap_or(&[]);
            let width = parts.get(1).and_then(|s| parse_u32(s)).unwrap_or(100);
            let align = parts
                .get(2)
                .and_then(|s| s.first().map(|&b| CellAlign::from_u8(b.wrapping_sub(b'0'))))
                .unwrap_or(CellAlign::Left);
            let sort_type = parts
                .get(3)
                .and_then(|s| s.first().map(|&b| SortType::from_u8(b.wrapping_sub(b'0'))))
                .unwrap_or(SortType::String);
            self.columns.push(Column {
                header: header.to_vec(),
                width,
                min_width: 30,
                align,
                sort_type,
                fill: parts.get(4).filter(|f| **f == b"1").map(|_| width),
            });
            self.display_order.push(i);
        }
        self.fit_fill();
        self.base.mark_dirty();
    }

    /// Width of the column with logical index `col_index` (0 if out of range).
    pub fn column_width(&self, col_index: usize) -> u32 {
        self.columns.get(col_index).map_or(0, |c| c.width)
    }

    /// Logical column index shown at display position `pos` (-1 if out of range).
    pub fn display_column(&self, pos: usize) -> i32 {
        self.display_order.get(pos).map_or(-1, |&l| l as i32)
    }

    pub fn column_count(&self) -> usize {
        self.columns.len()
    }

    pub fn set_column_width(&mut self, col_index: usize, width: u32) {
        if col_index < self.columns.len() {
            self.columns[col_index].width = width.max(self.columns[col_index].min_width);
            self.base.mark_dirty();
        }
    }

    /// Set the sort comparison type for a column.
    pub fn set_column_sort_type(&mut self, col_index: usize, sort_type: SortType) {
        if col_index < self.columns.len() {
            self.columns[col_index].sort_type = sort_type;
        }
    }

    // ── Cell data API ──────────────────────────────────────────────

    pub fn set_data_from_encoded(&mut self, data: &[u8]) {
        if data.is_empty() {
            self.set_row_count(0);
            return;
        }
        self.cell_data.clear();
        self.row_count = 0;
        let col_count = self.columns.len().max(1);
        for row_data in data.split(|&b| b == 0x1E) {
            let cells: Vec<&[u8]> = row_data.split(|&b| b == 0x1F).collect();
            for (ci, cell) in cells.iter().enumerate() {
                if ci >= col_count {
                    break;
                }
                self.cell_data.push(cell.to_vec());
            }
            // Pad with empty cells if row has fewer columns
            for _ in cells.len()..col_count {
                self.cell_data.push(Vec::new());
            }
            self.row_count += 1;
        }
        self.clamp_scroll();
        self.resize_selection();
        self.rebuild_sort();
        self.base.mark_dirty();
    }

    pub fn set_row_count(&mut self, count: usize) {
        let col_count = self.columns.len().max(1);
        if count > self.row_count {
            for _ in self.row_count * col_count..count * col_count {
                self.cell_data.push(Vec::new());
            }
        } else if count < self.row_count {
            self.cell_data.truncate(count * col_count);
        }
        self.row_count = count;
        self.clamp_scroll();
        self.resize_selection();
        self.rebuild_sort();
        self.base.mark_dirty();
    }

    pub fn set_cell(&mut self, row: usize, col: usize, text: &[u8]) {
        let col_count = self.columns.len().max(1);
        let idx = row * col_count + col;
        if idx < self.cell_data.len() {
            if self.cell_data[idx].as_slice() != text {
                self.cell_data[idx].clear();
                self.cell_data[idx].extend_from_slice(text);
                self.base.mark_dirty();
            }
        }
    }

    pub fn get_cell(&self, row: usize, col: usize) -> &[u8] {
        let col_count = self.columns.len().max(1);
        let idx = row * col_count + col;
        self.cell_data.get(idx).map(|v| v.as_slice()).unwrap_or(&[])
    }

    pub fn set_editable_columns(&mut self, mask: u32) {
        self.editable_columns = mask;
        self.cancel_edit();
        self.base.mark_dirty();
    }

    pub fn set_row_editor_kinds_from_encoded(&mut self, data: &[u8]) {
        self.row_editor_kinds.clear();
        for row_data in data.split(|&b| b == 0x1E) {
            let kind = row_data
                .first()
                .copied()
                .map(|b| b.saturating_sub(b'0'))
                .unwrap_or(0)
                .min(4);
            self.row_editor_kinds.push(kind);
        }
        self.base.mark_dirty();
    }

    pub fn set_row_editor_options_from_encoded(&mut self, data: &[u8]) {
        self.row_editor_options.clear();
        for row_data in data.split(|&b| b == 0x1E) {
            self.row_editor_options.push(row_data.to_vec());
        }
        self.base.mark_dirty();
    }

    pub fn set_cell_colors(&mut self, colors: &[u32]) {
        if self.cell_colors.as_slice() != colors {
            self.cell_colors = colors.to_vec();
            self.base.mark_dirty();
        }
    }

    /// Marks in front of the texts, one per cell and 0 for none.
    pub fn set_cell_marks(&mut self, marks: &[u8]) {
        if self.cell_marks.as_slice() != marks {
            self.cell_marks = marks.to_vec();
            self.base.mark_dirty();
        }
    }

    pub fn set_cell_bg_colors(&mut self, colors: &[u32]) {
        if self.cell_bg_colors.as_slice() != colors {
            self.cell_bg_colors = colors.to_vec();
            self.base.mark_dirty();
        }
    }

    /// Set per-character text colors for cells.
    /// `colors`: flat array of u32 ARGB values (one per character).
    /// `offsets`: one entry per cell — index into `colors` where that cell's
    ///   per-char colors begin. Use `u32::MAX` for cells without per-char colors.
    pub fn set_char_colors(&mut self, colors: &[u32], offsets: &[u32]) {
        self.char_colors = colors.to_vec();
        self.char_color_offsets = offsets.to_vec();
        self.base.mark_dirty();
    }

    /// Set an icon (ARGB pixels) for a specific cell. The icon is drawn before the text.
    /// Without pixels the cell loses its icon.
    pub fn set_cell_icon(&mut self, row: usize, col: usize, pixels: &[u32], w: u16, h: u16) {
        let col_count = self.columns.len().max(1);
        let idx = row * col_count + col;
        if w == 0 || h == 0 {
            if let Some(icon) = self.cell_icons.get_mut(idx) {
                *icon = None;
                self.base.mark_dirty();
            }
            return;
        }
        // Extend the icons vec if needed
        if idx >= self.cell_icons.len() {
            self.cell_icons.resize_with(idx + 1, || None);
        }
        self.cell_icons[idx] = Some(CellIcon {
            pixels: pixels.to_vec(),
            width: w,
            height: h,
        });
        self.base.mark_dirty();
    }

    /// Set per-row minimap colors (shown in the scrollbar track).
    /// One color per row; 0 means no marker.
    pub fn set_minimap_colors(&mut self, colors: &[u32]) {
        self.minimap_colors = colors.to_vec();
        self.base.mark_dirty();
    }

    /// Set per-row left indent in pixels. Applied to the column set by `set_indent_column`.
    /// The indent shifts icon + text to the right by the given amount.
    /// `indents` has one entry per row (u16 pixel value, 0 = no indent).
    pub fn set_row_indents(&mut self, indents: &[u16]) {
        self.row_indents = indents.to_vec();
        self.base.mark_dirty();
    }

    /// Set which logical column receives the per-row indent (default: 0).
    pub fn set_indent_column(&mut self, col: usize) {
        self.indent_column = col;
    }

    /// Leave the order of the rows to the program. It reads the wanted order
    /// with `sort_order` and sets its rows again.
    pub fn set_manual_sort(&mut self, on: bool) {
        self.manual_sort = on;
        self.rebuild_sort();
        self.base.mark_dirty();
    }

    /// Logical column and direction the user or the program chose.
    pub fn sort_order(&self) -> Option<(usize, SortDirection)> {
        if self.sort_direction == SortDirection::None {
            return None;
        }
        let column = *self.display_order.get(self.sort_column?)?;
        Some((column, self.sort_direction))
    }

    /// Show rows as a tree. One entry per row: 0 none, 1 closed, 2 open.
    pub fn set_disclosure(&mut self, rows: &[u8]) {
        self.disclosure = rows.to_vec();
        self.base.mark_dirty();
    }

    /// The row whose triangle was used since the last call. The program opens
    /// or closes it by setting its rows again.
    pub fn take_toggled(&mut self) -> Option<usize> {
        self.toggled.take()
    }

    /// Row and column of the check box at this place.
    fn check_box_at(&self, lx: i32, ly: i32) -> Option<(usize, usize)> {
        let row = self.data_row(self.row_at_y(ly)?);
        let column = self.column_at_x(lx)?;
        let logical = self.display_order[column];
        if logical != 1 || self.row_editor_kind(row) != 2 || !self.is_col_editable(logical) {
            return None;
        }
        let start = self.display_order[..column].iter().map(|&c| self.columns[c].width as i32).sum::<i32>() - self.scroll_x;
        (lx < start + CHECK_BOX as i32 + 16).then_some((row, logical))
    }

    fn disclosure_at(&self, lx: i32, ly: i32) -> Option<usize> {
        let row = self.data_row(self.row_at_y(ly)?);
        if self.disclosure.get(row).copied().unwrap_or(0) == 0 {
            return None;
        }
        let column = self.column_at_x(lx)?;
        if self.display_order[column] != self.indent_column {
            return None;
        }
        let before: i32 = self.display_order[..column].iter().map(|&c| self.columns[c].width as i32).sum();
        let pad = if column == 0 { 12 } else { 8 };
        let start = before - self.scroll_x + pad + self.row_indents.get(row).copied().unwrap_or(0) as i32;
        (lx >= start - 4 && lx < start + DISCLOSURE_WIDTH).then_some(row)
    }

    /// Get the display column index of the last click (-1 if none).
    pub fn last_click_col(&self) -> i32 {
        self.last_click_col
    }

    fn is_col_editable(&self, logical_col: usize) -> bool {
        logical_col < 32 && (self.editable_columns & (1u32 << logical_col)) != 0
    }

    fn row_editor_kind(&self, data_row: usize) -> u8 {
        self.row_editor_kinds.get(data_row).copied().unwrap_or(0)
    }

    fn typed_editor_active(&self, data_row: usize, logical_col: usize) -> bool {
        logical_col == 1 && self.row_editor_kind(data_row) != 0
    }

    fn toggle_bool_cell(&mut self, row: usize, col: usize) -> bool {
        let current = self.get_cell(row, col);
        let next = if ascii_eq_ignore_case(current, b"true") || current == b"1" {
            b"false".as_slice()
        } else {
            b"true".as_slice()
        };
        self.set_cell(row, col, next);
        self.clear_selection();
        self.set_row_selected(row, true);
        self.base.state = row as u32;
        self.last_click_col = col as i32;
        self.base.mark_dirty();
        true
    }

    fn cycle_enum_cell(&mut self, row: usize, col: usize) -> bool {
        let Some(options) = self.row_editor_options.get(row) else {
            return false;
        };
        if options.is_empty() {
            return false;
        }
        let current = self.get_cell(row, col);
        let mut first: Option<&[u8]> = None;
        let mut next: Option<&[u8]> = None;
        let mut found_current = false;
        for option in options.split(|&b| b == b'|') {
            if option.is_empty() {
                continue;
            }
            if first.is_none() {
                first = Some(option);
            }
            if found_current {
                next = Some(option);
                break;
            }
            if option == current {
                found_current = true;
            }
        }
        let value = next.or(first).unwrap_or(current).to_vec();
        self.set_cell(row, col, &value);
        self.clear_selection();
        self.set_row_selected(row, true);
        self.base.state = row as u32;
        self.last_click_col = col as i32;
        self.base.mark_dirty();
        true
    }

    fn start_edit(&mut self, data_row: usize, display_col: usize) -> bool {
        if data_row >= self.row_count || display_col >= self.display_order.len() {
            return false;
        }
        let logical_col = self.display_order[display_col];
        if !self.is_col_editable(logical_col) {
            return false;
        }
        self.edit(data_row, display_col)
    }

    /// True while the user types into a cell.
    pub fn is_editing(&self) -> bool {
        self.editing_row.is_some()
    }

    /// Starts editing a cell for the program, whatever its column allows the user.
    pub fn edit_cell(&mut self, data_row: usize, logical_col: usize) -> bool {
        let place = self.display_order.iter().position(|&c| c == logical_col);
        data_row < self.row_count && place.is_some_and(|display_col| self.edit(data_row, display_col))
    }

    fn edit(&mut self, data_row: usize, display_col: usize) -> bool {
        let logical_col = self.display_order[display_col];
        if self.typed_editor_active(data_row, logical_col)
            && matches!(self.row_editor_kind(data_row), 2 | 4)
        {
            return match self.row_editor_kind(data_row) {
                2 => self.toggle_bool_cell(data_row, logical_col),
                4 => self.cycle_enum_cell(data_row, logical_col),
                _ => false,
            };
        }
        self.edit_buffer = self.get_cell(data_row, logical_col).to_vec();
        self.edit_cursor = self.edit_buffer.len();
        self.edit_all = !self.edit_buffer.is_empty();
        self.editing_row = Some(data_row);
        self.editing_col = Some(logical_col);
        self.clear_selection();
        self.set_row_selected(data_row, true);
        self.base.state = data_row as u32;
        self.last_click_col = display_col as i32;
        self.base.mark_dirty();
        true
    }

    fn commit_edit(&mut self) -> bool {
        let Some(row) = self.editing_row else {
            return false;
        };
        let Some(col) = self.editing_col else {
            return false;
        };
        let value = self.edit_buffer.clone();
        self.set_cell(row, col, &value);
        self.editing_row = None;
        self.editing_col = None;
        self.edit_buffer.clear();
        self.edit_cursor = 0;
        self.base.state = row as u32;
        self.base.mark_dirty();
        true
    }

    /// Removes the selected text. Any key but a modifier ends the selection.
    fn drop_edit_selection(&mut self) -> bool {
        let all = core::mem::take(&mut self.edit_all);
        if all {
            self.edit_buffer.clear();
            self.edit_cursor = 0;
            self.base.mark_dirty();
        }
        all
    }

    /// Text without line breaks at the caret, or instead of the selection.
    fn insert_edit_text(&mut self, text: &str) {
        self.drop_edit_selection();
        let color = self.editing_row.is_some_and(|row| self.row_editor_kind(row) == 3);
        for ch in text.chars().filter(|c| !c.is_control() && (!color || is_argb_editor_char(*c as u32))) {
            let at = self.edit_cursor.min(self.edit_buffer.len());
            self.edit_buffer.splice(at..at, ch.encode_utf8(&mut [0; 4]).bytes());
            self.edit_cursor = at + ch.len_utf8();
        }
        self.base.mark_dirty();
    }

    fn cancel_edit(&mut self) {
        self.editing_row = None;
        self.editing_col = None;
        self.edit_buffer.clear();
        self.edit_cursor = 0;
    }

    /// Set connector lines (drawn over a column, typically the separator).
    pub fn set_connector_lines(&mut self, lines: Vec<ConnectorLine>) {
        self.connector_lines = lines;
        self.base.mark_dirty();
    }

    /// Set which display column connector lines are drawn in.
    pub fn set_connector_column(&mut self, col: usize) {
        self.connector_column = col;
        self.base.mark_dirty();
    }

    /// Get the first selected row index, or None.
    pub fn selected_row(&self) -> Option<usize> {
        for r in 0..self.row_count {
            if self.is_row_selected(r) {
                return Some(r);
            }
        }
        None
    }

    /// Clamp scroll offsets so the viewport doesn't extend past the content.
    pub(crate) fn clamp_scroll(&mut self) {
        let content_h = self.row_count as i32 * self.row_height as i32;
        let viewport_h = self.data_viewport_height() as i32;
        let max_scroll = (content_h - viewport_h).max(0);
        if self.scroll_y > max_scroll {
            self.scroll_y = max_scroll;
        }
        let max_scroll_x =
            (self.total_content_width() as i32 - self.data_viewport_width() as i32).max(0);
        if self.scroll_x > max_scroll_x {
            self.scroll_x = max_scroll_x;
        }
        self.scroll_x = self.scroll_x.max(0);
        self.scroll_y = self.scroll_y.max(0);
    }

    // ── Scrollbar helpers ─────────────────────────────────────────

    /// Fit the column that takes the remaining room to the width of the grid.
    /// The place of the scroll bar stays free, so nothing moves when it appears.
    fn fit_fill(&mut self) {
        let Some(at) = self.columns.iter().position(|c| c.fill.is_some()) else { return };
        let others = self.total_content_width() - self.columns[at].width;
        let room = self.base.w.saturating_sub(others + SCROLLBAR_EXTENT);
        self.columns[at].width = room.max(self.columns[at].fill.unwrap_or(0));
    }

    fn total_content_width(&self) -> u32 {
        self.display_order
            .iter()
            .filter_map(|&logical| self.columns.get(logical).map(|c| c.width))
            .sum()
    }

    fn scrollbar_presence(&self) -> (bool, bool) {
        let content_w = self.total_content_width();
        let content_h = self.row_count as u32 * self.row_height;
        let data_h = self.base.h.saturating_sub(self.header_height);
        let mut has_v = false;
        let mut has_h = false;
        for _ in 0..3 {
            let view_w = self
                .base
                .w
                .saturating_sub(if has_v { SCROLLBAR_EXTENT } else { 0 });
            let view_h = data_h.saturating_sub(if has_h { SCROLLBAR_EXTENT } else { 0 });
            let next_v = content_h > view_h && view_h > 4;
            let next_h = content_w > view_w && view_w > 4;
            if next_v == has_v && next_h == has_h {
                return (has_v, has_h);
            }
            has_v = next_v;
            has_h = next_h;
        }
        (has_v, has_h)
    }

    fn data_viewport_width(&self) -> u32 {
        let (has_v, _) = self.scrollbar_presence();
        self.base
            .w
            .saturating_sub(if has_v { SCROLLBAR_EXTENT } else { 0 })
    }

    fn data_viewport_height(&self) -> u32 {
        let (_, has_h) = self.scrollbar_presence();
        self.base
            .h
            .saturating_sub(self.header_height)
            .saturating_sub(if has_h { SCROLLBAR_EXTENT } else { 0 })
    }

    /// Returns (track_h, thumb_h, max_scroll) if the scrollbar is visible.
    /// All values are in logical pixels.
    fn scrollbar_metrics(&self) -> Option<(i32, i32, i32)> {
        let content_h = self.row_count as u32 * self.row_height;
        let view_h = self.data_viewport_height();
        if content_h <= view_h || view_h <= 4 {
            return None;
        }
        let track_h = (view_h - 4) as i32;
        let thumb_h =
            ((view_h as u64 * track_h as u64) / content_h as u64).max(MIN_THUMB as u64) as i32;
        let max_scroll = (content_h - view_h) as i32;
        Some((track_h, thumb_h, max_scroll))
    }

    /// Y position of thumb top, relative to the header bottom.
    fn scrollbar_thumb_y(&self, track_h: i32, thumb_h: i32, max_scroll: i32) -> i32 {
        let frac = if max_scroll > 0 {
            (self.scroll_y as i64 * (track_h - thumb_h) as i64 / max_scroll as i64) as i32
        } else {
            0
        };
        SCROLLBAR_PAD + frac.max(0).min(track_h - thumb_h)
    }

    /// Set scroll_y from a thumb-top position.
    fn set_scroll_from_thumb(
        &mut self,
        thumb_top: i32,
        track_h: i32,
        thumb_h: i32,
        max_scroll: i32,
    ) {
        let clamped = thumb_top.max(0).min(track_h - thumb_h);
        let new_scroll = if track_h > thumb_h {
            (clamped as i64 * max_scroll as i64 / (track_h - thumb_h) as i64) as i32
        } else {
            0
        };
        self.scroll_y = new_scroll.max(0).min(max_scroll);
    }

    /// Returns (track_w, thumb_w, max_scroll) if the horizontal scrollbar is visible.
    /// All values are in logical pixels.
    fn h_scrollbar_metrics(&self) -> Option<(i32, i32, i32)> {
        let content_w = self.total_content_width();
        let view_w = self.data_viewport_width();
        if content_w <= view_w || view_w <= 4 {
            return None;
        }
        let track_w = (view_w - 4) as i32;
        let thumb_w =
            ((view_w as u64 * track_w as u64) / content_w as u64).max(MIN_THUMB as u64) as i32;
        let max_scroll = (content_w - view_w) as i32;
        Some((track_w, thumb_w, max_scroll))
    }

    fn h_scrollbar_thumb_x(&self, track_w: i32, thumb_w: i32, max_scroll: i32) -> i32 {
        let frac = if max_scroll > 0 {
            (self.scroll_x as i64 * (track_w - thumb_w) as i64 / max_scroll as i64) as i32
        } else {
            0
        };
        SCROLLBAR_PAD + frac.max(0).min(track_w - thumb_w)
    }

    fn set_scroll_x_from_thumb(
        &mut self,
        thumb_left: i32,
        track_w: i32,
        thumb_w: i32,
        max_scroll: i32,
    ) {
        let clamped = thumb_left.max(0).min(track_w - thumb_w);
        let new_scroll = if track_w > thumb_w {
            (clamped as i64 * max_scroll as i64 / (track_w - thumb_w) as i64) as i32
        } else {
            0
        };
        self.scroll_x = new_scroll.max(0).min(max_scroll);
    }

    // ── Selection ──────────────────────────────────────────────────

    pub fn set_selection_mode(&mut self, mode: SelectionMode) {
        self.selection_mode = mode;
    }

    pub fn is_row_selected(&self, row: usize) -> bool {
        if row >= self.row_count {
            return false;
        }
        let byte = row / 8;
        let bit = row % 8;
        byte < self.selected_rows.len() && (self.selected_rows[byte] & (1 << bit)) != 0
    }

    pub(crate) fn set_row_selected(&mut self, row: usize, selected: bool) {
        if row >= self.row_count {
            return;
        }
        self.ensure_selection_bits();
        let byte = row / 8;
        let bit = row % 8;
        if selected {
            self.selected_rows[byte] |= 1 << bit;
        } else {
            self.selected_rows[byte] &= !(1 << bit);
        }
    }

    pub(crate) fn clear_selection(&mut self) {
        self.collapse_on_click = false;
        self.selected_rows.fill(0);
    }

    /// The program selects one row, or none with `u32::MAX`. A range that the
    /// user extends afterwards starts there, not at a row clicked before.
    pub(crate) fn select_from_program(&mut self, row: u32) {
        self.clear_selection();
        let index = row as usize;
        if row == u32::MAX || index >= self.row_count {
            self.anchor_row = None;
            self.base.state = u32::MAX;
            self.clamp_scroll();
        } else {
            self.anchor_row = Some(index);
            self.set_row_selected(index, true);
            self.base.state = row;
            self.scroll_to_row(index);
        }
        self.base.mark_dirty();
    }

    fn selected_count(&self) -> usize {
        (0..self.row_count).filter(|&row| self.is_row_selected(row)).count()
    }

    fn select_only(&mut self, data_row: usize) {
        self.clear_selection();
        self.set_row_selected(data_row, true);
        self.anchor_row = Some(data_row);
        self.base.state = data_row as u32;
    }

    fn apply_row_selection(&mut self, data_row: usize, modifiers: u32) -> bool {
        if data_row >= self.row_count {
            return false;
        }

        let ctrl = modifiers & crate::control::MOD_CTRL != 0;
        let shift = modifiers & crate::control::MOD_SHIFT != 0;
        let count = self.selected_count();
        let changed_before = count != 1
            || !self.is_row_selected(data_row)
            || self.base.state != data_row as u32;

        match self.selection_mode {
            SelectionMode::Single => {
                self.select_only(data_row);
                changed_before
            }
            SelectionMode::Multi => {
                if ctrl {
                    let was = self.is_row_selected(data_row);
                    self.set_row_selected(data_row, !was);
                    if !was {
                        self.anchor_row = Some(data_row);
                    }
                    self.base.state = data_row as u32;
                    true
                } else if shift {
                    self.select_up_to(data_row);
                    self.base.state = data_row as u32;
                    true
                } else if self.base.draggable && count > 1 && self.is_row_selected(data_row) {
                    // Drag start reads the selection before a click is delivered.
                    self.collapse_on_click = true;
                    self.base.state = data_row as u32;
                    false
                } else {
                    self.select_only(data_row);
                    changed_before
                }
            }
        }
    }

    /// Select all rows shown between the anchor and this one.
    fn select_up_to(&mut self, data_row: usize) {
        let end = self.visual_row(data_row).unwrap_or(0);
        let anchor = self.anchor_row.filter(|&r| r < self.row_count).unwrap_or(data_row);
        self.anchor_row = Some(anchor);
        let start = self.visual_row(anchor).unwrap_or(end);
        self.clear_selection();
        for row in start.min(end)..=start.max(end) {
            self.set_row_selected(self.data_row(row), true);
        }
    }

    // ── Sort ───────────────────────────────────────────────────────

    pub fn sort_by(&mut self, column: usize, direction: SortDirection) {
        self.sort_column = if direction == SortDirection::None {
            None
        } else {
            Some(column)
        };
        self.sort_direction = direction;
        self.rebuild_sort();
        self.base.mark_dirty();
    }

    fn rebuild_sort(&mut self) {
        if self.manual_sort || self.sort_direction == SortDirection::None || self.sort_column.is_none() {
            self.sorted_rows.clear();
            return;
        }
        let col_count = self.columns.len().max(1);
        let logical_col = match self.sort_column {
            Some(dc) if dc < self.display_order.len() => self.display_order[dc],
            _ => {
                self.sorted_rows.clear();
                return;
            }
        };
        let numeric = logical_col < self.columns.len()
            && self.columns[logical_col].sort_type == SortType::Numeric;
        self.sorted_rows = (0..self.row_count).collect();
        let ascending = self.sort_direction == SortDirection::Ascending;
        let data = &self.cell_data;
        self.sorted_rows.sort_by(|&a, &b| {
            let a_idx = a * col_count + logical_col;
            let b_idx = b * col_count + logical_col;
            let a_text = data.get(a_idx).map(|v| v.as_slice()).unwrap_or(&[]);
            let b_text = data.get(b_idx).map(|v| v.as_slice()).unwrap_or(&[]);
            let ord = if numeric {
                sort_key(a_text).cmp(&sort_key(b_text))
            } else {
                a_text.cmp(b_text)
            };
            if ascending {
                ord
            } else {
                ord.reverse()
            }
        });
    }

    // ── Hit-test helpers ───────────────────────────────────────────

    fn column_at_x(&self, lx: i32) -> Option<usize> {
        if lx >= self.data_viewport_width() as i32 {
            return None;
        }
        let mut col_x = -self.scroll_x;
        for (i, &logical) in self.display_order.iter().enumerate() {
            let w = self.columns[logical].width as i32;
            if lx >= col_x && lx < col_x + w {
                return Some(i);
            }
            col_x += w;
        }
        None
    }

    fn column_edge_at_x(&self, lx: i32) -> Option<(usize, i32)> {
        if lx >= self.data_viewport_width() as i32 {
            return None;
        }
        let mut col_x = -self.scroll_x;
        for (i, &logical) in self.display_order.iter().enumerate() {
            col_x += self.columns[logical].width as i32;
            if (lx - col_x).abs() <= 6 {
                return Some((i, col_x));
            }
        }
        None
    }

    fn row_at_y(&self, ly: i32) -> Option<usize> {
        if ly < self.header_height as i32 {
            return None;
        }
        if ly >= self.header_height as i32 + self.data_viewport_height() as i32 {
            return None;
        }
        let data_y = ly - self.header_height as i32 + self.scroll_y;
        let row = data_y / self.row_height as i32;
        if row >= 0 && (row as usize) < self.row_count {
            Some(row as usize)
        } else {
            None
        }
    }

    fn data_row(&self, vis_row: usize) -> usize {
        if self.sorted_rows.is_empty() {
            vis_row
        } else {
            self.sorted_rows[vis_row]
        }
    }

    /// Find the visual row index of the currently selected data row.
    fn selected_visual_row(&self) -> Option<usize> {
        // Of several rows, the one that was used last.
        let last = self.base.state as usize;
        let row = if self.is_row_selected(last) { last } else { self.selected_row()? };
        self.visual_row(row)
    }

    fn visual_row(&self, data_row: usize) -> Option<usize> {
        if self.sorted_rows.is_empty() {
            Some(data_row)
        } else {
            self.sorted_rows.iter().position(|&r| r == data_row)
        }
    }

    /// Select a visual row (handles sort mapping, clears old selection, scrolls into view).
    fn select_visual_row(&mut self, vis_row: usize, modifiers: u32) {
        let data_row = self.data_row(vis_row);
        if self.selection_mode == SelectionMode::Multi && modifiers & crate::control::MOD_SHIFT != 0 {
            self.select_up_to(data_row);
        } else {
            self.clear_selection();
            self.set_row_selected(data_row, true);
            self.anchor_row = Some(data_row);
        }
        self.base.state = data_row as u32;
        self.scroll_to_row(vis_row);
        self.base.mark_dirty();
    }

    /// Scroll to ensure a visual row is visible.
    pub fn scroll_to_row(&mut self, vis_row: usize) {
        let rh = self.row_height as i32;
        let row_top = vis_row as i32 * rh;
        let row_bottom = row_top + rh;
        let viewport_h = self.data_viewport_height() as i32;
        if viewport_h < rh {
            return; // without a size yet, every row would end up above the view
        }
        if row_top < self.scroll_y {
            self.scroll_y = row_top;
        } else if row_bottom > self.scroll_y + viewport_h {
            self.scroll_y = row_bottom - viewport_h;
        }
    }
}

impl Control for DataGrid {
    fn recolor(&mut self, change: &crate::theme::PaletteChange) {
        for color in &mut self.cell_colors {
            *color = change.text(*color);
        }
        for color in &mut self.cell_bg_colors {
            *color = change.fill(*color);
        }
    }

    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }
    fn kind(&self) -> ControlKind {
        ControlKind::DataGrid
    }

    fn set_size(&mut self, w: u32, h: u32) {
        if (w, h) == (self.base.w, self.base.h) {
            return;
        }
        if !self.base.dirty {
            self.base.prev_w = self.base.w;
            self.base.prev_h = self.base.h;
        }
        self.base.w = w;
        self.base.h = h;
        self.fit_fill();
        self.base.mark_dirty();
    }

    fn set_font_size(&mut self, size: u16) {
        self.font_size = size;
    }
    fn get_font_size(&self) -> u16 {
        if self.font_size > 0 {
            self.font_size
        } else {
            13
        }
    }

    fn scrollbar_hit_x(&self) -> Option<i32> {
        if self.scrollbar_metrics().is_some() {
            Some(self.data_viewport_width() as i32)
        } else {
            None
        }
    }

    fn scrollbar_hit_y(&self) -> Option<i32> {
        if self.h_scrollbar_metrics().is_some() {
            Some(self.header_height as i32 + self.data_viewport_height() as i32)
        } else {
            None
        }
    }

    fn text(&self) -> &[u8] {
        &self.empty_text
    }

    fn set_text(&mut self, text: &[u8]) {
        if self.empty_text != text {
            self.empty_text = text.to_vec();
            self.base.mark_dirty();
        }
    }

    fn render(&self, surface: &crate::draw::Surface, ax: i32, ay: i32) {
        let b = self.base();
        let ctx = crate::control::prepare_render(b, ax, ay);
        let (x, y, w, h) = (ctx.x, ctx.y, ctx.w, ctx.h);
        let tc = crate::theme::colors();

        // Scaled dimensions
        let hdr_h = crate::theme::scale(self.header_height);
        let rh_s = crate::theme::scale(self.row_height) as i32;
        let scroll_x_s = crate::theme::scale_i32(self.scroll_x);
        let scroll_y_s = crate::theme::scale_i32(self.scroll_y);
        let cell_pad = crate::theme::scale_i32(8);
        let icon_gap = crate::theme::scale_i32(8);
        // The first column keeps clear of the edge and the rounded highlight.
        let lead_pad = |column: usize| if column == 0 { crate::theme::scale_i32(12) } else { cell_pad };
        let logical_fs = if self.font_size > 0 {
            self.font_size
        } else {
            13
        };
        let fs = crate::draw::scale_font(logical_fs);

        let row_text_offset = crate::draw::caption_y(0, rh_s as u32, 0, fs);

        // Clip to control bounds (physical)
        let clipped = surface.with_clip(x, y, w, h);
        let data_view_w = crate::theme::scale(self.data_viewport_width());
        let data_view_h = crate::theme::scale(self.data_viewport_height());
        let data_clip = clipped.with_clip(x, y + hdr_h as i32, data_view_w, data_view_h);
        let header_clip = clipped.with_clip(x, y, data_view_w, hdr_h);

        // Background
        crate::draw::fill_rect(&clipped, x, y, w, h, tc.card_bg);

        if self.columns.is_empty() {
            return;
        }

        let col_count = self.columns.len();
        let summary = hdr_h == 0 && col_count == 1;
        let selection = if b.style.active_bg != 0 { b.style.active_bg } else { tc.selection };
        let selection_text = if b.style.active_text != 0 { b.style.active_text } else { 0xffffffff };
        let plain = self.base.style.plain_list;

        // ── Data rows (scrolled) ──
        let viewport_h = data_view_h as i32;
        if viewport_h > 0 && self.row_count > 0 {
            let vis_start = (scroll_y_s / rh_s).max(0) as usize;
            let vis_end =
                ((scroll_y_s + viewport_h) / rh_s + 2).min(self.row_count as i32) as usize;

            for vis_row in vis_start..vis_end {
                let data_row = self.data_row(vis_row);
                let row_y = y + hdr_h as i32 + (vis_row as i32) * rh_s - scroll_y_s;
                let rh_u = rh_s as u32;

                // Row background
                let selected = self.is_row_selected(data_row);
                if (summary || plain) && (selected || Some(vis_row) == self.hovered_row) {
                    let inset = crate::theme::scale(5);
                    let color = if selected { selection } else { tc.control_hover };
                    crate::draw::fill_rounded_rect(
                        &data_clip, x + inset as i32, row_y + 2,
                        data_view_w.saturating_sub(2 * inset), rh_u.saturating_sub(4),
                        crate::theme::scale(9), color,
                    );
                } else if selected || Some(vis_row) == self.hovered_row {
                    let inset = crate::theme::scale(4);
                    crate::draw::fill_rounded_rect(
                        &data_clip,
                        x + inset as i32,
                        row_y,
                        data_view_w.saturating_sub(2 * inset),
                        rh_u.saturating_sub(1),
                        crate::theme::scale(6).min(rh_u / 3),
                        if selected { selection } else { tc.control_hover },
                    );
                } else if !summary && !plain && vis_row % 2 == 1 {
                    crate::draw::fill_rect(&data_clip, x, row_y, data_view_w, rh_u, tc.alt_row_bg);
                }

                // Cell text + icons
                let mut col_x = x - scroll_x_s;
                for disp_col in 0..col_count {
                    let logical_col = self.display_order[disp_col];
                    let col = &self.columns[logical_col];
                    let col_w_s = crate::theme::scale(col.width);
                    let cell_idx = data_row * col_count + logical_col;

                    let cell_clip = data_clip.with_clip(col_x, row_y, col_w_s, rh_u);

                    // Draw per-cell background color (if set)
                    if cell_idx < self.cell_bg_colors.len() && self.cell_bg_colors[cell_idx] != 0 {
                        crate::draw::fill_rect(
                            &cell_clip,
                            col_x,
                            row_y,
                            col_w_s,
                            rh_u,
                            self.cell_bg_colors[cell_idx],
                        );
                    }

                    // Per-row indent (applied to the configured indent column)
                    let row_indent: i32 =
                        if logical_col == self.indent_column && data_row < self.row_indents.len() {
                            crate::theme::scale_i32(self.row_indents[data_row] as i32)
                        } else {
                            0
                        };

                    // The triangle of a tree, then the icon. Rows without
                    // a triangle keep its place, so that texts line up.
                    let row_indent = if logical_col == self.indent_column && !self.disclosure.is_empty() {
                        let open = self.disclosure.get(data_row).copied().unwrap_or(0);
                        if open != 0 {
                            super::chrome::draw_symbol(
                                &cell_clip,
                                col_x + lead_pad(disp_col) + row_indent + crate::theme::scale_i32(DISCLOSURE_WIDTH / 2 - 2),
                                row_y + rh_s / 2,
                                if open == 2 { super::chrome::Symbol::Down } else { super::chrome::Symbol::Right },
                                if selected { selection_text } else { tc.text_secondary },
                            );
                        }
                        row_indent + crate::theme::scale_i32(DISCLOSURE_WIDTH)
                    } else {
                        row_indent
                    };
                    let mut icon_offset: i32 = row_indent;
                    if cell_idx < self.cell_icons.len() {
                        if let Some(ref icon) = self.cell_icons[cell_idx] {
                            let iw = icon.width as i32;
                            let ih = icon.height as i32;
                            let ix = col_x + lead_pad(disp_col) + row_indent;
                            let iy = row_y + (rh_s - ih) / 2;
                            // A blue folder would vanish on the blue of a
                            // selected row, so icons are lighter there.
                            let light: Vec<u32>;
                            let pixels = if selected && !plain && b.style.active_bg == 0 {
                                light = icon.pixels.iter().map(|&p| lighter(p)).collect();
                                &light
                            } else {
                                &icon.pixels
                            };
                            crate::draw::blit_argb(
                                &cell_clip,
                                ix,
                                iy,
                                icon.width as u32,
                                icon.height as u32,
                                pixels,
                            );
                            icon_offset = row_indent + iw + icon_gap;
                        }
                    }
                    let mark = self.cell_marks.get(cell_idx).copied().unwrap_or(0) as u32;
                    if mark != 0 && col.align == CellAlign::Left {
                        let ink = if selected { selection_text } else { super::mark::color(mark) };
                        let side = super::mark::side(fs);
                        let x = col_x + lead_pad(disp_col) + icon_offset;
                        super::mark::draw(&cell_clip, mark, x, row_y + (rh_s - side as i32) / 2, side, ink);
                        icon_offset += super::mark::advance(mark, fs) as i32;
                    }

                    let editing_this_cell =
                        self.editing_row == Some(data_row) && self.editing_col == Some(logical_col);
                    let editor_kind = if logical_col == 1 {
                        self.row_editor_kind(data_row)
                    } else {
                        0
                    };
                    let text = if editing_this_cell {
                        self.edit_buffer.as_slice()
                    } else if cell_idx < self.cell_data.len() {
                        self.cell_data[cell_idx].as_slice()
                    } else {
                        &[]
                    };
                    if editing_this_cell {
                        crate::draw::fill_rect(
                            &cell_clip,
                            col_x + 1,
                            row_y + 2,
                            col_w_s.saturating_sub(2),
                            rh_u.saturating_sub(4),
                            tc.control_bg,
                        );
                        crate::draw::draw_border(
                            &cell_clip,
                            col_x + 1,
                            row_y + 2,
                            col_w_s.saturating_sub(2),
                            rh_u.saturating_sub(4),
                            tc.accent,
                        );
                    }

                    if !text.is_empty() || editing_this_cell {
                        // The accent colour would vanish on the selection.
                        let default_color = if cell_idx < self.cell_colors.len()
                            && self.cell_colors[cell_idx] != 0
                            && !(selected && [tc.accent, tc.text, tc.text_secondary, tc.text_disabled].contains(&self.cell_colors[cell_idx]))
                        {
                            self.cell_colors[cell_idx]
                        } else if editing_this_cell {
                            tc.text
                        } else if selected {
                            selection_text
                        } else {
                            tc.text
                        };

                        let decorator_offset = if !editing_this_cell {
                            draw_cell_editor_decorator(
                                &cell_clip,
                                col_x,
                                row_y,
                                col_w_s,
                                rh_u,
                                editor_kind,
                                text,
                                tc,
                            )
                        } else {
                            0
                        };
                        // The check box says it all.
                        let text = if editor_kind == 2 { &[] } else { text };
                        let text_x = match col.align {
                            CellAlign::Left => col_x + lead_pad(disp_col) + icon_offset,
                            CellAlign::Center => {
                                let (tw, _) = crate::draw::text_size_at(text, fs);
                                col_x + icon_offset + (col_w_s as i32 - icon_offset - tw as i32) / 2
                            }
                            CellAlign::Right => {
                                let (tw, _) = crate::draw::text_size_at(text, fs);
                                col_x + col_w_s as i32 - cell_pad - decorator_offset - tw as i32
                            }
                        };
                        let text_y = row_y + row_text_offset;

                        // Check for per-character colors
                        let has_char_colors = cell_idx < self.char_color_offsets.len()
                            && self.char_color_offsets[cell_idx] != u32::MAX;

                        if has_char_colors {
                            let base_off = self.char_color_offsets[cell_idx] as usize;
                            let text_len = text.len();
                            let mut cx = text_x;
                            let mut span_start = 0usize;
                            while span_start < text_len {
                                let cc_idx = base_off + span_start;
                                let span_color = if cc_idx < self.char_colors.len()
                                    && self.char_colors[cc_idx] != 0
                                {
                                    self.char_colors[cc_idx]
                                } else {
                                    default_color
                                };
                                let mut span_end = span_start + 1;
                                while span_end < text_len {
                                    let next_idx = base_off + span_end;
                                    let next_color = if next_idx < self.char_colors.len()
                                        && self.char_colors[next_idx] != 0
                                    {
                                        self.char_colors[next_idx]
                                    } else {
                                        default_color
                                    };
                                    if next_color != span_color {
                                        break;
                                    }
                                    span_end += 1;
                                }
                                let span = &text[span_start..span_end];
                                crate::draw::draw_text_sized(
                                    &cell_clip, cx, text_y, span_color, span, fs,
                                );
                                let (sw, _) = crate::draw::text_size_at(span, fs);
                                cx += sw as i32;
                                span_start = span_end;
                            }
                        } else if summary && !editing_this_cell && col.align == CellAlign::Left
                            && rh_s >= 2 * (fs as i32 + 4) && text.contains(&b'\n')
                        {
                            // A headerless single-column list accepts stacked lines.
                            // The title can include a right-aligned annotation after a tab.
                            let step = fs as i32 + crate::theme::scale_i32(6);
                            let lines = text.split(|&byte| byte == b'\n').take((rh_s / step) as usize);
                            let top = row_y + (rh_s - lines.clone().count() as i32 * step) / 2;
                            let left = text_x + crate::theme::scale_i32(8);
                            let right = col_x + col_w_s as i32 - cell_pad;
                            let muted = if selected { selection_text } else { tc.text_secondary };
                            for (i, mut line) in lines.enumerate() {
                                let color = if selected { selection_text }
                                    else if i > 1 { muted } else { default_color };
                                let ty = top + i as i32 * step;
                                let mut end = right;
                                if i == 0 {
                                    if let Some(tab) = line.iter().position(|&b| b == b'\t') {
                                        let note = &line[tab + 1..];
                                        line = &line[..tab];
                                        let small = crate::draw::scale_font(12);
                                        let nw = crate::draw::text_size_at(note, small).0 as i32;
                                        if nw > 0 && nw * 2 < right - left {
                                            crate::draw::draw_text_sized(&cell_clip, right - nw, ty + 1, muted, note, small);
                                            end -= nw + cell_pad;
                                        }
                                    }
                                }
                                let clip = cell_clip.with_clip(left, ty, (end - left).max(0) as u32, step as u32);
                                let font = if i == 0 { 1 } else { 0 };
                                let size = if i == 0 { crate::draw::scale_font(15) } else { fs };
                                let width = (end - left).max(0) as u32;
                                // Fit only visible rows, retaining the original data on resize.
                                if let Some(cut) = shortened(line, font, size, width) {
                                    line = &line[..cut];
                                    let dx = crate::draw::measure_text_ex(line, font, size).0 as i32;
                                    crate::draw::draw_text_ex(&clip, left + dx, ty, color, DOTS, font, size);
                                }
                                crate::draw::draw_text_ex(&clip, left, ty, color, line, font, size);
                            }
                        } else {
                            let room = col_x + col_w_s as i32 - cell_pad - decorator_offset - text_x;
                            let cut = if col.align == CellAlign::Left && !editing_this_cell {
                                shortened(text, 0, fs, room.max(0) as u32)
                            } else {
                                None
                            };
                            let shown = &text[..cut.unwrap_or(text.len())];
                            if editing_this_cell && self.edit_all {
                                let width = crate::draw::text_size_at(shown, fs).0 + 2;
                                let height = rh_u.saturating_sub(10);
                                crate::draw::fill_rect(&cell_clip, text_x - 1, row_y + 5, width, height, tc.selection);
                            }
                            crate::draw::draw_text_sized(
                                &cell_clip, text_x, text_y, default_color, shown, fs,
                            );
                            if cut.is_some() {
                                let dx = crate::draw::text_size_at(shown, fs).0 as i32;
                                crate::draw::draw_text_sized(
                                    &cell_clip, text_x + dx, text_y, default_color, DOTS, fs,
                                );
                            }
                        }

                        if editing_this_cell {
                            let cursor_prefix = &text[..self.edit_cursor.min(text.len())];
                            let (prefix_w, _) = crate::draw::text_size_at(cursor_prefix, fs);
                            let caret_x = text_x + prefix_w as i32 + 1;
                            crate::caret::draw(
                                &cell_clip,
                                caret_x,
                                row_y + 5,
                                1,
                                rh_u.saturating_sub(10),
                                tc.accent,
                            );
                        }
                    }

                    col_x += col_w_s as i32;
                }

                if plain { continue; }
                // Row separator. The alternating fill already guides the eye.
                let inset = crate::theme::scale(if summary { 16 } else { 8 });
                crate::draw::fill_rect(
                    &data_clip,
                    x + inset as i32,
                    row_y + rh_s - 1,
                    data_view_w.saturating_sub(inset * 2),
                    1,
                    crate::theme::with_alpha(tc.separator, if summary { 170 } else { 70 }),
                );
            }
        }

        if self.row_count == 0 && !self.empty_text.is_empty() && viewport_h > fs as i32 {
            let font = crate::draw::DEFAULT_FONT_ID;
            let room = data_view_w.saturating_sub(2 * cell_pad as u32);
            let mut text = self.empty_text.clone();
            if let Some(keep) = shortened(&text, font, fs, room) {
                text.truncate(keep);
                text.extend_from_slice(DOTS);
            }
            let (width, height) = crate::draw::measure_text_ex(&text, font, fs);
            crate::draw::draw_text_ex(
                &data_clip,
                x + (data_view_w as i32 - width as i32) / 2,
                y + hdr_h as i32 + (viewport_h - height as i32) * 2 / 5,
                tc.text_secondary, &text, font, fs,
            );
        }

        // ── Header (drawn over data, doesn't scroll vertically) ──
        crate::draw::fill_rect(&clipped, x, y, w, hdr_h, tc.card_bg);

        let hdr_fs = crate::draw::scale_font(13);
        let text_y = crate::draw::caption_y(y, hdr_h, 0, hdr_fs);
        let mut col_x = x - scroll_x_s;
        for disp_col in 0..col_count {
            if hdr_h == 0 { break; }
            let logical_col = self.display_order[disp_col];
            let col = &self.columns[logical_col];
            let col_w_s = crate::theme::scale(col.width);

            // Header text (clipped to column bounds)

            let hdr_clip = header_clip.with_clip(col_x, y, col_w_s, hdr_h);
            // A caption stands over its values.
            let header_x = if matches!(col.align, CellAlign::Right) {
                let (tw, _) = crate::draw::text_size_at(col.header.as_slice(), hdr_fs);
                // The sort arrow keeps its place at the right edge.
                let arrow = if self.sort_column == Some(disp_col) { crate::theme::scale_i32(12) } else { 0 };
                (col_x + col_w_s as i32 - cell_pad - arrow - tw as i32).max(col_x + cell_pad)
            } else {
                col_x + lead_pad(disp_col)
            };
            crate::draw::draw_text_sized(
                &hdr_clip,
                header_x,
                text_y,
                tc.text_secondary,
                &col.header,
                hdr_fs,
            );

            // Sort indicator
            if self.sort_column == Some(disp_col) && self.sort_direction != SortDirection::None {
                let ix = col_x + col_w_s as i32 - crate::theme::scale_i32(16);
                let iy = y + (hdr_h as i32) / 2;
                if self.sort_direction == SortDirection::Ascending {
                    draw_sort_arrow_up(&header_clip, ix, iy, tc.accent);
                } else {
                    draw_sort_arrow_down(&header_clip, ix, iy, tc.accent);
                }
            }

            col_x += col_w_s as i32;
            if plain { continue; }
            // Only the header shows where a column can be resized.
            let inset = (hdr_h / 4) as i32;
            let sep_h = hdr_h - 2 * inset as u32;
            crate::draw::fill_rect(
                &clipped.with_clip(x, y, data_view_w, hdr_h),
                col_x - 1,
                y + inset,
                1,
                sep_h,
                crate::theme::with_alpha(tc.separator, 170),
            );
        }

        // Header bottom border
        if hdr_h > 0 {
            let color = crate::theme::with_alpha(tc.separator, 170);
            crate::draw::fill_rect(&clipped, x, y + hdr_h as i32 - 1, w, 1, color);
        }

        // ── Reorder visual feedback ──
        if let DragMode::Reordering {
            col_index,
            current_x,
            drag_start_x,
        } = self.drag_mode
        {
            if (current_x - drag_start_x).abs() > 5 && col_index < self.display_order.len() {
                let logical = self.display_order[col_index];
                let cw = crate::theme::scale(self.columns[logical].width);
                let cx_s = crate::theme::scale_i32(current_x);
                crate::draw::fill_rect(&clipped, x + cx_s, y, cw, h, 0x40007AFF);
                crate::draw::fill_rect(&clipped, x + cx_s, y, 2, h, tc.accent);
            }
        }

        // ── Vertical scrollbar + minimap ──
        let content_h_s = self.row_count as u32 * crate::theme::scale(self.row_height);
        let view_h_s = data_view_h;
        if content_h_s > view_h_s && view_h_s > 4 {
            let bar_w = crate::theme::scale(SCROLLBAR_W);
            let bar_x = x + data_view_w as i32 + crate::theme::scale_i32(SCROLLBAR_PAD);
            let track_y = y + hdr_h as i32 + crate::theme::scale_i32(SCROLLBAR_PAD);
            let track_h = (view_h_s as i32 - crate::theme::scale_i32(SCROLLBAR_PAD * 2)).max(1);

            let has_minimap = !self.minimap_colors.is_empty();
            if has_minimap && self.row_count > 0 && track_h > 0 {
                let total = self.row_count as i32;
                for (row, &color) in self.minimap_colors.iter().enumerate() {
                    if color == 0 || row >= self.row_count {
                        continue;
                    }
                    let py = track_y + (row as i64 * track_h as i64 / total as i64) as i32;
                    let ph = ((track_h as i64 / total as i64).max(1)).min(3) as u32;
                    crate::draw::fill_rect(&clipped, bar_x, py, bar_w, ph, color);
                }
                let vp_y = track_y
                    + (scroll_y_s as i64 * track_h as i64 / (self.row_count as i64 * rh_s as i64))
                        .max(0) as i32;
                let vp_h = (view_h_s as i64 * track_h as i64 / content_h_s as i64).max(4) as u32;
                crate::draw::fill_rect(&clipped, bar_x, vp_y, bar_w, vp_h, 0x30FFFFFF);
            }

            let thumb_h = ((view_h_s as u64 * track_h as u64) / content_h_s as u64)
                .max(MIN_THUMB as u64) as i32;
            let max_scroll_s = (content_h_s as i32 - view_h_s as i32).max(0);
            let scroll_frac = if max_scroll_s > 0 {
                (scroll_y_s as i64 * (track_h - thumb_h) as i64 / max_scroll_s as i64) as i32
            } else {
                0
            };
            let thumb_y = track_y + scroll_frac.max(0).min(track_h - thumb_h);
            let across = crate::theme::scale(THUMB_W);
            let inset = crate::theme::scale_i32(THUMB_INSET);
            if b.hovered || self.dragging_scrollbar {
                crate::draw::fill_rounded_rect(
                    &clipped,
                    bar_x + inset,
                    thumb_y,
                    across,
                    thumb_h as u32,
                    across / 2,
                    tc.scrollbar,
                );
            }
        }

        // ── Horizontal scrollbar ──
        let content_w_s = crate::theme::scale(self.total_content_width());
        let view_w_s = data_view_w;
        if content_w_s > view_w_s && view_w_s > 4 {
            let bar_y =
                y + hdr_h as i32 + data_view_h as i32 + crate::theme::scale_i32(SCROLLBAR_PAD);
            let track_x = x + crate::theme::scale_i32(SCROLLBAR_PAD);
            let track_w = (view_w_s as i32 - crate::theme::scale_i32(SCROLLBAR_PAD * 2)).max(1);

            let thumb_w = ((view_w_s as u64 * track_w as u64) / content_w_s as u64)
                .max(MIN_THUMB as u64) as i32;
            let max_scroll_s = (content_w_s as i32 - view_w_s as i32).max(0);
            let scroll_frac = if max_scroll_s > 0 {
                (scroll_x_s as i64 * (track_w - thumb_w) as i64 / max_scroll_s as i64) as i32
            } else {
                0
            };
            let thumb_x = track_x + scroll_frac.max(0).min(track_w - thumb_w);
            let across = crate::theme::scale(THUMB_W);
            let inset = crate::theme::scale_i32(THUMB_INSET);
            if b.hovered || self.dragging_h_scrollbar {
                crate::draw::fill_rounded_rect(
                    &clipped,
                    thumb_x,
                    bar_y + inset,
                    thumb_w as u32,
                    across,
                    across / 2,
                    tc.scrollbar,
                );
            }
        }

        // ── Connector lines (drawn over a column) ──
        if !self.connector_lines.is_empty() && self.connector_column < col_count {
            let logical_col = self.display_order[self.connector_column];
            let col_w = crate::theme::scale(self.columns[logical_col].width);
            let mut conn_col_x = x - scroll_x_s;
            for dc in 0..self.connector_column {
                let lc = self.display_order[dc];
                conn_col_x += crate::theme::scale(self.columns[lc].width) as i32;
            }
            let conn_clip = data_clip.with_clip(conn_col_x, y + hdr_h as i32, col_w, view_h_s);
            let base_y = y + hdr_h as i32 - scroll_y_s;
            let conn_pad = crate::theme::scale_i32(2);

            for cl in &self.connector_lines {
                let y0 = base_y + cl.start_row as i32 * rh_s;
                let y1 = base_y + cl.end_row as i32 * rh_s + rh_s;
                if cl.filled {
                    let fy = y0.max(y + hdr_h as i32);
                    let fy1 = y1.min(y + h as i32);
                    if fy1 > fy {
                        let fill_color = (cl.color & 0x00FFFFFF) | 0x20000000;
                        crate::draw::fill_rect(
                            &conn_clip,
                            conn_col_x,
                            fy,
                            col_w,
                            (fy1 - fy) as u32,
                            fill_color,
                        );
                    }
                }
                let lx0 = conn_col_x + conn_pad;
                let lx1 = conn_col_x + col_w as i32 - conn_pad;
                let line_w = (lx1 - lx0).max(0) as u32;
                crate::draw::fill_rect(&conn_clip, lx0, y0, line_w, 1, cl.color);
                crate::draw::fill_rect(&conn_clip, lx0, y1 - 1, line_w, 1, cl.color);
                crate::draw::fill_rect(&conn_clip, lx0, y0, 1, (y1 - y0) as u32, cl.color);
                crate::draw::fill_rect(&conn_clip, lx1, y0, 1, (y1 - y0) as u32, cl.color);
            }
        }
    }

    fn is_interactive(&self) -> bool {
        true
    }

    fn cursor_at(&self, lx: i32, ly: i32) -> u32 {
        if ly >= 0 && ly < self.header_height as i32 && self.column_edge_at_x(lx).is_some() {
            1 // ResizeEW
        } else {
            0
        }
    }

    fn handle_mouse_down(&mut self, lx: i32, ly: i32, button: u32) -> EventResponse {
        self.ended_edit = false;
        self.collapse_on_click = false;
        if let Some(hit_y) = self.scrollbar_hit_y() {
            if ly >= hit_y {
                if let Some((track_w, thumb_w, max_scroll)) = self.h_scrollbar_metrics() {
                    let tx = self.h_scrollbar_thumb_x(track_w, thumb_w, max_scroll);
                    if lx >= tx && lx < tx + thumb_w {
                        self.dragging_h_scrollbar = true;
                        self.scrollbar_drag_anchor = lx - tx;
                    } else {
                        self.dragging_h_scrollbar = true;
                        self.scrollbar_drag_anchor = thumb_w / 2;
                        let new_left = lx - thumb_w / 2 - SCROLLBAR_PAD;
                        self.set_scroll_x_from_thumb(new_left, track_w, thumb_w, max_scroll);
                    }
                    self.base.mark_dirty();
                    return EventResponse::CONSUMED;
                }
            }
        }

        // Check scrollbar area (hit_test already routed scrollbar clicks to us)
        if let Some(hit_x) = self.scrollbar_hit_x() {
            if lx >= hit_x {
                if let Some((track_h, thumb_h, max_scroll)) = self.scrollbar_metrics() {
                    // ly is relative to the DataGrid top; scrollbar starts below header
                    let sb_local_y = ly - self.header_height as i32;
                    let ty = self.scrollbar_thumb_y(track_h, thumb_h, max_scroll);
                    if sb_local_y >= ty && sb_local_y < ty + thumb_h {
                        // Click on thumb — start drag
                        self.dragging_scrollbar = true;
                        self.scrollbar_drag_anchor = sb_local_y - ty;
                    } else {
                        // Click on track — jump so thumb centres on click, then drag
                        self.dragging_scrollbar = true;
                        self.scrollbar_drag_anchor = thumb_h / 2;
                        let new_top = sb_local_y - thumb_h / 2 - SCROLLBAR_PAD;
                        self.set_scroll_from_thumb(new_top, track_h, thumb_h, max_scroll);
                    }
                    self.base.mark_dirty();
                    return EventResponse::CONSUMED;
                }
            }
        }

        if ly < self.header_height as i32 {
            // Check resize handle first (4px near column edge)
            if let Some((col_idx, _edge_x)) = self.column_edge_at_x(lx) {
                let logical = self.display_order[col_idx];
                self.drag_mode = DragMode::Resizing {
                    col_index: col_idx,
                    drag_start_x: lx,
                    original_width: self.columns[logical].width,
                };
                return EventResponse::CONSUMED;
            }
            // Start potential reorder
            if let Some(col_idx) = self.column_at_x(lx) {
                self.drag_mode = DragMode::Reordering {
                    col_index: col_idx,
                    drag_start_x: lx,
                    current_x: lx,
                };
                return EventResponse::CONSUMED;
            }
        }

        if button & 0x01 != 0 {
            if let Some(row) = self.disclosure_at(lx, ly) {
                self.toggled = Some(row);
                return EventResponse::CHANGED;
            }
        }

        // A click elsewhere keeps what was typed.
        if button & 0x01 != 0 && self.editing_row.is_some() {
            let row = self.row_at_y(ly).map(|vis_row| self.data_row(vis_row));
            let col = self.column_at_x(lx).map(|c| self.display_order[c]);
            if row == self.editing_row && col == self.editing_col {
                self.edit_all = false;
                self.base.mark_dirty();
                return EventResponse::CONSUMED;
            }
            // Nothing typed, nothing to report. Enter reports in any case.
            let changed = match (self.editing_row, self.editing_col) {
                (Some(row), Some(col)) => self.get_cell(row, col) != self.edit_buffer.as_slice(),
                _ => false,
            };
            self.commit_edit();
            self.ended_edit = true;
            return if changed { EventResponse::SUBMIT } else { EventResponse::CONSUMED };
        }

        // Right-click on a row: select it so context menu targets the right entry
        if button & 0x02 != 0 {
            if let Some(vis_row) = self.row_at_y(ly) {
                self.last_click_col = self.column_at_x(lx).map_or(-1, |column| column as i32);
                let data_row = self.data_row(vis_row);
                if !self.is_row_selected(data_row) {
                    self.clear_selection();
                    self.set_row_selected(data_row, true);
                    self.anchor_row = Some(data_row);
                }
                // Context actions use the clicked row even within a multi-selection.
                self.base.state = data_row as u32;
                self.base.mark_dirty();
                return EventResponse::CHANGED;
            }
        }

        // A drag on an unselected row needs the new selection immediately.
        if button & 0x01 != 0 {
            if let Some(vis_row) = self.row_at_y(ly) {
                let data_row = self.data_row(vis_row);
                let mods = crate::state().last_modifiers;
                let changed = self.apply_row_selection(data_row, mods);
                self.base.mark_dirty();
                return if changed {
                    EventResponse::CHANGED
                } else {
                    EventResponse::CONSUMED
                };
            }
        }

        // Below the rows: nothing is chosen, neither for keys nor for the menu.
        let extends = button & 0x02 == 0 && crate::state().last_modifiers != 0;
        if self.selection_mode == SelectionMode::Multi && !extends
            && ly >= self.header_height as i32 && self.row_at_y(ly).is_none()
            && self.selected_rows.iter().any(|bits| *bits != 0)
        {
            self.select_from_program(u32::MAX);
            self.base.mark_dirty();
            return EventResponse::CHANGED;
        }

        EventResponse::CONSUMED
    }

    fn handle_mouse_move(&mut self, lx: i32, ly: i32) -> EventResponse {
        if self.dragging_h_scrollbar {
            if let Some((track_w, thumb_w, max_scroll)) = self.h_scrollbar_metrics() {
                let new_left = lx - self.scrollbar_drag_anchor - SCROLLBAR_PAD;
                self.set_scroll_x_from_thumb(new_left, track_w, thumb_w, max_scroll);
                self.base.mark_dirty();
                return EventResponse::CHANGED;
            }
        }
        if self.dragging_scrollbar {
            if let Some((track_h, thumb_h, max_scroll)) = self.scrollbar_metrics() {
                let sb_local_y = ly - self.header_height as i32;
                let new_top = sb_local_y - self.scrollbar_drag_anchor - SCROLLBAR_PAD;
                self.set_scroll_from_thumb(new_top, track_h, thumb_h, max_scroll);
                self.base.mark_dirty();
                return EventResponse::CHANGED;
            }
        }
        match self.drag_mode {
            DragMode::Resizing {
                col_index,
                drag_start_x,
                original_width,
            } => {
                let delta = lx - drag_start_x;
                let logical_col = self.display_order[col_index];
                let min_w = self.columns[logical_col].min_width.max(30);
                let new_width = (original_width as i32 + delta).max(min_w as i32) as u32;
                self.columns[logical_col].width = new_width;
                // From now on the user decides.
                self.columns[logical_col].fill = None;
                self.base.mark_dirty();
                EventResponse::CHANGED
            }
            DragMode::Reordering {
                drag_start_x,
                ref mut current_x,
                ..
            } => {
                if (lx - drag_start_x).abs() > 5 {
                    *current_x = lx;
                    self.base.mark_dirty();
                }
                EventResponse::CONSUMED
            }
            DragMode::None => {
                if ly >= self.header_height as i32 {
                    let new_hover = self.row_at_y(ly);
                    if new_hover != self.hovered_row {
                        self.hovered_row = new_hover;
                        self.base.mark_dirty();
                    }
                } else if self.hovered_row.is_some() {
                    self.hovered_row = None;
                    self.base.mark_dirty();
                }
                EventResponse::IGNORED
            }
        }
    }

    fn handle_mouse_up(&mut self, _lx: i32, _ly: i32, _button: u32) -> EventResponse {
        if self.dragging_h_scrollbar {
            self.dragging_h_scrollbar = false;
            return EventResponse::CONSUMED;
        }
        if self.dragging_scrollbar {
            self.dragging_scrollbar = false;
            return EventResponse::CONSUMED;
        }
        let mode = core::mem::replace(&mut self.drag_mode, DragMode::None);
        match mode {
            DragMode::Reordering {
                col_index,
                drag_start_x,
                current_x,
            } => {
                if (current_x - drag_start_x).abs() > 5 {
                    if let Some(target_col) = self.column_at_x(current_x) {
                        if target_col != col_index {
                            let val = self.display_order.remove(col_index);
                            self.display_order.insert(target_col, val);
                        }
                    }
                }
                self.base.mark_dirty();
                EventResponse::CHANGED
            }
            DragMode::Resizing { .. } => {
                self.base.mark_dirty();
                EventResponse::CHANGED
            }
            DragMode::None => EventResponse::CONSUMED,
        }
    }

    fn handle_click(&mut self, lx: i32, ly: i32, _button: u32) -> EventResponse {
        if ly < self.header_height as i32 {
            // Header click -> sort toggle (only if not dragging)
            if let Some(disp_col) = self.column_at_x(lx) {
                if self.sort_column == Some(disp_col) {
                    self.sort_direction = match self.sort_direction {
                        SortDirection::Ascending => SortDirection::Descending,
                        SortDirection::Descending if self.manual_sort => SortDirection::Ascending,
                        SortDirection::Descending => SortDirection::None,
                        SortDirection::None => SortDirection::Ascending,
                    };
                } else {
                    self.sort_column = Some(disp_col);
                    self.sort_direction = SortDirection::Ascending;
                }
                self.rebuild_sort();
                self.base.mark_dirty();
            }
            EventResponse::CHANGED
        } else {
            // Track clicked column
            self.last_click_col = self.column_at_x(lx).map(|c| c as i32).unwrap_or(-1);
            // The program first has to learn of the text that this click has ended.
            // Both changes would be made before it hears of the first one.
            if core::mem::take(&mut self.ended_edit) {
                return EventResponse::CONSUMED;
            }
            let collapse = core::mem::take(&mut self.collapse_on_click)
                && self.is_row_selected(self.base.state as usize);
            if collapse {
                self.select_only(self.base.state as usize);
            }
            if let Some((row, column)) = self.check_box_at(lx, ly) {
                self.toggle_bool_cell(row, column);
                return EventResponse { fire_change: collapse, ..EventResponse::SUBMIT };
            }
            if collapse { EventResponse::CHANGED } else { EventResponse::CONSUMED }
        }
    }

    fn handle_scroll(&mut self, delta: i32) -> EventResponse {
        let mods = crate::state().last_modifiers;
        if mods & 1 != 0 {
            let max_scroll_x =
                (self.total_content_width() as i32 - self.data_viewport_width() as i32).max(0);
            let prev = self.scroll_x;
            self.scroll_x = (self.scroll_x - delta * 40).max(0).min(max_scroll_x);
            if self.scroll_x != prev {
                self.base.mark_dirty();
            }
            return EventResponse::CONSUMED;
        }
        let content_h = self.row_count as i32 * self.row_height as i32;
        let viewport_h = self.data_viewport_height() as i32;
        let max_scroll = (content_h - viewport_h).max(0);
        let prev = self.scroll_y;
        if max_scroll == 0 && prev == 0 {
            // Leave the wheel to a view around this one.
            return EventResponse::IGNORED;
        }
        self.scroll_y = (self.scroll_y - delta * 20).max(0).min(max_scroll);
        if self.scroll_y != prev {
            self.base.mark_dirty();
        }
        EventResponse::CONSUMED
    }

    fn handle_mouse_leave(&mut self) {
        if self.hovered_row.is_some() {
            self.hovered_row = None;
            self.base.mark_dirty();
        }
    }

    fn handle_key_down(&mut self, keycode: u32, _char_code: u32, _modifiers: u32) -> EventResponse {
        use crate::control::*;
        if self.editing_row.is_some() {
            match keycode {
                KEY_ENTER | KEY_TAB => {
                    if self.commit_edit() {
                        return EventResponse::SUBMIT;
                    }
                    return EventResponse::CONSUMED;
                }
                KEY_ESCAPE => {
                    self.cancel_edit();
                    self.base.mark_dirty();
                    return EventResponse::CONSUMED;
                }
                KEY_BACKSPACE => {
                    if self.drop_edit_selection() {
                        return EventResponse::CHANGED;
                    }
                    if self.edit_cursor > 0 {
                        let start = previous_char(&self.edit_buffer, self.edit_cursor);
                        self.edit_buffer.drain(start..self.edit_cursor);
                        self.edit_cursor = start;
                        self.base.mark_dirty();
                        return EventResponse::CHANGED;
                    }
                    return EventResponse::CONSUMED;
                }
                KEY_DELETE => {
                    if self.drop_edit_selection() {
                        return EventResponse::CHANGED;
                    }
                    if self.edit_cursor < self.edit_buffer.len() {
                        let end = next_char(&self.edit_buffer, self.edit_cursor);
                        self.edit_buffer.drain(self.edit_cursor..end);
                        self.base.mark_dirty();
                        return EventResponse::CHANGED;
                    }
                    return EventResponse::CONSUMED;
                }
                KEY_LEFT => {
                    if core::mem::take(&mut self.edit_all) {
                        self.edit_cursor = 0;
                        self.base.mark_dirty();
                    } else if self.edit_cursor > 0 {
                        self.edit_cursor = previous_char(&self.edit_buffer, self.edit_cursor);
                        self.base.mark_dirty();
                    }
                    return EventResponse::CONSUMED;
                }
                KEY_RIGHT => {
                    if core::mem::take(&mut self.edit_all) {
                        self.edit_cursor = self.edit_buffer.len();
                        self.base.mark_dirty();
                    } else if self.edit_cursor < self.edit_buffer.len() {
                        self.edit_cursor = next_char(&self.edit_buffer, self.edit_cursor);
                        self.base.mark_dirty();
                    }
                    return EventResponse::CONSUMED;
                }
                KEY_HOME => {
                    self.edit_all = false;
                    self.edit_cursor = 0;
                    self.base.mark_dirty();
                    return EventResponse::CONSUMED;
                }
                KEY_END => {
                    self.edit_all = false;
                    self.edit_cursor = self.edit_buffer.len();
                    self.base.mark_dirty();
                    return EventResponse::CONSUMED;
                }
                _ => {}
            }
            let ctrl = _modifiers & MOD_CTRL != 0;
            let key = char::from_u32(_char_code).map_or('\0', |c| c.to_ascii_lowercase());
            match key {
                'a' if ctrl => {
                    self.edit_all = !self.edit_buffer.is_empty();
                    self.base.mark_dirty();
                }
                'c' | 'x' if ctrl && self.edit_all => {
                    crate::compositor::clipboard_set(&self.edit_buffer);
                    if key == 'x' {
                        self.drop_edit_selection();
                        return EventResponse::CHANGED;
                    }
                }
                'v' if ctrl => {
                    if let Some(bytes) = crate::compositor::clipboard_get() {
                        self.insert_edit_text(core::str::from_utf8(&bytes).unwrap_or(""));
                        return EventResponse::CHANGED;
                    }
                }
                _ => {}
            }
            if let Some(ch) = char::from_u32(_char_code).filter(|c| !ctrl && !c.is_control()) {
                self.insert_edit_text(ch.encode_utf8(&mut [0; 4]));
                return EventResponse::CHANGED;
            }
            return EventResponse::CONSUMED;
        }
        match keycode {
            KEY_LEFT | KEY_RIGHT if !self.disclosure.is_empty() => {
                let wanted = if keycode == KEY_LEFT { 2 } else { 1 };
                match self.selected_row() {
                    Some(row) if self.disclosure.get(row) == Some(&wanted) => {
                        self.toggled = Some(row);
                        EventResponse::CHANGED
                    }
                    _ => EventResponse::CONSUMED,
                }
            }
            KEY_ENTER => {
                if self.selected_row().is_some() {
                    let display_col = if self.last_click_col >= 0 {
                        self.last_click_col as usize
                    } else {
                        0
                    };
                    if let Some(row) = self.selected_row() {
                        if self.start_edit(row, display_col) {
                            return if self.typed_editor_active(row, display_col) {
                                EventResponse::SUBMIT
                            } else {
                                EventResponse::CONSUMED
                            };
                        }
                    }
                    return EventResponse::SUBMIT;
                }
                EventResponse::IGNORED
            }
            KEY_SPACE => {
                if let Some(row) = self.selected_row() {
                    let display_col = if self.last_click_col >= 0 {
                        self.last_click_col as usize
                    } else {
                        0
                    };
                    if display_col < self.display_order.len() {
                        let logical_col = self.display_order[display_col];
                        if logical_col == 1 && self.row_editor_kind(row) == 2 {
                            self.toggle_bool_cell(row, logical_col);
                            return EventResponse::SUBMIT;
                        }
                    }
                }
                EventResponse::IGNORED
            }
            KEY_UP => {
                if self.row_count == 0 {
                    return EventResponse::CONSUMED;
                }
                let vis = self.selected_visual_row().unwrap_or(0);
                let new_vis = if vis > 0 { vis - 1 } else { 0 };
                self.select_visual_row(new_vis, _modifiers);
                EventResponse::CHANGED
            }
            KEY_DOWN => {
                if self.row_count == 0 {
                    return EventResponse::CONSUMED;
                }
                let vis = self.selected_visual_row().unwrap_or(0);
                let new_vis = if vis + 1 < self.row_count {
                    vis + 1
                } else {
                    self.row_count - 1
                };
                self.select_visual_row(new_vis, _modifiers);
                EventResponse::CHANGED
            }
            KEY_PAGE_UP | KEY_PAGE_DOWN => {
                if self.row_count == 0 {
                    return EventResponse::CONSUMED;
                }
                let body = self.base.h.saturating_sub(self.header_height);
                let page = (body / self.row_height.max(1)).saturating_sub(1).max(1) as usize;
                let vis = self.selected_visual_row().unwrap_or(0);
                self.select_visual_row(if keycode == KEY_PAGE_UP {
                    vis.saturating_sub(page)
                } else {
                    (vis + page).min(self.row_count - 1)
                }, _modifiers);
                EventResponse::CHANGED
            }
            KEY_HOME => {
                if self.row_count == 0 {
                    return EventResponse::CONSUMED;
                }
                self.select_visual_row(0, _modifiers);
                EventResponse::CHANGED
            }
            KEY_END => {
                if self.row_count == 0 {
                    return EventResponse::CONSUMED;
                }
                self.select_visual_row(self.row_count - 1, _modifiers);
                EventResponse::CHANGED
            }
            _ if self.selection_mode == SelectionMode::Multi
                && _modifiers & MOD_CTRL != 0
                && matches!(_char_code, 0x41 | 0x61) =>
            {
                (0..self.row_count).for_each(|row| self.set_row_selected(row, true));
                self.base.mark_dirty();
                EventResponse::CHANGED
            }
            _ => EventResponse::IGNORED,
        }
    }

    fn handle_double_click(&mut self, lx: i32, ly: i32, _button: u32) -> EventResponse {
        // The click before it has switched the check box already.
        if self.check_box_at(lx, ly).is_some() {
            return EventResponse::CONSUMED;
        }
        // Double-click on a data row → SUBMIT
        if ly >= self.header_height as i32 && self.disclosure_at(lx, ly).is_none() {
            if let (Some(vis_row), Some(display_col)) = (self.row_at_y(ly), self.column_at_x(lx)) {
                let data_row = self.data_row(vis_row);
                if self.start_edit(data_row, display_col) {
                    let logical_col = self.display_order[display_col];
                    return if self.typed_editor_active(data_row, logical_col) {
                        EventResponse::SUBMIT
                    } else {
                        EventResponse::CONSUMED
                    };
                }
            }
            if self.selected_row().is_some() {
                return EventResponse::SUBMIT;
            }
        }
        EventResponse::CONSUMED
    }

    fn has_caret(&self) -> bool {
        self.is_editing()
    }

    fn accepts_focus(&self) -> bool {
        true
    }
}

// ── Helpers ────────────────────────────────────────────────────────

fn draw_sort_arrow_up(s: &crate::draw::Surface, x: i32, y: i32, color: u32) {
    crate::draw::fill_rect(s, x + 2, y - 3, 1, 1, color);
    crate::draw::fill_rect(s, x + 1, y - 2, 3, 1, color);
    crate::draw::fill_rect(s, x, y - 1, 5, 1, color);
}

fn draw_sort_arrow_down(s: &crate::draw::Surface, x: i32, y: i32, color: u32) {
    crate::draw::fill_rect(s, x, y - 3, 5, 1, color);
    crate::draw::fill_rect(s, x + 1, y - 2, 3, 1, color);
    crate::draw::fill_rect(s, x + 2, y - 1, 1, 1, color);
}

fn draw_cell_editor_decorator(
    surface: &crate::draw::Surface,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    kind: u8,
    text: &[u8],
    tc: &'static crate::theme::ThemeColors,
) -> i32 {
    match kind {
        2 => {
            let size = crate::theme::scale(CHECK_BOX).min(h);
            let on = ascii_eq_ignore_case(text, b"true") || text == b"1";
            let left = x + crate::theme::scale_i32(8);
            super::chrome::draw_mark(surface, left, y + (h - size) as i32 / 2, size, if on { 255 } else { 0 }, false, (false, false, false));
            0
        }
        3 => {
            let color = parse_argb_color(text).unwrap_or(tc.control_bg);
            let size = crate::theme::scale_i32(14);
            let sx = x + w as i32 - crate::theme::scale_i32(24);
            let sy = y + (h as i32 - size) / 2;
            crate::draw::fill_rect(surface, sx, sy, size as u32, size as u32, color);
            crate::draw::draw_border(surface, sx, sy, size as u32, size as u32, tc.separator);
            24
        }
        4 => {
            let cx = x + w as i32 - crate::theme::scale_i32(15);
            let cy = y + h as i32 / 2;
            draw_sort_arrow_down(surface, cx, cy, tc.text_secondary);
            18
        }
        _ => 0,
    }
}

fn parse_argb_color(bytes: &[u8]) -> Option<u32> {
    if bytes.len() != 9 || bytes[0] != b'#' {
        return None;
    }
    let mut value = 0u32;
    for &byte in &bytes[1..] {
        let digit = match byte {
            b'0'..=b'9' => byte - b'0',
            b'a'..=b'f' => byte - b'a' + 10,
            b'A'..=b'F' => byte - b'A' + 10,
            _ => return None,
        };
        value = (value << 4) | digit as u32;
    }
    Some(value)
}

fn ascii_eq_ignore_case(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b.iter())
            .all(|(&l, &r)| l.to_ascii_lowercase() == r.to_ascii_lowercase())
}

fn is_argb_editor_char(char_code: u32) -> bool {
    char_code == b'#' as u32
        || (b'0' as u32..=b'9' as u32).contains(&char_code)
        || (b'a' as u32..=b'f' as u32).contains(&char_code)
        || (b'A' as u32..=b'F' as u32).contains(&char_code)
}

fn parse_u32(s: &[u8]) -> Option<u32> {
    let mut val = 0u32;
    if s.is_empty() {
        return None;
    }
    for &b in s {
        if b < b'0' || b > b'9' {
            return None;
        }
        val = val * 10 + (b - b'0') as u32;
    }
    Some(val)
}
