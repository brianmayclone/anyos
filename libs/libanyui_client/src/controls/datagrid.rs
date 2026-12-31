use crate::events::SelectionChangedEvent;
use crate::{events, lib, Control, Widget, KIND_DATA_GRID};
use alloc::vec::Vec;

leaf_control!(DataGrid, KIND_DATA_GRID);

/// Column alignment constants.
pub const ALIGN_LEFT: u8 = 0;
pub const ALIGN_CENTER: u8 = 1;
pub const ALIGN_RIGHT: u8 = 2;

/// Selection mode constants.
pub const SELECTION_SINGLE: u32 = 0;
pub const SELECTION_MULTI: u32 = 1;

/// Sort direction constants.
pub const SORT_NONE: u32 = 0;
pub const SORT_ASCENDING: u32 = 1;
pub const SORT_DESCENDING: u32 = 2;

/// Sort type constants.
pub const SORT_STRING: u8 = 0;
pub const SORT_NUMERIC: u8 = 1;

/// Builder for column definitions.
pub struct ColumnDef {
    header: Vec<u8>,
    width: u32,
    align: u8,
    sort_type: u8,
    fill: bool,
}

impl ColumnDef {
    pub fn new(header: &str) -> Self {
        Self {
            header: header.as_bytes().to_vec(),
            width: 100,
            align: ALIGN_LEFT,
            sort_type: SORT_STRING,
            fill: false,
        }
    }

    pub fn width(mut self, w: u32) -> Self {
        self.width = w;
        self
    }

    /// The column takes the room that the others leave, at least its width.
    /// For one column of a grid, until the user changes its width.
    pub fn fill(mut self) -> Self {
        self.fill = true;
        self
    }

    pub fn align(mut self, a: u8) -> Self {
        self.align = a;
        self
    }

    /// Set numeric sort mode for this column. When sorted, values are
    /// compared as numbers instead of lexicographically.
    pub fn numeric(mut self) -> Self {
        self.sort_type = SORT_NUMERIC;
        self
    }
}

impl DataGrid {
    /// Create a new empty DataGrid with the given display size.
    pub fn new(w: u32, h: u32) -> Self {
        let id = (lib().create_control)(KIND_DATA_GRID, core::ptr::null(), 0);
        (lib().set_size)(id, w, h);
        Self {
            ctrl: Control { id },
        }
    }

    /// Wrap an existing control ID as a DataGrid.
    pub fn from_id(id: u32) -> Self {
        Self {
            ctrl: Control { id },
        }
    }

    /// Define columns from a slice of ColumnDef builders.
    pub fn set_columns(&self, cols: &[ColumnDef]) {
        let mut buf = Vec::new();
        for (i, col) in cols.iter().enumerate() {
            if i > 0 {
                buf.push(0x1E);
            } // record separator
            buf.extend_from_slice(&col.header);
            buf.push(0x1F); // unit separator
            write_u32_ascii(&mut buf, col.width);
            buf.push(0x1F);
            buf.push(b'0' + col.align);
            buf.push(0x1F);
            buf.push(b'0' + col.sort_type);
            if col.fill {
                buf.extend_from_slice(b"\x1F1");
            }
        }
        (lib().datagrid_set_columns)(self.ctrl.id, buf.as_ptr(), buf.len() as u32);
    }

    /// Define columns in the encoded form that `set_columns` creates: header,
    /// width, alignment and sort type separated by 0x1F, columns by 0x1E.
    pub fn set_columns_raw(&self, data: &[u8]) {
        (lib().datagrid_set_columns)(self.ctrl.id, data.as_ptr(), data.len() as u32);
    }

    /// Get the number of columns.
    pub fn column_count(&self) -> u32 {
        (lib().datagrid_get_column_count)(self.ctrl.id)
    }

    /// Set the width of a specific column.
    pub fn set_column_width(&self, col_index: u32, width: u32) {
        (lib().datagrid_set_column_width)(self.ctrl.id, col_index, width);
    }

    /// Current width of the column with logical index `col_index`.
    pub fn column_width(&self, col_index: u32) -> u32 {
        (lib().datagrid_get_column_width)(self.ctrl.id, col_index)
    }

    /// Logical column index shown at display position `pos` (after the user
    /// dragged headers around); -1 if `pos` is out of range.
    pub fn display_column(&self, pos: u32) -> i32 {
        (lib().datagrid_get_display_column)(self.ctrl.id, pos)
    }

