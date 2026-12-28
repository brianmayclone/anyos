//! Edits a line in the table, and saves the files.

use crate::files::save_file;
use crate::grid::{get_text_field_text, update_labels};
use crate::state::{app, push_undo};
use crate::view::recompute;

pub(crate) fn save_left() {
    let s = app();
    if s.left_path.is_empty() {
        return;
    }
    if save_file(&s.left_path, &s.left_lines) {
        s.left_modified = false;
        update_labels(s);
    }
}

pub(crate) fn save_right() {
    let s = app();
    if s.right_path.is_empty() {
        return;
    }
    if save_file(&s.right_path, &s.right_lines) {
        s.right_modified = false;
        update_labels(s);
    }
}

pub(crate) fn start_edit(row: usize) {
    let s = app();
    if row >= s.diff_lines.len() {
        return;
    }

    s.editing_row = Some(row);
    let dl = &s.diff_lines[row];

    // Populate left field
    let left_text = match dl.left_idx {
        Some(li) if li < s.left_lines.len() => s.left_lines[li].as_str(),
        _ => "",
    };
    s.edit_left_field.set_text(left_text);

    // Populate right field
    let right_text = match dl.right_idx {
        Some(ri) if ri < s.right_lines.len() => s.right_lines[ri].as_str(),
        _ => "",
    };
    s.edit_right_field.set_text(right_text);

    s.edit_panel.set_visible(true);
    s.edit_left_field.focus();
}

pub(crate) fn apply_edit() {
    let s = app();
    let row = match s.editing_row {
        Some(r) => r,
        None => return,
    };
    if row >= s.diff_lines.len() {
        cancel_edit();
        return;
    }

    push_undo();

    let new_left = get_text_field_text(&s.edit_left_field);
    let new_right = get_text_field_text(&s.edit_right_field);

    let dl = &s.diff_lines[row];

    // Update left line
    if let Some(li) = dl.left_idx {
        if li < s.left_lines.len() {
            if s.left_lines[li] != new_left {
                s.left_lines[li] = new_left;
                s.left_modified = true;
            }
        }
    } else if !new_left.is_empty() {
        // Line didn't exist on left (Added line) — insert it
        // Find the insertion position based on surrounding context
        let insert_pos = find_left_insert_pos(row);
        s.left_lines.insert(insert_pos, new_left);
        s.left_modified = true;
    }

    // Update right line
    if let Some(ri) = dl.right_idx {
        if ri < s.right_lines.len() {
            if s.right_lines[ri] != new_right {
                s.right_lines[ri] = new_right;
                s.right_modified = true;
            }
        }
    } else if !new_right.is_empty() {
        // Line didn't exist on right (Deleted line) — insert it
        let insert_pos = find_right_insert_pos(row);
        s.right_lines.insert(insert_pos, new_right);
        s.right_modified = true;
    }

    s.edit_panel.set_visible(false);
    s.editing_row = None;
    recompute();
}

fn find_left_insert_pos(row: usize) -> usize {
    let s = app();
    // Look backwards for the nearest line with a left_idx
    let mut i = row;
    loop {
        if i == 0 {
            return 0;
        }
        i -= 1;
        if let Some(li) = s.diff_lines[i].left_idx {
            return li + 1;
        }
    }
}

fn find_right_insert_pos(row: usize) -> usize {
    let s = app();
    let mut i = row;
    loop {
        if i == 0 {
            return 0;
        }
        i -= 1;
        if let Some(ri) = s.diff_lines[i].right_idx {
            return ri + 1;
        }
    }
}

pub(crate) fn cancel_edit() {
    let s = app();
    s.edit_panel.set_visible(false);
    s.editing_row = None;
}
