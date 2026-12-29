//! The table with columns, sorting, selection and cells that can be edited.

use crate::{control, controls};
use crate::control::{Control, ControlId, ControlKind};
use crate::state::state;

fn as_data_grid(
    ctrl: &mut alloc::boxed::Box<dyn Control>,
) -> Option<&mut controls::data_grid::DataGrid> {
    control::cast_mut(ctrl, ControlKind::DataGrid)
}

fn as_data_grid_ref(
    ctrl: &alloc::boxed::Box<dyn Control>,
) -> Option<&controls::data_grid::DataGrid> {
    control::cast_ref(ctrl, ControlKind::DataGrid)
}

#[no_mangle]
pub extern "C" fn anyui_datagrid_set_columns(id: ControlId, data: *const u8, len: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid(ctrl) {
            if !data.is_null() && len > 0 {
                let slice = unsafe { core::slice::from_raw_parts(data, len as usize) };
                dg.set_columns_from_data(slice);
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_datagrid_get_column_count(id: ControlId) -> u32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid_ref(ctrl) {
            return dg.column_count() as u32;
        }
    }
    0
}

#[no_mangle]
pub extern "C" fn anyui_datagrid_get_column_width(id: ControlId, col_index: u32) -> u32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid_ref(ctrl) {
            return dg.column_width(col_index as usize);
        }
    }
    0
}

/// Logical column index shown at display position `pos` (-1 if none).
#[no_mangle]
pub extern "C" fn anyui_datagrid_get_display_column(id: ControlId, pos: u32) -> i32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid_ref(ctrl) {
            return dg.display_column(pos as usize);
        }
    }
    -1
}

#[no_mangle]
pub extern "C" fn anyui_datagrid_set_column_width(id: ControlId, col_index: u32, width: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid(ctrl) {
            dg.set_column_width(col_index as usize, width);
        }
    }
}