    /// Set the sort comparison type for a column.
    /// Use SORT_STRING (0) for lexicographic or SORT_NUMERIC (1) for numeric.
    pub fn set_column_sort_type(&self, col_index: u32, sort_type: u32) {
        (lib().datagrid_set_column_sort_type)(self.ctrl.id, col_index, sort_type);
    }

    /// Set all cell data at once. Each inner Vec is a row of cell strings.
    pub fn set_data(&self, rows: &[Vec<&str>]) {
        let mut buf = Vec::new();
        for (ri, row) in rows.iter().enumerate() {
            if ri > 0 {
                buf.push(0x1E);
            }
            for (ci, cell) in row.iter().enumerate() {
                if ci > 0 {
                    buf.push(0x1F);
                }
                buf.extend_from_slice(cell.as_bytes());
            }
        }
        (lib().datagrid_set_data)(self.ctrl.id, buf.as_ptr(), buf.len() as u32);
    }

    /// Set a single cell's text.
    pub fn set_cell(&self, row: u32, col: u32, text: &str) {
        (lib().datagrid_set_cell)(self.ctrl.id, row, col, text.as_ptr(), text.len() as u32);
    }

    /// Get a cell's text into a buffer. Returns the number of bytes written.
    pub fn get_cell(&self, row: u32, col: u32, buf: &mut [u8]) -> u32 {
        (lib().datagrid_get_cell)(self.ctrl.id, row, col, buf.as_mut_ptr(), buf.len() as u32)
    }

    /// Set per-cell ARGB text colors. Flat array indexed as row * col_count + col.
    /// Pass 0 for default color.
    pub fn set_cell_colors(&self, colors: &[u32]) {
        (lib().datagrid_set_cell_colors)(self.ctrl.id, colors.as_ptr(), colors.len() as u32);
    }

    /// Set per-cell ARGB background colors. Flat array indexed as row * col_count + col.
    /// Pass 0 for default (no custom background).
    pub fn set_cell_bg_colors(&self, colors: &[u32]) {
        (lib().datagrid_set_cell_bg_colors)(self.ctrl.id, colors.as_ptr(), colors.len() as u32);
    }

    /// Text in the middle of the list while it has no rows, e.g. "No messages".
    pub fn set_empty_text(&self, text: &str) {
        self.ctrl.set_text(text);
    }

    /// Set the number of rows (adding empty rows or truncating).
    pub fn set_row_count(&self, count: u32) {
        (lib().datagrid_set_row_count)(self.ctrl.id, count);
    }

    /// Get the number of rows.
    pub fn row_count(&self) -> u32 {
        (lib().datagrid_get_row_count)(self.ctrl.id)
    }

    /// Set selection mode: SELECTION_SINGLE (0) or SELECTION_MULTI (1).
    pub fn set_selection_mode(&self, mode: u32) {
        (lib().datagrid_set_selection_mode)(self.ctrl.id, mode);
    }

    /// Set which logical columns can be edited in-place. Bit 0 enables column 0,
    /// bit 1 enables column 1, and so on.
    pub fn set_editable_columns(&self, mask: u32) {
        (lib().datagrid_set_editable_columns)(self.ctrl.id, mask);
    }

    /// Whether the user is typing into a cell.
    pub fn is_editing(&self) -> bool {
        (lib().datagrid_is_editing)(self.ctrl.id) != 0
    }

    /// Start editing a cell, also in a column that the user cannot edit by a
    /// double click. The end of it arrives as a submit event.
    pub fn edit_cell(&self, row: u32, col: u32) -> bool {
        (lib().datagrid_edit_cell)(self.ctrl.id, row, col) != 0
    }

    pub fn set_row_editor_kinds(&self, kinds: &str) {
        (lib().datagrid_set_row_editor_kinds)(self.ctrl.id, kinds.as_ptr(), kinds.len() as u32);
    }

    pub fn set_row_editor_options(&self, options: &str) {
        (lib().datagrid_set_row_editor_options)(
            self.ctrl.id,
            options.as_ptr(),
            options.len() as u32,
        );
    }

    /// Get the currently selected row index (single selection).
    /// Returns u32::MAX if nothing is selected.
    pub fn selected_row(&self) -> u32 {
        (lib().datagrid_get_selected_row)(self.ctrl.id)
    }

    /// Set the selected row (single selection mode).
    pub fn set_selected_row(&self, row: u32) {
        (lib().datagrid_set_selected_row)(self.ctrl.id, row);
    }

