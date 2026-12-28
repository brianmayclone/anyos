//! What the keys do.

use libanyui_client as anyui;

use crate::edit::{cancel_edit, save_left, save_right};
use crate::merge::{
    insert_hunk_to_left_above, insert_hunk_to_right_above, merge_hunk_to_left, merge_hunk_to_right,
};
use crate::search::{close_goto_line, close_search, search_next, toggle_goto_line, toggle_search};
use crate::state::{app, redo, undo};
use crate::view::{
    copy_selected_line, cycle_theme, decrease_font_size, increase_font_size, navigate_next,
    navigate_prev, refresh, toggle_fullscreen,
};

pub(crate) fn handle_key(ke: &anyui::KeyEvent) {
    // Ctrl+F: Search
    if ke.ctrl() && (ke.char_code == b'f' as u32 || ke.char_code == b'F' as u32) {
        toggle_search();
        return;
    }
    // Escape: Close search/goto or cancel edit
    if ke.keycode == anyui::KEY_ESCAPE {
        let s = app();
        if s.search_active {
            close_search();
        } else if s.goto_active {
            close_goto_line();
        } else if s.editing_row.is_some() {
            cancel_edit();
        }
        return;
    }
    // Ctrl+L: Go to Line
    if ke.ctrl() && (ke.char_code == b'l' as u32 || ke.char_code == b'L' as u32) {
        toggle_goto_line();
        return;
    }
    // Ctrl+T: Cycle color theme
    if ke.ctrl() && (ke.char_code == b't' as u32 || ke.char_code == b'T' as u32) {
        cycle_theme();
        return;
    }
    // Ctrl+Shift+Right: Insert hunk to right (above)
    if ke.ctrl() && ke.shift() && ke.keycode == anyui::KEY_RIGHT {
        insert_hunk_to_right_above();
        return;
    }
    // Ctrl+Shift+Left: Insert hunk to left (above)
    if ke.ctrl() && ke.shift() && ke.keycode == anyui::KEY_LEFT {
        insert_hunk_to_left_above();
        return;
    }
    // Ctrl+Z: Undo
    if ke.ctrl() && (ke.char_code == b'z' as u32 || ke.char_code == b'Z' as u32) {
        undo();
        return;
    }
    // Ctrl+Y: Redo
    if ke.ctrl() && (ke.char_code == b'y' as u32 || ke.char_code == b'Y' as u32) {
        redo();
        return;
    }
    // Ctrl+S: Save both
    if ke.ctrl() && (ke.char_code == b's' as u32 || ke.char_code == b'S' as u32) {
        save_left();
        save_right();
        return;
    }
    // Ctrl+C: Copy selected line
    if ke.ctrl() && (ke.char_code == b'c' as u32 || ke.char_code == b'C' as u32) {
        copy_selected_line();
        return;
    }
    // Ctrl+R: Reload
    if ke.ctrl() && (ke.char_code == b'r' as u32 || ke.char_code == b'R' as u32) {
        refresh();
        return;
    }
    // F3 or Ctrl+G: Search next
    if ke.keycode == anyui::KEY_F3
        || (ke.ctrl() && (ke.char_code == b'g' as u32 || ke.char_code == b'G' as u32))
    {
        search_next();
        return;
    }
    // Alt+Down or Ctrl+Down: Next hunk
    if (ke.alt() || ke.ctrl()) && ke.keycode == anyui::KEY_DOWN {
        navigate_next();
        return;
    }
    // Alt+Up or Ctrl+Up: Previous hunk
    if (ke.alt() || ke.ctrl()) && ke.keycode == anyui::KEY_UP {
        navigate_prev();
        return;
    }
    // Alt+Right: Merge current hunk to right
    if ke.alt() && ke.keycode == anyui::KEY_RIGHT {
        merge_hunk_to_right();
        return;
    }
    // Alt+Left: Merge current hunk to left
    if ke.alt() && ke.keycode == anyui::KEY_LEFT {
        merge_hunk_to_left();
        return;
    }
    // Ctrl+Plus / Ctrl+=: Increase font size
    if ke.ctrl() && (ke.char_code == b'+' as u32 || ke.char_code == b'=' as u32) {
        increase_font_size();
        return;
    }
    // Ctrl+Minus: Decrease font size
    if ke.ctrl() && ke.char_code == b'-' as u32 {
        decrease_font_size();
        return;
    }
    // F11: Fullscreen
    if ke.keycode == anyui::KEY_F11 {
        toggle_fullscreen();
        return;
    }
    // F5: Refresh/Reload
    if ke.keycode == anyui::KEY_F5 {
        refresh();
        return;
    }
}
