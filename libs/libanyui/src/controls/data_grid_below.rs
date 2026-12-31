//! Selection by the program and by a click below the last row.
use super::{Control, DataGrid, SelectionMode};

impl DataGrid {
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

    /// A click there chooses nothing, neither for keys nor for the menu.
    /// Tells whether a selection was removed.
    pub(super) fn deselect_below(&mut self, ly: i32, button: u32) -> bool {
        let extends = button & 0x02 == 0 && crate::state().last_modifiers != 0;
        let removes = self.selection_mode == SelectionMode::Multi
            && !extends
            && ly >= self.header_height as i32
            && self.row_at_y(ly).is_none()
            && self.selected_rows.iter().any(|bits| *bits != 0);
        if removes {
            self.select_from_program(u32::MAX);
            self.base.mark_dirty();
        }
        removes
    }
}