    /// Check if a row is selected (multi-selection mode).
    pub fn is_row_selected(&self, row: u32) -> bool {
        (lib().datagrid_is_row_selected)(self.ctrl.id, row) != 0
    }

    /// Map each old data row to its new index, or u32::MAX for removal.
    /// Grow the grid before this call and shrink it afterwards. Supply all
    /// old rows. Omitted rows lose their state, new rows start unmarked.
    /// Invalid mappings and older
    /// libraries return false without changing the selection.
    pub fn remap_selection(&self, positions: &[u32]) -> bool {
        let Some(remap) = lib().datagrid_remap_selection else { return false };
        let Ok(count) = u32::try_from(positions.len()) else { return false };
        remap(self.ctrl.id, positions.as_ptr(), count) != 0
    }

    /// Add a row to the selection or take it out; the others stay.
    pub fn set_row_selected(&self, row: u32, on: bool) {
        match lib().datagrid_set_row_selected {
            Some(set) => set(self.ctrl.id, row, on as u32),
            // Older libraries can only select one row.
            None if on => self.set_selected_row(row),
            None => {}
        }
    }

    /// Sort by a column. Direction: SORT_NONE, SORT_ASCENDING, SORT_DESCENDING.
    pub fn sort(&self, column: u32, direction: u32) {
        (lib().datagrid_sort)(self.ctrl.id, column, direction);
    }

    /// Set the row height in pixels (minimum 16).
    pub fn set_row_height(&self, height: u32) {
        (lib().datagrid_set_row_height)(self.ctrl.id, height);
    }

    /// Set the header height in pixels (minimum 16).
    pub fn set_header_height(&self, height: u32) {
        (lib().datagrid_set_header_height)(self.ctrl.id, height);
    }

    /// Register a callback for when the selection changes.
    pub fn on_selection_changed(&self, mut f: impl FnMut(&SelectionChangedEvent) + 'static) {
        let (thunk, ud) = events::register(move |id, _| {
            let index = Control::from_id(id).get_state();
            f(&SelectionChangedEvent { id, index });
        });
        (lib().on_change_fn)(self.ctrl.id, thunk, ud);
    }

    /// Register a callback for submit (Enter key or double-click on a row).
    pub fn on_submit(&self, mut f: impl FnMut(&SelectionChangedEvent) + 'static) {
        let (thunk, ud) = events::register(move |id, _| {
            let index = Control::from_id(id).get_state();
            f(&SelectionChangedEvent { id, index });
        });
        (lib().on_submit_fn)(self.ctrl.id, thunk, ud);
    }

    /// Set per-character text colors for cells.
    /// `char_colors`: flat array of ARGB colors (one per character, 0 = use cell default).
    /// `offsets`: one entry per cell — start index into `char_colors` (u32::MAX = no per-char colors).
    pub fn set_char_colors(&self, char_colors: &[u32], offsets: &[u32]) {
        (lib().datagrid_set_char_colors)(
            self.ctrl.id,
            char_colors.as_ptr(),
            char_colors.len() as u32,
            offsets.as_ptr(),
            offsets.len() as u32,
        );
    }

    /// Set symbols in front of the texts (flat, `row * columns + column`).
    /// Only cells aligned to the left show them.
    pub fn set_cell_marks(&self, marks: &[crate::Mark]) {
        (lib().datagrid_set_cell_marks)(self.ctrl.id, marks.as_ptr() as *const u8, marks.len() as u32);
    }

    /// Set an icon (ARGB pixels) for a specific cell.
    pub fn set_cell_icon(&self, row: u32, col: u32, pixels: &[u32], w: u32, h: u32) {
        (lib().datagrid_set_cell_icon)(self.ctrl.id, row, col, pixels.as_ptr(), w, h);
    }

    /// Set all cell data from a pre-encoded byte buffer.
    /// Rows separated by 0x1E (record separator), columns by 0x1F (unit separator).
    pub fn set_data_raw(&self, data: &[u8]) {
        (lib().datagrid_set_data)(self.ctrl.id, data.as_ptr(), data.len() as u32);
    }

    /// Get the current scroll offset (first visible row).
    pub fn scroll_offset(&self) -> u32 {
        (lib().datagrid_get_scroll_offset)(self.ctrl.id)
    }

