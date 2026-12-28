//! Search in both files, and going to a line.

use anyos_std::i18n;

use crate::grid::populate_grid;
use crate::state::app;

pub(crate) fn toggle_search() {
    let s = app();
    if s.search_active {
        close_search();
    } else {
        open_search();
    }
}

fn open_search() {
    let s = app();
    s.search_active = true;
    s.search_panel.set_visible(true);
    s.search_field.focus();
}

pub(crate) fn close_search() {
    let s = app();
    s.search_active = false;
    s.search_panel.set_visible(false);
    s.search_matches.clear();
    s.search_current = 0;
    // Remove search highlighting by repopulating
    populate_grid(s);
}

pub(crate) fn do_search() {
    let s = app();
    let mut buf = [0u8; 256];
    let len = s.search_field.get_text(&mut buf);
    if len == 0 {
        s.search_matches.clear();
        s.search_current = 0;
        populate_grid(s);
        return;
    }
    let query = core::str::from_utf8(&buf[..len as usize]).unwrap_or("");
    let query_lower = query.to_lowercase();

    s.search_matches.clear();
    for (i, dl) in s.diff_lines.iter().enumerate() {
        if let Some(li) = dl.left_idx {
            if s.left_lines[li].to_lowercase().contains(&query_lower) {
                s.search_matches.push(i);
                continue;
            }
        }
        if let Some(ri) = dl.right_idx {
            if s.right_lines[ri].to_lowercase().contains(&query_lower) {
                s.search_matches.push(i);
            }
        }
    }
    s.search_current = 0;
    if !s.search_matches.is_empty() {
        let row = s.search_matches[0];
        s.grid.set_selected_row(row as u32);
    }
    let count = s.search_matches.len();
    let info = i18n::tf("{} matches", &[&count]);
    s.status_label.set_text(&info);
}

pub(crate) fn search_next() {
    let s = app();
    if s.search_matches.is_empty() {
        return;
    }
    s.search_current = (s.search_current + 1) % s.search_matches.len();
    let row = s.search_matches[s.search_current];
    s.grid.set_selected_row(row as u32);
    let info = anyos_std::format!("{}/{}", s.search_current + 1, s.search_matches.len());
    s.status_label.set_text(&info);
}

pub(crate) fn search_prev() {
    let s = app();
    if s.search_matches.is_empty() {
        return;
    }
    if s.search_current == 0 {
        s.search_current = s.search_matches.len() - 1;
    } else {
        s.search_current -= 1;
    }
    let row = s.search_matches[s.search_current];
    s.grid.set_selected_row(row as u32);
    let info = anyos_std::format!("{}/{}", s.search_current + 1, s.search_matches.len());
    s.status_label.set_text(&info);
}

pub(crate) fn toggle_goto_line() {
    let s = app();
    if s.goto_active {
        close_goto_line();
    } else {
        open_goto_line();
    }
}

fn open_goto_line() {
    let s = app();
    s.goto_active = true;
    s.goto_panel.set_visible(true);
    s.goto_field.set_text("");
    s.goto_field.focus();
}

pub(crate) fn close_goto_line() {
    let s = app();
    s.goto_active = false;
    s.goto_panel.set_visible(false);
}

pub(crate) fn do_goto_line() {
    let s = app();
    let mut buf = [0u8; 64];
    let len = s.goto_field.get_text(&mut buf);
    if len == 0 {
        return;
    }
    let text = core::str::from_utf8(&buf[..len as usize]).unwrap_or("");
    let text = text.trim();
    if let Some(line_num) = parse_number(text) {
        if line_num == 0 {
            return;
        }
        // Find the diff_lines row that contains this line number (left or right)
        for (i, dl) in s.diff_lines.iter().enumerate() {
            if let Some(li) = dl.left_idx {
                if li + 1 == line_num {
                    s.grid.set_selected_row(i as u32);
                    close_goto_line();
                    return;
                }
            }
            if let Some(ri) = dl.right_idx {
                if ri + 1 == line_num {
                    s.grid.set_selected_row(i as u32);
                    close_goto_line();
                    return;
                }
            }
        }
        let msg = i18n::tf("Line {} not found", &[&line_num]);
        s.status_label.set_text(&msg);
    }
}

fn parse_number(s: &str) -> Option<usize> {
    let mut n: usize = 0;
    let mut any = false;
    for b in s.bytes() {
        if b >= b'0' && b <= b'9' {
            n = n.wrapping_mul(10).wrapping_add((b - b'0') as usize);
            any = true;
        } else {
            break;
        }
    }
    if any {
        Some(n)
    } else {
        None
    }
}
