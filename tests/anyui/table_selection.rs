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

#[test]
fn inserting_a_parent_moves_the_anchor_and_focus_independently() {
    let mut t = table(3);
    click(&mut t, 0, 0);
    click(&mut t, 2, MOD_SHIFT);
    t.set_row_count(4);
    assert!(t.remap_selection(&[1, 2, 3]));
    assert_eq!(selected(&t), [1, 2, 3]);
    assert_eq!(t.base().state, 3);
    click(&mut t, 2, MOD_SHIFT);
    assert_eq!(selected(&t), [1, 2]);
}

#[test]
fn a_control_click_can_leave_the_focused_row_unmarked_after_remapping() {
    let mut t = table(4);
    click(&mut t, 0, 0);
    click(&mut t, 2, MOD_CTRL);
    click(&mut t, 0, MOD_CTRL);
    assert!(t.remap_selection(&[3, 2, 0, 1]));
    assert_eq!(t.base().state, 3);
    assert_eq!(selected(&t), [0]);
    click(&mut t, 1, MOD_SHIFT);
    assert_eq!(selected(&t), [0, 1]);
}

#[test]
fn removed_focus_and_anchor_are_not_reused_when_shrinking() {
    let mut t = table(10);
    t.select_from_program(0);
    t.set_row_selected(9, true);
    assert!(t.remap_selection(&[u32::MAX, u32::MAX, 0, 1, 2, 3, 4, 5, 6, 7]));
    t.set_row_count(8);
    assert_eq!(selected(&t), [7]);
    assert_eq!(t.base().state, u32::MAX);
    click(&mut t, 2, MOD_SHIFT);
    assert_eq!(selected(&t), [2]);
}

#[test]
fn invalid_mappings_preserve_every_part_of_the_selection() {
    let mut t = table(3);
    click(&mut t, 0, 0);
    click(&mut t, 2, MOD_SHIFT);
    for bad in [&[2, 0, 0][..], &[2, 0, 3], &[0, 1, 2, u32::MAX]] {
        assert!(!t.remap_selection(bad));
        assert_eq!(selected(&t), [0, 1, 2]);
        assert_eq!(t.base().state, 2);
    }
    click(&mut t, 1, MOD_SHIFT);
    assert_eq!(selected(&t), [0, 1]);
}

#[test]
fn an_identity_mapping_preserves_the_anchor_when_rows_are_appended() {
    let mut t = table(3);
    click(&mut t, 0, 0);
    click(&mut t, 2, MOD_SHIFT);
    assert!(t.remap_selection(&[0, 1, 2]));
    t.set_row_count(4);
    assert!(t.remap_selection(&[0, 1, 2]));
    assert_eq!(t.base().state, 2);
    assert_eq!(selected(&t), [0, 1, 2]);
    click(&mut t, 1, MOD_SHIFT);
    assert_eq!(selected(&t), [0, 1]);
}

fn replace_rows(t: &mut DataGrid, count: usize) {
    let data = vec!["row"; count].join("\x1e");
    t.set_data_from_encoded(data.as_bytes());
    assert_eq!(t.row_count, count);
}

type Resize = fn(&mut DataGrid, usize);
const RESIZERS: [Resize; 2] = [DataGrid::set_row_count, replace_rows];

fn dropped_rows_stay_unselected(resize: Resize) {
    let mut t = table(4);
    click(&mut t, 3, 0);
    assert_eq!(selected(&t), [3]);
    resize(&mut t, 2);
    assert!(selected(&t).is_empty());
    resize(&mut t, 4);
    assert!(selected(&t).is_empty());
    assert_eq!(t.base().state, u32::MAX);
    click(&mut t, 1, MOD_SHIFT);
    assert_eq!(selected(&t), [1]);
}

#[test]
fn shrinking_the_row_count_does_not_restore_removed_marks_on_growth() {
    dropped_rows_stay_unselected(DataGrid::set_row_count);
}

#[test]
fn replacing_encoded_data_does_not_restore_removed_marks_on_growth() {
    dropped_rows_stay_unselected(replace_rows);
}

#[test]
fn removed_focus_does_not_clear_a_surviving_shift_anchor() {
    for resize in RESIZERS {
        let mut t = table(4);
        click(&mut t, 0, 0);
        click(&mut t, 3, MOD_SHIFT);
        resize(&mut t, 2);
        assert_eq!(t.base().state, u32::MAX);
        assert_eq!(selected(&t), [0, 1]);
        resize(&mut t, 4);
        click(&mut t, 2, MOD_SHIFT);
        assert_eq!(selected(&t), [0, 1, 2]);
    }
}

#[test]
fn removed_shift_anchor_does_not_clear_surviving_focus() {
    for resize in RESIZERS {
        let mut t = table(4);
        click(&mut t, 3, 0);
        click(&mut t, 0, MOD_SHIFT);
        resize(&mut t, 2);
        assert_eq!(t.base().state, 0);
        assert_eq!(selected(&t), [0, 1]);
        resize(&mut t, 4);
        click(&mut t, 1, MOD_SHIFT);
        assert_eq!(selected(&t), [1]);
    }
}

