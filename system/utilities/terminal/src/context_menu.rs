//! The menu of the right mouse button.

use libanyui_client as anyui;

use crate::{app, get_canvas, redraw};
use crate::foreground::paste;
use crate::selection::extract_selected_text;
use crate::settings::open_settings_dialog;
use crate::tab_labels::{show_rename_tab_dialog, update_tab_labels};

pub(crate) const ITEMS: &str = "Copy|Paste|-|Split horizontally|Split vertically|Close pane|-|New Tab|Close Tab|Rename Tab|-|Find|Larger text|Smaller text|-|Settings";

/// The numbers follow the order of `ITEMS`, separators included.
pub(crate) fn chosen(e: &anyui::SelectionChangedEvent) {
    let a = app();
    match e.index {
        0 => {
            // Kopieren
            if let Some(sess) = a.active_session_mut() {
                if let Some(ref sel) = sess.selection {
                    let text = extract_selected_text(&sess.buf, sel);
                    if !text.is_empty() {
                        anyui::clipboard_set(&text);
                    }
                }
            }
        }
        1 => {
            // Einfuegen
            if let Some(sess) = a.active_session_mut() {
                paste(sess);
            }
            redraw();
        }
        3 => {
            // Split horizontal
            a.split_horizontal();
            a.update_pane_sizes();
            redraw();
        }
        4 => {
            // Split vertical
            a.split_vertical();
            a.update_pane_sizes();
            redraw();
        }
        5 => {
            // Close pane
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
        }
        7 => {
            // New tab
            a.new_tab();
            a.update_pane_sizes();
            update_tab_labels();
            redraw();
            get_canvas().focus();
        }
        8 => {
            // Close tab
            if a.tabs.len() > 1 {
                a.close_tab(a.active_tab);
                a.update_pane_sizes();
                update_tab_labels();
                redraw();
                get_canvas().focus();
            } else {
                anyui::quit();
            }
        }
        9 => {
            // Rename tab
            show_rename_tab_dialog(a.win_id);
        }
        11 => {
            // Search
            a.search.active = true;
            a.search.query.clear();
            a.search.matches.clear();
            redraw();
        }
        12 => {
            // Font +
            let new_size = a.active_font_size() + 1;
            a.set_font_size(new_size);
            redraw();
        }
        13 => {
            // Font -
            let new_size = a.active_font_size().saturating_sub(1);
            a.set_font_size(new_size);
            redraw();
        }
        15 => {
            // Einstellungen
            open_settings_dialog(a.win_id);
        }
        _ => {}
    }
}
