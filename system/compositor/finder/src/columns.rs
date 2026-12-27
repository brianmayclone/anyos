//! Widths of the columns in the list, so that name, kind and size are all
//! visible in a narrow window as well.

use libanyui_client as ui;

/// Room kept free for the scroll bar
const EDGE: u32 = 12;
/// Below this width of the list, kind and size get less room.
const NARROW: u32 = 520;

/// Widths of name, kind and size in a list of this width
pub fn widths(list: u32) -> [u32; 3] {
    let (kind, size) = if list < NARROW { (92, 92) } else { (150, 118) };
    [list.saturating_sub(kind + size + EDGE).max(130), kind, size]
}

pub fn fit(grid: &ui::DataGrid, list: u32) {
    for (column, width) in widths(list).into_iter().enumerate() {
        grid.set_column_width(column as u32, width);
    }
}
