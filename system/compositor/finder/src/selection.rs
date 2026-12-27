//! The selected files by name. Rows move when a file is renamed, deleted or
//! copied, and the selection must not pass on to a different file.

use anyos_std::{String, Vec};

use super::{app, get_selected_indices, icon_set_selected, VIEW_ICONS};

/// Names of the selected files
pub fn names() -> Vec<String> {
    let s = app();
    get_selected_indices()
        .into_iter()
        .filter_map(|row| s.entries.get(row).map(|entry| String::from(entry.name_str())))
        .collect()
}

/// Selects the files of these names and nothing else.
pub fn select(names: &[String]) {
    let s = app();
    s.grid.set_selected_row(u32::MAX);
    let rows = s.entries.iter().enumerate()
        .filter(|(_, entry)| names.iter().any(|name| name == entry.name_str()))
        .map(|(row, _)| row);
    for (n, row) in rows.enumerate() {
        if s.view_mode == VIEW_ICONS {
            icon_set_selected(row, true);
            s.icon_anchor = row;
        } else if n == 0 {
            // Scrolls the row into view as well
            s.grid.set_selected_row(row as u32);
        } else {
            s.grid.set_row_selected(row as u32, true);
        }
    }
}
