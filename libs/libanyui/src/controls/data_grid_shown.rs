//! Tells the program when other rows became visible, so that it only has to
//! fill in those of a very long list.
use super::DataGrid;

impl DataGrid {
    /// Whether the visible rows can differ from those at the last call: the
    /// user or the program scrolled, or the height or number of rows changed.
    pub(crate) fn shows_other_rows(&mut self) -> bool {
        let now = (self.scroll_y, self.data_viewport_height() / self.row_height.max(1), self.row_count);
        core::mem::replace(&mut self.told, now) != now
    }
}
