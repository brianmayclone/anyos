//! Takes a difference over to the other side, or removes it.

use anyos_std::{String, Vec};

use crate::compare::DiffKind;
use crate::grid::{populate_grid, update_labels};
use crate::state::{app, push_undo};
use crate::view::recompute;

pub(crate) fn merge_hunk_to_right() {
    let s = app();
    if s.hunks.is_empty() {
        return;
    }
    push_undo();
    let hunk_start = s.hunks[s.current_hunk].start;
    let hunk_end = s.hunks[s.current_hunk].end;

    // Rebuild right_lines by replaying the diff with this hunk merged from left
    let mut new_right: Vec<String> = Vec::new();

    for (i, dl) in s.diff_lines.iter().enumerate() {
        let in_hunk = i >= hunk_start && i < hunk_end;
        match dl.kind {
            DiffKind::Equal => {
                if let Some(idx) = dl.right_idx {
                    if idx < s.right_lines.len() {
                        new_right.push(s.right_lines[idx].clone());
                    }
                }
            }
            DiffKind::Added => {
                if in_hunk {
                    // Merging left→right: drop line that was only on right
                } else {
                    if let Some(idx) = dl.right_idx {
                        if idx < s.right_lines.len() {
                            new_right.push(s.right_lines[idx].clone());
                        }
                    }
                }
            }
            DiffKind::Deleted => {
                if in_hunk {
                    // Merging left→right: add the left line to right
                    if let Some(idx) = dl.left_idx {
                        if idx < s.left_lines.len() {
                            new_right.push(s.left_lines[idx].clone());
                        }
                    }
                }
                // Outside hunk: deleted line is only on left, nothing on right
            }
            DiffKind::Changed => {
                if in_hunk {
                    // Overwrite right with left
                    if let Some(idx) = dl.left_idx {
                        if idx < s.left_lines.len() {
                            new_right.push(s.left_lines[idx].clone());
                        }
                    }
                } else {
                    // Keep right side
                    if let Some(idx) = dl.right_idx {
                        if idx < s.right_lines.len() {
                            new_right.push(s.right_lines[idx].clone());
                        }
                    }
                }
            }
        }
    }

    s.right_lines = new_right;
    s.right_modified = true;
    recompute();
}

pub(crate) fn merge_hunk_to_left() {
    let s = app();
    if s.hunks.is_empty() {
        return;
    }
    push_undo();
    let hunk_start = s.hunks[s.current_hunk].start;
    let hunk_end = s.hunks[s.current_hunk].end;

    // Rebuild left_lines by replaying the diff with this hunk merged from right
    let mut new_left: Vec<String> = Vec::new();

    for (i, dl) in s.diff_lines.iter().enumerate() {
        let in_hunk = i >= hunk_start && i < hunk_end;
        match dl.kind {
            DiffKind::Equal => {
                if let Some(idx) = dl.left_idx {
                    if idx < s.left_lines.len() {
                        new_left.push(s.left_lines[idx].clone());
                    }
                }
            }
            DiffKind::Added => {
                if in_hunk {
                    // Merging right→left: add the right line to left
                    if let Some(idx) = dl.right_idx {
                        if idx < s.right_lines.len() {
                            new_left.push(s.right_lines[idx].clone());
                        }
                    }
                }
                // Outside hunk: added line is only on right, nothing on left
            }
            DiffKind::Deleted => {
                if in_hunk {
                    // Merging right→left: drop line that was only on left
                } else {
                    if let Some(idx) = dl.left_idx {
                        if idx < s.left_lines.len() {
                            new_left.push(s.left_lines[idx].clone());
                        }
                    }
                }
            }
            DiffKind::Changed => {
                if in_hunk {
                    // Overwrite left with right
                    if let Some(idx) = dl.right_idx {
                        if idx < s.right_lines.len() {
                            new_left.push(s.right_lines[idx].clone());
                        }
                    }
                } else {
                    // Keep left side
                    if let Some(idx) = dl.left_idx {
                        if idx < s.left_lines.len() {
                            new_left.push(s.left_lines[idx].clone());
                        }
                    }
                }
            }
        }
    }

    s.left_lines = new_left;
    s.left_modified = true;
    recompute();
}

pub(crate) fn delete_hunk_right() {
    let s = app();
    if s.hunks.is_empty() {
        return;
    }
    push_undo();
    let hunk_start = s.hunks[s.current_hunk].start;
    let hunk_end = s.hunks[s.current_hunk].end;

    // Collect right-side line indices to remove
    let mut to_remove: Vec<usize> = Vec::new();
    for i in hunk_start..hunk_end {
        let dl = &s.diff_lines[i];
        if dl.kind == DiffKind::Added || dl.kind == DiffKind::Changed {
            if let Some(ri) = dl.right_idx {
                to_remove.push(ri);
            }
        }
    }

    if to_remove.is_empty() {
        return;
    }

    let mut new_right: Vec<String> = Vec::new();
    for (i, line) in s.right_lines.iter().enumerate() {
        if !to_remove.contains(&i) {
            new_right.push(line.clone());
        }
    }

    s.right_lines = new_right;
    s.right_modified = true;
    recompute();
}