#[test]
fn shrinking_across_selection_bytes_preserves_only_retained_bits() {
    for resize in RESIZERS {
        for keep in [7, 8, 9] {
            let mut t = table(17);
            t.select_from_program(0);
            for row in [keep - 1, keep, 15, 16] {
                t.set_row_selected(row, true);
            }
            resize(&mut t, keep);
            assert_eq!(selected(&t), [0, keep - 1]);
            resize(&mut t, 17);
            assert_eq!(selected(&t), [0, keep - 1]);
            assert_eq!(t.base().state, 0);
        }
    }
}

#[test]
fn an_empty_grid_forgets_marks_focus_and_anchor_even_at_row_zero() {
    for resize in RESIZERS {
        let mut t = table(4);
        click(&mut t, 0, 0);
        t.set_row_selected(3, true);
        resize(&mut t, 0);
        assert_eq!(t.row_count, 0);
        assert_eq!(t.base().state, u32::MAX);
        resize(&mut t, 4);
        assert!(selected(&t).is_empty());
        click(&mut t, 2, MOD_SHIFT);
        assert_eq!(selected(&t), [2]);
    }
}

fn press(table: &mut DataGrid, row: i32) -> i32 {
    let y = table.header_height as i32 + row * table.row_height as i32 + 4;
    crate::state().last_modifiers = 0;
    table.handle_mouse_down(20, y, 1);
    y
}

#[test]
fn dragging_a_selected_row_keeps_the_whole_selection_until_a_click() {
    let mut grid = table(2);
    grid.base_mut().draggable = true;
    grid.handle_key_down(0, b'a' as u32, MOD_CTRL);
    assert_eq!(selected(&grid), [0, 1]);
    let y = press(&mut grid, 1);
    grid.handle_mouse_move(40, y);
    assert_eq!(selected(&grid), [0, 1]);
    assert_eq!(grid.base().state, 1);
    // A drag (also when canceled) consumes the release without a click.
    let y = press(&mut grid, 0);
    assert_eq!(selected(&grid), [0, 1]);
    grid.handle_mouse_up(20, y, 1);
    assert!(grid.handle_click(20, y, 1).fire_change);
    assert_eq!(selected(&grid), [0]);
}

#[test]
fn dragging_a_new_row_replaces_the_selection_and_modifiers_keep_working() {
    let mut grid = table(5);
    grid.base_mut().draggable = true;
    click(&mut grid, 1, 0);
    click(&mut grid, 3, MOD_SHIFT);
    press(&mut grid, 2);
    assert_eq!(selected(&grid), [1, 2, 3]);
    click(&mut grid, 2, MOD_CTRL);
    assert_eq!(selected(&grid), [1, 3]);
    press(&mut grid, 4);
    assert_eq!(selected(&grid), [4]);
}

#[test]
fn non_draggable_table_selects_on_press() {
    let mut grid = table(3);
    click(&mut grid, 0, 0);
    click(&mut grid, 2, MOD_CTRL);
    press(&mut grid, 2);
    assert_eq!(selected(&grid), [2]);
}

#[test]
fn clicking_a_selected_sorted_row_keeps_the_viewport() {
    let mut grid = table(40);
    grid.base_mut().draggable = true;
    for row in 0..40 {
        grid.set_cell(row, 0, format!("{row:02}").as_bytes());
    }
    grid.sort_by(0, crate::data_grid::SortDirection::Descending);
    grid.handle_key_down(0, b'a' as u32, MOD_CTRL);
    click(&mut grid, 0, 0);
    assert_eq!(selected(&grid), [39]);
    assert_eq!(grid.scroll_y, 0);
}

#[test]
fn a_click_below_the_last_row_removes_the_selection() {
    let mut table = table(3);
    click(&mut table, 1, 0);
    click(&mut table, 5, MOD_CTRL);
    assert_eq!(selected(&table), [1]);
    click(&mut table, 5, 0);
    assert!(selected(&table).is_empty());
    click(&mut table, 1, 0);
    right_click(&mut table, 5);
    assert!(selected(&table).is_empty());
}

#[test]
fn a_long_list_tells_when_other_rows_are_visible() {
    let mut table = table(1000);
    assert!(table.shows_other_rows());
    assert!(!table.shows_other_rows());
    table.handle_scroll(-3);
    assert!(table.shows_other_rows() && !table.shows_other_rows());
    table.set_row_count(1001);
    assert!(table.shows_other_rows());
    table.set_size(300, 500);
    assert!(table.shows_other_rows());
    // Neither the pointer nor a selection changes which rows are there.
    click(&mut table, 1, 0);
    assert!(!table.shows_other_rows());
}