/// Set the sort comparison type for a column (0 = string, 1 = numeric).
#[no_mangle]
pub extern "C" fn anyui_datagrid_set_column_sort_type(
    id: ControlId,
    col_index: u32,
    sort_type: u32,
) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid(ctrl) {
            dg.set_column_sort_type(
                col_index as usize,
                controls::data_grid::SortType::from_u8(sort_type as u8),
            );
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_datagrid_set_data(id: ControlId, data: *const u8, len: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid(ctrl) {
            if !data.is_null() && len > 0 {
                let slice = unsafe { core::slice::from_raw_parts(data, len as usize) };
                dg.set_data_from_encoded(slice);
            } else {
                // No text means no rows.
                dg.set_row_count(0);
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_datagrid_set_cell(
    id: ControlId,
    row: u32,
    col: u32,
    text: *const u8,
    text_len: u32,
) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid(ctrl) {
            if !text.is_null() && text_len > 0 {
                let slice = unsafe { core::slice::from_raw_parts(text, text_len as usize) };
                dg.set_cell(row as usize, col as usize, slice);
            } else {
                dg.set_cell(row as usize, col as usize, &[]);
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_datagrid_get_cell(
    id: ControlId,
    row: u32,
    col: u32,
    buf: *mut u8,
    max_len: u32,
) -> u32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid_ref(ctrl) {
            let text = dg.get_cell(row as usize, col as usize);
            let copy_len = text.len().min(max_len as usize);
            if !buf.is_null() && copy_len > 0 {
                unsafe {
                    core::ptr::copy_nonoverlapping(text.as_ptr(), buf, copy_len);
                }
            }
            return copy_len as u32;
        }
    }
    0
}

#[no_mangle]
pub extern "C" fn anyui_datagrid_set_cell_colors(id: ControlId, colors: *const u32, count: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid(ctrl) {
            if !colors.is_null() && count > 0 {
                let slice = unsafe { core::slice::from_raw_parts(colors, count as usize) };
                dg.set_cell_colors(slice);
            } else {
                dg.set_cell_colors(&[]);
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_datagrid_set_cell_marks(id: ControlId, marks: *const u8, count: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid(ctrl) {
            if !marks.is_null() && count > 0 {
                dg.set_cell_marks(unsafe { core::slice::from_raw_parts(marks, count as usize) });
            } else {
                dg.set_cell_marks(&[]);
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_datagrid_set_cell_bg_colors(id: ControlId, colors: *const u32, count: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid(ctrl) {
            if !colors.is_null() && count > 0 {
                let slice = unsafe { core::slice::from_raw_parts(colors, count as usize) };
                dg.set_cell_bg_colors(slice);
            } else {
                dg.set_cell_bg_colors(&[]);
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_datagrid_set_row_count(id: ControlId, count: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid(ctrl) {
            dg.set_row_count(count as usize);
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_datagrid_get_row_count(id: ControlId) -> u32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid_ref(ctrl) {
            return dg.row_count as u32;
        }
    }
    0
}

#[no_mangle]
pub extern "C" fn anyui_datagrid_set_selection_mode(id: ControlId, mode: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid(ctrl) {
            dg.set_selection_mode(if mode == 1 {
                controls::data_grid::SelectionMode::Multi
            } else {
                controls::data_grid::SelectionMode::Single
            });
        }
    }
}

/// 1 while the user types into a cell.
#[no_mangle]
pub extern "C" fn anyui_datagrid_is_editing(id: ControlId) -> u32 {
    let control = state().controls.iter_mut().find(|c| c.id() == id);
    control.and_then(as_data_grid).is_some_and(|grid| grid.is_editing()) as u32
}

/// Starts editing one cell. Returns 1 if the cell exists.
#[no_mangle]
pub extern "C" fn anyui_datagrid_edit_cell(id: ControlId, row: u32, col: u32) -> u32 {
    let control = state().controls.iter_mut().find(|c| c.id() == id);
    control.and_then(as_data_grid).is_some_and(|grid| grid.edit_cell(row as usize, col as usize)) as u32
}

#[no_mangle]
pub extern "C" fn anyui_datagrid_set_editable_columns(id: ControlId, mask: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid(ctrl) {
            dg.set_editable_columns(mask);
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_datagrid_set_row_editor_kinds(id: ControlId, data: *const u8, len: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid(ctrl) {
            let slice = if len == 0 || data.is_null() {
                &[]
            } else {
                unsafe { core::slice::from_raw_parts(data, len as usize) }
            };
            dg.set_row_editor_kinds_from_encoded(slice);
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_datagrid_set_row_editor_options(id: ControlId, data: *const u8, len: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid(ctrl) {
            let slice = if len == 0 || data.is_null() {
                &[]
            } else {
                unsafe { core::slice::from_raw_parts(data, len as usize) }
            };
            dg.set_row_editor_options_from_encoded(slice);
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_datagrid_get_selected_row(id: ControlId) -> u32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) {
        if ctrl.kind() == ControlKind::DataGrid {
            return ctrl.base().state;
        }
    }
    u32::MAX
}

#[no_mangle]
pub extern "C" fn anyui_datagrid_set_selected_row(id: ControlId, row: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid(ctrl) {
            dg.select_from_program(row);
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_datagrid_is_row_selected(id: ControlId, row: u32) -> u32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid_ref(ctrl) {
            return dg.is_row_selected(row as usize) as u32;
        }
    }
    0
}

#[no_mangle]
pub extern "C" fn anyui_datagrid_sort(id: ControlId, column: u32, direction: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid(ctrl) {
            let dir = match direction {
                1 => controls::data_grid::SortDirection::Ascending,
                2 => controls::data_grid::SortDirection::Descending,
                _ => controls::data_grid::SortDirection::None,
            };
            dg.sort_by(column as usize, dir);
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_datagrid_set_row_height(id: ControlId, height: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid(ctrl) {
            let h = height.max(16);
            if dg.row_height != h {
                dg.row_height = h;
                dg.base.mark_dirty();
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_datagrid_set_header_height(id: ControlId, height: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid(ctrl) {
            let h = if height == 0 { 0 } else { height.max(16) };
            if dg.header_height != h {
                dg.header_height = h;
                dg.base.mark_dirty();
            }
        }
    }
}

/// Set per-character text colors for grid cells.
/// `char_colors`/`char_colors_len`: flat array of ARGB colors, one per character.
/// `offsets`/`offsets_len`: one u32 per cell — index into char_colors (u32::MAX = none).
#[no_mangle]
pub extern "C" fn anyui_datagrid_set_char_colors(
    id: ControlId,
    char_colors: *const u32,
    char_colors_len: u32,
    offsets: *const u32,
    offsets_len: u32,
) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid(ctrl) {
            let cc = if !char_colors.is_null() && char_colors_len > 0 {
                unsafe { core::slice::from_raw_parts(char_colors, char_colors_len as usize) }
            } else {
                &[]
            };
            let off = if !offsets.is_null() && offsets_len > 0 {
                unsafe { core::slice::from_raw_parts(offsets, offsets_len as usize) }
            } else {
                &[]
            };
            dg.set_char_colors(cc, off);
        }
    }
}

/// Set an icon (ARGB pixels) for a specific cell. The icon is drawn before the text.
#[no_mangle]
pub extern "C" fn anyui_datagrid_set_cell_icon(
    id: ControlId,
    row: u32,
    col: u32,
    pixels: *const u32,
    w: u32,
    h: u32,
) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid(ctrl) {
            let count = w as usize * h as usize;
            if count == 0 {
                dg.set_cell_icon(row as usize, col as usize, &[], 0, 0);
            } else if !pixels.is_null() {
                let slice = unsafe { core::slice::from_raw_parts(pixels, count) };
                dg.set_cell_icon(row as usize, col as usize, slice, w as u16, h as u16);
            }
        }
    }
}

/// Set per-row minimap colors (drawn in scrollbar track).
#[no_mangle]
pub extern "C" fn anyui_datagrid_set_minimap(id: ControlId, colors: *const u32, count: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid(ctrl) {
            if !colors.is_null() && count > 0 {
                let slice = unsafe { core::slice::from_raw_parts(colors, count as usize) };
                dg.set_minimap_colors(slice);
            } else {
                dg.set_minimap_colors(&[]);
            }
        }
    }
}

/// Set per-row left indent in pixels (first column only).
#[no_mangle]
pub extern "C" fn anyui_datagrid_set_row_indents(id: ControlId, indents: *const u16, count: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid(ctrl) {
            if !indents.is_null() && count > 0 {
                let slice = unsafe { core::slice::from_raw_parts(indents, count as usize) };
                dg.set_row_indents(slice);
            } else {
                dg.set_row_indents(&[]);
            }
        }
    }
}

fn with_data_grid<T>(id: ControlId, f: impl FnOnce(&mut controls::data_grid::DataGrid) -> T) -> Option<T> {
    let ctrl = state().controls.iter_mut().find(|c| c.id() == id)?;
    as_data_grid(ctrl).map(f)
}

/// Leave sorting to the program: a click on a header only moves the arrow.
#[no_mangle]
pub extern "C" fn anyui_datagrid_set_manual_sort(id: ControlId, on: u32) {
    with_data_grid(id, |dg| dg.set_manual_sort(on != 0));
}

/// Logical column * 4 + direction (1 ascending, 2 descending), -1 if unsorted.
#[no_mangle]
pub extern "C" fn anyui_datagrid_get_sort(id: ControlId) -> i32 {
    with_data_grid(id, |dg| dg.sort_order()).flatten().map_or(-1, |(column, d)| column as i32 * 4 + d as i32)
}

/// Show rows as a tree. One byte per row: 0 no triangle, 1 closed, 2 open.
#[no_mangle]
pub extern "C" fn anyui_datagrid_set_disclosure(id: ControlId, rows: *const u8, count: u32) {
    let rows = if rows.is_null() || count == 0 { &[] } else { unsafe { core::slice::from_raw_parts(rows, count as usize) } };
    with_data_grid(id, |dg| dg.set_disclosure(rows));
}

/// Add a row to the selection or take it out, for grids with several rows
/// selected. The other rows stay as they are.
#[no_mangle]
pub extern "C" fn anyui_datagrid_set_row_selected(id: ControlId, row: u32, on: u32) {
    with_data_grid(id, |dg| {
        dg.set_row_selected(row as usize, on != 0);
        dg.base.mark_dirty();
    });
}

/// Remap data row indices after a client-side reorder.
#[no_mangle]
pub extern "C" fn anyui_datagrid_remap_selection(id: ControlId, rows: *const u32, count: u32) -> u32 {
    with_data_grid(id, |dg| {
        if count as usize > dg.row_count || (count != 0 && rows.is_null()) {
            return 0;
        }
        let positions = if count == 0 { &[][..] } else {
            unsafe { core::slice::from_raw_parts(rows, count as usize) }
        };
        dg.remap_selection(positions) as u32
    }).unwrap_or(0)
}

/// The row whose triangle was used since the last call, or `u32::MAX`.
#[no_mangle]
pub extern "C" fn anyui_datagrid_take_toggled(id: ControlId) -> u32 {
    with_data_grid(id, |dg| dg.take_toggled()).flatten().map_or(u32::MAX, |row| row as u32)
}

/// Set which logical column receives per-row indentation.
#[no_mangle]
pub extern "C" fn anyui_datagrid_set_indent_column(id: ControlId, col: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid(ctrl) {
            dg.set_indent_column(col as usize);
        }
    }
}

/// Get the display column index of the last click (-1 if none).
#[no_mangle]
pub extern "C" fn anyui_datagrid_get_click_col(id: ControlId) -> i32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid_ref(ctrl) {
            return dg.last_click_col();
        }
    }
    -1
}

/// Set connector lines for the DataGrid (drawn over a column).
/// Data format per entry: start_row:u32, end_row:u32, color:u32, filled:u8 (+ 3 pad bytes) = 16 bytes each.
#[no_mangle]
pub extern "C" fn anyui_datagrid_set_connectors(id: ControlId, data: *const u8, count: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid(ctrl) {
            let mut lines = alloc::vec::Vec::new();
            if !data.is_null() && count > 0 {
                let entry_size = 16usize;
                let bytes =
                    unsafe { core::slice::from_raw_parts(data, count as usize * entry_size) };
                for i in 0..count as usize {
                    let off = i * entry_size;
                    if off + entry_size > bytes.len() {
                        break;
                    }
                    let start = u32::from_le_bytes([
                        bytes[off],
                        bytes[off + 1],
                        bytes[off + 2],
                        bytes[off + 3],
                    ]) as usize;
                    let end = u32::from_le_bytes([
                        bytes[off + 4],
                        bytes[off + 5],
                        bytes[off + 6],
                        bytes[off + 7],
                    ]) as usize;
                    let color = u32::from_le_bytes([
                        bytes[off + 8],
                        bytes[off + 9],
                        bytes[off + 10],
                        bytes[off + 11],
                    ]);
                    let filled = bytes[off + 12] != 0;
                    lines.push(controls::data_grid::ConnectorLine {
                        start_row: start,
                        end_row: end,
                        color,
                        filled,
                    });
                }
            }
            dg.set_connector_lines(lines);
        }
    }
}

/// Set which display column connector lines are drawn in.
#[no_mangle]
pub extern "C" fn anyui_datagrid_set_connector_column(id: ControlId, col: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid(ctrl) {
            dg.set_connector_column(col as usize);
        }
    }
}

/// Get the current scroll Y position of a DataGrid (in pixels).
#[no_mangle]
pub extern "C" fn anyui_datagrid_get_scroll_offset(id: ControlId) -> u32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid_ref(ctrl) {
            return dg.scroll_y.max(0) as u32;
        }
    }
    0
}

/// Set the scroll Y position of a DataGrid (in pixels).
#[no_mangle]
pub extern "C" fn anyui_datagrid_set_scroll_offset(id: ControlId, offset: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(dg) = as_data_grid(ctrl) {
            dg.scroll_y = offset as i32;
            dg.base.mark_dirty();
        }
    }
}
