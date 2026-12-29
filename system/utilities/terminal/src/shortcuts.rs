//! Keys of the window: search, tabs, panes, clipboard and text size. All other
//! keys go to the session.

use anyos_std::Vec;
use libanyui_client::{
    KEY_BACKSPACE, KEY_ENTER, KEY_ESCAPE, KEY_PAGE_DOWN, KEY_PAGE_UP, KEY_TAB, MOD_CTRL,
};
use libanyui_client as anyui;

use crate::{app, get_canvas, get_tab_bar, redraw};
use crate::completion::redraw_input_line;
use crate::keys::handle_session_key;
use crate::search::{
    do_reverse_search_in_active_session,
    do_search_in_active_session,
};
use crate::selection::extract_selected_text;
use crate::settings::open_settings_dialog;
use crate::tab_labels::{show_rename_tab_dialog, update_tab_labels};

/// Every key of the window arrives here first.
pub(crate) fn pressed(ke: &anyui::KeyEvent) {
    let a = app();
    let key_code = ke.keycode;
    let char_val = ke.char_code;
    let mods = ke.modifiers;

    // Global shortcuts (Ctrl+Shift combos)
    let ctrl_shift = ke.ctrl() && ke.shift();

    if a.search.active {
        match key_code {
            KEY_ESCAPE => {
                a.search.active = false;
                a.search.query.clear();
                a.search.matches.clear();
                redraw();
                return;
            }
            KEY_ENTER => {
                a.search.next_match();
                // Scroll to current match
                if !a.search.matches.is_empty() {
                    let (line, _, _) = a.search.matches[a.search.current_match];
                    if let Some(sess) = a.active_session_mut() {
                        if line < sess.buf.scroll_offset
                            || line >= sess.buf.scroll_offset + sess.buf.visible_rows
                        {
                            sess.buf.scroll_offset =
                                line.saturating_sub(sess.buf.visible_rows / 2);
                        }
                    }
                }
                redraw();
                return;
            }
            KEY_BACKSPACE => {
                a.search.query.pop();
                do_search_in_active_session();
                redraw();
                return;
            }
            _ => {
                if char_val > 0 && char_val < 128 && (mods & MOD_CTRL) == 0 {
                    let c = char_val as u8 as char;
                    if c >= ' ' {
                        a.search.query.push(c);
                        do_search_in_active_session();
                        // Scroll to first match
                        let a = app();
                        if !a.search.matches.is_empty() {
                            let (line, _, _) = a.search.matches[a.search.current_match];
                            if let Some(sess) = a.active_session_mut() {
                                if line < sess.buf.scroll_offset
                                    || line >= sess.buf.scroll_offset + sess.buf.visible_rows
                                {
                                    sess.buf.scroll_offset =
                                        line.saturating_sub(sess.buf.visible_rows / 2);
                                }
                            }
                        }
                    }
                }
                // Shift+Enter = previous match
                if key_code == KEY_ENTER && ke.shift() {
                    let a = app();
                    a.search.prev_match();
                }
                redraw();
                return;
            }
        }
    }

    if a.reverse_search.active {
        match key_code {
            KEY_ESCAPE => {
                a.reverse_search.active = false;
                a.reverse_search.query.clear();
                a.reverse_search.result = None;
                redraw();
                return;
            }
            KEY_ENTER => {
                // Accept the result
                if let Some(result) = a.reverse_search.result.take() {
                    a.reverse_search.active = false;
                    a.reverse_search.query.clear();
                    if let Some(sess) = a.active_session_mut() {
                        sess.shell.line.text = result;
                        sess.shell.line.cursor = sess.shell.char_count();
                        redraw_input_line(&mut sess.buf, &sess.shell);
                        sess.dirty = true;
                    }
                } else {
                    a.reverse_search.active = false;
                    a.reverse_search.query.clear();
                }
                redraw();
                return;
            }
            KEY_BACKSPACE => {
                a.reverse_search.query.pop();
                do_reverse_search_in_active_session();
                redraw();
                return;
            }
            _ => {
                if char_val > 0 && char_val < 128 && (mods & MOD_CTRL) == 0 {
                    let c = char_val as u8 as char;
                    if c >= ' ' {
                        a.reverse_search.query.push(c);
                        do_reverse_search_in_active_session();
                    }
                }
                redraw();
                return;
            }
        }
    }

    if ctrl_shift {
        match key_code {
            0x14 if a.console.is_none() => {
                // Ctrl+Shift+T: New tab
                crate::open_tab();
                return;
            }
            0x11 => {
                // Ctrl+Shift+W: Close tab
                if a.tabs.len() > 1 {
                    a.close_tab(a.active_tab);
                    a.update_pane_sizes();
                    update_tab_labels();
                    redraw();
                } else {
                    anyui::quit();
                }
                return;
            }
            0x18 => {
                // Ctrl+Shift+O: Split horizontal
                a.split_horizontal();
                a.update_pane_sizes();
                redraw();
                return;
            }
            0x12 => {
                // Ctrl+Shift+E: Split vertical
                a.split_vertical();
                a.update_pane_sizes();
                redraw();
                return;
            }
            0x2D => {
                // Ctrl+Shift+X: Close pane
                let pane_id = a.tabs[a.active_tab].active_pane_id;
                if !a.close_pane(pane_id) {
                    if a.tabs.len() > 1 {
                        a.close_tab(a.active_tab);
                        update_tab_labels();
                    } else {
                        anyui::quit();
                        return;
                    }
                }
                a.update_pane_sizes();
                redraw();
                return;
            }
            0x13 => {
                // Ctrl+Shift+R: Rename tab
                show_rename_tab_dialog(a.win_id);
                return;
            }
            0x21 => {
                // Ctrl+Shift+F: Search
                a.search.active = true;
                a.search.query.clear();
                a.search.matches.clear();
                a.search.current_match = 0;
                redraw();
                return;
            }
            _ => {}
        }
    }

    // Ctrl+R: Reverse search in history
    if ke.ctrl() && !ke.shift() && char_val == 'r' as u32 {
        a.reverse_search.active = true;
        a.reverse_search.query.clear();
        a.reverse_search.result = None;
        redraw();
        return;
    }

    // Ctrl+,: Settings dialog
    if ke.ctrl() && !ke.shift() && char_val == ',' as u32 {
        open_settings_dialog(a.win_id);
        return;
    }

    // Ctrl+Plus / Ctrl+Minus: Font zoom (per pane)
    if ke.ctrl() && !ke.shift() {
        // Plus key (= on most keyboards, scancode 0x0D)
        if char_val == '+' as u32 || char_val == '=' as u32 || key_code == 0x0D {
            let new_size = a.active_font_size() + 1;
            a.set_font_size(new_size);
            redraw();
            return;
        }
        // Minus key (scancode 0x0C)
        if char_val == '-' as u32 || key_code == 0x0C {
            let new_size = a.active_font_size().saturating_sub(1);
            a.set_font_size(new_size);
            redraw();
            return;
        }
        // Ctrl+0: Reset font size
        if char_val == '0' as u32 {
            a.set_font_size(a.active_profile.font_size);
            redraw();
            return;
        }
    }

    // PageUp/PageDown: scroll in scrollback
    // Shift+PageUp/Down always scrolls (even with fg process), like xterm/GNOME Terminal.
    // Plain PageUp/Down scrolls only when no fg process is running.
    if key_code == KEY_PAGE_UP && !ke.ctrl() {
        if let Some(sess) = a.active_session_mut() {
            if ke.shift() || sess.fg_proc.is_none() {
                let scroll_amount = sess.buf.visible_rows.saturating_sub(1).max(1);
                sess.buf.scroll_up(scroll_amount);
                sess.dirty = true;
                redraw();
                return;
            }
        }
    }
    if key_code == KEY_PAGE_DOWN && !ke.ctrl() {
        if let Some(sess) = a.active_session_mut() {
            if ke.shift() || sess.fg_proc.is_none() {
                let scroll_amount = sess.buf.visible_rows.saturating_sub(1).max(1);
                sess.buf.scroll_down(scroll_amount);
                sess.dirty = true;
                redraw();
                return;
            }
        }
    }

    // Ctrl+Tab / Ctrl+Shift+Tab: switch tabs
    if ke.ctrl() && key_code == anyui::KEY_TAB {
        if ke.shift() {
            if a.active_tab > 0 {
                a.active_tab -= 1;
            } else {
                a.active_tab = a.tabs.len() - 1;
            }
        } else {
            a.active_tab = (a.active_tab + 1) % a.tabs.len();
        }
        let tab_bar = get_tab_bar();
        tab_bar.set_state(a.active_tab as u32);
        redraw();
        get_canvas().focus();
        return;
    }

    // Alt+Arrow: switch pane focus
    if ke.alt() {
        match key_code {
            anyui::KEY_LEFT | anyui::KEY_RIGHT | anyui::KEY_UP | anyui::KEY_DOWN => {
                let tab = &mut a.tabs[a.active_tab];
                let mut ids = Vec::new();
                tab.root.collect_pane_ids(&mut ids);
                if ids.len() > 1 {
                    let current_idx = ids
                        .iter()
                        .position(|&id| id == tab.active_pane_id)
                        .unwrap_or(0);
                    let new_idx = match key_code {
                        anyui::KEY_RIGHT | anyui::KEY_DOWN => (current_idx + 1) % ids.len(),
                        _ => {
                            if current_idx > 0 {
                                current_idx - 1
                            } else {
                                ids.len() - 1
                            }
                        }
                    };
                    tab.active_pane_id = ids[new_idx];
                    redraw();
                }
                return;
            }
            _ => {}
        }
    }

    // A modifier alone must leave the selection intact for Ctrl+C.
    if matches!(key_code, 0x1D | 0x2A | 0x36 | 0x38) && char_val == 0 {
        return;
    }
    if ke.ctrl() && matches!(char_val, 0x43 | 0x63) {
        if let Some(sess) = a.active_session_mut() {
            if let Some(sel) = &sess.selection {
                let text = extract_selected_text(&sess.buf, sel);
                if !text.is_empty() {
                    anyui::clipboard_set(&text);
                    return;
                }
            }
        }
        // Ctrl+Shift+C is copy only. Plain Ctrl+C interrupts below.
        if ke.shift() {
            return;
        }
    }

    // Clear selection on keyboard input
    if let Some(sess) = a.active_session_mut() {
        if sess.selection.is_some() {
            sess.selection = None;
            sess.dirty = true;
        }
    }

    // Reset cursor blink on keypress so cursor is always visible while typing
    a.cursor_blink_on = true;
    a.cursor_blink_elapsed = 0;

    // Forward to active session
    let pane_id = a.tabs[a.active_tab].active_pane_id;
    let should_continue =
        if let Some(sess) = a.tabs[a.active_tab].root.find_session_mut(pane_id) {
            handle_session_key(sess, key_code, char_val, mods)
        } else {
            true
        };

    if !should_continue {
        let pane_id = a.tabs[a.active_tab].active_pane_id;
        if !a.close_pane(pane_id) {
            if a.tabs.len() > 1 {
                a.close_tab(a.active_tab);
                update_tab_labels();
            } else {
                anyui::quit();
                return;
            }
        }
        a.update_pane_sizes();
    }
    if key_code == KEY_TAB && !ke.ctrl() {
        get_canvas().focus();
    }
    redraw();
}