    /// Set the scroll offset (first visible row).
    pub fn set_scroll_offset(&self, offset: u32) {
        (lib().datagrid_set_scroll_offset)(self.ctrl.id, offset);
    }

    /// Runs before other rows become visible, also after the size or the number
    /// of rows changed. A program with a very long list then only fills in
    /// these: [`Self::set_row_count`] for all, [`Self::set_cell`] for them.
    pub fn on_rows_shown(&self, mut f: impl FnMut() + 'static) {
        self.ctrl.on_event(crate::EVENT_SCROLL, move |_| f());
    }

    /// Set per-row minimap colors (displayed in the scrollbar track).
    /// One color per row, 0 means no marker.
    pub fn set_minimap_colors(&self, colors: &[u32]) {
        (lib().datagrid_set_minimap)(self.ctrl.id, colors.as_ptr(), colors.len() as u32);
    }

    /// Set per-row left indent in pixels (applied to the indent column).
    /// Shifts icon + text to the right. One value per row (0 = no indent).
    pub fn set_row_indents(&self, indents: &[u16]) {
        (lib().datagrid_set_row_indents)(self.ctrl.id, indents.as_ptr(), indents.len() as u32);
    }

    /// Set which logical column receives the per-row indent (default: 0).
    /// Call this once after creating the grid. E.g., `set_indent_column(1)` for "Process" column.
    pub fn set_indent_column(&self, col: u32) {
        (lib().datagrid_set_indent_column)(self.ctrl.id, col);
    }

    /// Leave sorting to the program: a click on a header only moves the arrow
    /// and reports a change. Read the order with `sort_order`, then set the
    /// rows again.
    pub fn set_manual_sort(&self, on: bool) {
        if let Some(set) = lib().datagrid_set_manual_sort {
            set(self.ctrl.id, on as u32);
        }
    }

    /// Logical column and direction (`SORT_ASCENDING`, `SORT_DESCENDING`).
    pub fn sort_order(&self) -> Option<(u32, u32)> {
        let order = (lib().datagrid_get_sort?)(self.ctrl.id);
        (order >= 0).then_some((order as u32 / 4, order as u32 % 4))
    }

    /// Show rows as a tree, together with `set_row_indents`. One entry per
    /// row: 0 no triangle, 1 closed, 2 open.
    pub fn set_disclosure(&self, rows: &[u8]) {
        if let Some(set) = lib().datagrid_set_disclosure {
            set(self.ctrl.id, rows.as_ptr(), rows.len() as u32);
        }
    }

    /// The row whose triangle was used since the last call. Reported as a
    /// change; the program opens or closes the row by setting its rows again.
    pub fn take_toggled(&self) -> Option<u32> {
        let row = (lib().datagrid_take_toggled?)(self.ctrl.id);
        (row != u32::MAX).then_some(row)
    }

    /// Get the display column index of the last click (-1 if none).
    pub fn click_column(&self) -> i32 {
        (lib().datagrid_get_click_col)(self.ctrl.id)
    }

    /// Set connector lines drawn over a specific column.
    /// Each entry: (start_row, end_row, color, filled).
    pub fn set_connector_lines(&self, lines: &[(u32, u32, u32, u8)]) {
        if lines.is_empty() {
            (lib().datagrid_set_connectors)(self.ctrl.id, core::ptr::null(), 0);
            return;
        }
        // Pack into byte buffer: [start:u32 LE, end:u32 LE, color:u32 LE, filled:u8, pad:3] = 16 bytes
        let mut buf = Vec::new();
        for &(start, end, color, filled) in lines {
            buf.extend_from_slice(&start.to_le_bytes());
            buf.extend_from_slice(&end.to_le_bytes());
            buf.extend_from_slice(&color.to_le_bytes());
            buf.push(filled);
            buf.push(0);
            buf.push(0);
            buf.push(0); // padding
        }
        (lib().datagrid_set_connectors)(self.ctrl.id, buf.as_ptr(), lines.len() as u32);
    }

    /// Set which display column connector lines are drawn in (default: 2).
    pub fn set_connector_column(&self, col: u32) {
        (lib().datagrid_set_connector_column)(self.ctrl.id, col);
    }
}

fn write_u32_ascii(buf: &mut Vec<u8>, val: u32) {
    if val == 0 {
        buf.push(b'0');
        return;
    }
    let start = buf.len();
    let mut v = val;
    while v > 0 {
        buf.push(b'0' + (v % 10) as u8);
        v /= 10;
    }
    buf[start..].reverse();
}