pub(crate) fn delete_hunk_left() {
    let s = app();
    if s.hunks.is_empty() {
        return;
    }
    push_undo();
    let hunk_start = s.hunks[s.current_hunk].start;
    let hunk_end = s.hunks[s.current_hunk].end;

    // Collect left-side line indices to remove
    let mut to_remove: Vec<usize> = Vec::new();
    for i in hunk_start..hunk_end {
        let dl = &s.diff_lines[i];
        if dl.kind == DiffKind::Deleted || dl.kind == DiffKind::Changed {
            if let Some(li) = dl.left_idx {
                to_remove.push(li);
            }
        }
    }

    if to_remove.is_empty() {
        return;
    }

    let mut new_left: Vec<String> = Vec::new();
    for (i, line) in s.left_lines.iter().enumerate() {
        if !to_remove.contains(&i) {
            new_left.push(line.clone());
        }
    }

    s.left_lines = new_left;
    s.left_modified = true;
    recompute();
}

/// Insert the current hunk's left-side lines into the right side ABOVE the
/// corresponding position (i.e. the lines are added before the existing right
/// content at the hunk location).
pub(crate) fn insert_hunk_to_right_above() {
    let s = app();
    if s.hunks.is_empty() {
        return;
    }
    push_undo();
    let hunk_start = s.hunks[s.current_hunk].start;
    let hunk_end = s.hunks[s.current_hunk].end;

    // Find the right-side insertion point: the first right_idx in the hunk
    let mut insert_at: Option<usize> = None;
    for i in hunk_start..hunk_end {
        if let Some(ri) = s.diff_lines[i].right_idx {
            insert_at = Some(ri);
            break;
        }
    }
    // If no right_idx in hunk, insert after the last known right_idx before hunk
    let insert_at = insert_at.unwrap_or_else(|| {
        for i in (0..hunk_start).rev() {
            if let Some(ri) = s.diff_lines[i].right_idx {
                return ri + 1;
            }
        }
        0
    });

    // Collect left-side lines from the hunk
    let mut to_insert: Vec<String> = Vec::new();
    for i in hunk_start..hunk_end {
        if let Some(li) = s.diff_lines[i].left_idx {
            if li < s.left_lines.len()
                && (s.diff_lines[i].kind == DiffKind::Deleted
                    || s.diff_lines[i].kind == DiffKind::Changed)
            {
                to_insert.push(s.left_lines[li].clone());
            }
        }
    }
    if to_insert.is_empty() {
        return;
    }

    // Insert into right_lines
    let mut new_right = Vec::new();
    for i in 0..insert_at {
        if i < s.right_lines.len() {
            new_right.push(s.right_lines[i].clone());
        }
    }
    new_right.extend(to_insert);
    for i in insert_at..s.right_lines.len() {
        new_right.push(s.right_lines[i].clone());
    }
    s.right_lines = new_right;
    s.right_modified = true;
    recompute();
}

/// Insert the current hunk's right-side lines into the left side ABOVE the
/// corresponding position.
pub(crate) fn insert_hunk_to_left_above() {
    let s = app();
    if s.hunks.is_empty() {
        return;
    }
    push_undo();
    let hunk_start = s.hunks[s.current_hunk].start;
    let hunk_end = s.hunks[s.current_hunk].end;

    let mut insert_at: Option<usize> = None;
    for i in hunk_start..hunk_end {
        if let Some(li) = s.diff_lines[i].left_idx {
            insert_at = Some(li);
            break;
        }
    }
    let insert_at = insert_at.unwrap_or_else(|| {
        for i in (0..hunk_start).rev() {
            if let Some(li) = s.diff_lines[i].left_idx {
                return li + 1;
            }
        }
        0
    });

    let mut to_insert: Vec<String> = Vec::new();
    for i in hunk_start..hunk_end {
        if let Some(ri) = s.diff_lines[i].right_idx {
            if ri < s.right_lines.len()
                && (s.diff_lines[i].kind == DiffKind::Added
                    || s.diff_lines[i].kind == DiffKind::Changed)
            {
                to_insert.push(s.right_lines[ri].clone());
            }
        }
    }
    if to_insert.is_empty() {
        return;
    }

    let mut new_left = Vec::new();
    for i in 0..insert_at {
        if i < s.left_lines.len() {
            new_left.push(s.left_lines[i].clone());
        }
    }
    new_left.extend(to_insert);
    for i in insert_at..s.left_lines.len() {
        new_left.push(s.left_lines[i].clone());
    }
    s.left_lines = new_left;
    s.left_modified = true;
    recompute();
}

pub(crate) fn handle_separator_click(row: usize) {
    let s = app();
    // Find which hunk this row belongs to
    let mut found = None;
    for (i, h) in s.hunks.iter().enumerate() {
        if row >= h.start && row < h.end {
            found = Some(i);
            break;
        }
    }
    if let Some(i) = found {
        s.current_hunk = i;
        // Merge left → right by default on separator click
        merge_hunk_to_right();
    }
}

pub(crate) fn update_current_hunk_for_row(row: usize) {
    let s = app();
    let mut found = None;
    for (i, h) in s.hunks.iter().enumerate() {
        if row >= h.start && row < h.end {
            found = Some(i);
            break;
        }
    }
    if let Some(i) = found {
        if s.current_hunk != i {
            s.current_hunk = i;
            populate_grid(s);
            update_labels(s);
        }
    }
}
