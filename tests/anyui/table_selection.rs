//! Which rows of a table are selected after clicks with Shift and Ctrl, and
//! after the program changed the selection.
use crate::control::{Control, ControlBase, MOD_CTRL, MOD_SHIFT};
use crate::data_grid::{DataGrid, SelectionMode};

fn table(rows: usize) -> DataGrid {
    let mut table = DataGrid::new(ControlBase::new(1, 0, 0, 0, 300, 300));
    table.set_columns_from_data(b"Name\x1F100\x1F0");
    table.set_selection_mode(SelectionMode::Multi);
    table.set_row_count(rows);
    table
}

fn click(table: &mut DataGrid, row: i32, modifiers: u32) {
    let y = table.header_height as i32 + row * table.row_height as i32 + 4;
    crate::state().last_modifiers = modifiers;
    table.handle_mouse_down(20, y, 1);
    table.handle_mouse_up(20, y, 1);
    table.handle_click(20, y, 1);
}

fn selected(table: &DataGrid) -> Vec<usize> {
    (0..table.row_count)
        .filter(|&row| table.is_row_selected(row))
        .collect()
}

#[test]
fn a_range_does_not_start_at_a_row_from_before_the_selection_was_cleared() {
    let mut table = table(5);
    click(&mut table, 0, 0);
    table.select_from_program(u32::MAX);
    assert!(selected(&table).is_empty());
    table.set_row_count(3);
    click(&mut table, 1, MOD_SHIFT);
    assert_eq!(selected(&table), [1]);
    click(&mut table, 2, MOD_SHIFT);
    assert_eq!(selected(&table), [1, 2]);
}

#[test]
fn a_range_starts_at_the_row_the_program_selected() {
    let mut table = table(5);
    click(&mut table, 0, 0);
    table.select_from_program(2);
    click(&mut table, 4, MOD_SHIFT);
    assert_eq!(selected(&table), [2, 3, 4]);
}

#[test]
fn single_rows_are_added_and_removed_with_ctrl() {
    let mut table = table(5);
    click(&mut table, 0, 0);
    click(&mut table, 3, MOD_CTRL);
    assert_eq!(selected(&table), [0, 3]);
    click(&mut table, 0, MOD_CTRL);
    assert_eq!(selected(&table), [3]);
}

fn right_click(table: &mut DataGrid, row: i32) {
    let y = table.header_height as i32 + row * table.row_height as i32 + 4;
    crate::state().last_modifiers = 0;
    table.handle_mouse_down(20, y, 2);
    table.handle_mouse_up(20, y, 2);
}

#[test]
fn context_row_changes_focus() {
    let mut table = table(5);
    click(&mut table, 0, 0);
    click(&mut table, 3, MOD_CTRL);
    right_click(&mut table, 0);
    assert_eq!(table.base().state, 0);
}

#[test]
fn context_row_preserves_selection_and_shift_anchor() {
    let mut table = table(5);
    click(&mut table, 0, 0);
    click(&mut table, 3, MOD_CTRL);
    right_click(&mut table, 0);
    assert_eq!(selected(&table), [0, 3]);
    click(&mut table, 4, MOD_SHIFT);
    assert_eq!(selected(&table), [3, 4]);
}

#[test]
fn context_row_outside_selection_becomes_the_new_anchor() {
    let mut table = table(5);
    click(&mut table, 0, 0);
    click(&mut table, 3, MOD_CTRL);
    right_click(&mut table, 2);
    assert_eq!(table.base().state, 2);
    assert_eq!(selected(&table), [2]);
    click(&mut table, 1, MOD_SHIFT);
    assert_eq!(selected(&table), [1, 2]);
}
