//! Titles of the tabs and the dialog that renames one.

use anyos_std::String;
use libanyui_client::Widget;
use libanyui_client as anyui;
use libterminal::*;

use crate::{app, get_tab_bar};
use crate::state::TerminalApp;

pub(crate) fn update_tab_labels() {
    set_tab_labels(app());
}

pub(crate) fn set_tab_labels(a: &TerminalApp) {
    let mut labels = String::new();
    for (i, tab) in a.tabs.iter().enumerate() {
        if i > 0 {
            labels.push('|');
        }
        labels.push_str(tab.caption());
    }
    let tab_bar = get_tab_bar();
    tab_bar.set_text(&labels);
    tab_bar.set_state(a.active_tab as u32);
}

/// Reconstruct a Window handle from a raw ID.
/// Safe because Window is a #[repr(transparent)] wrapper around a u32.
pub(crate) fn window_from_id(id: u32) -> anyui::Window {
    unsafe { core::mem::transmute(id) }
}

pub(crate) fn destroy_window(id: u32) {
    window_from_id(id).destroy();
}

pub(crate) fn show_rename_tab_dialog(win_id: u32) {
    let a = app();
    let current_title = a.tabs[a.active_tab].title.clone();

    let dlg = anyui::Window::new_with_flags(
        anyos_std::i18n::t("Rename Tab"),
        -1,
        -1,
        320,
        120,
        anyui::WIN_FLAG_NOT_RESIZABLE | anyui::WIN_FLAG_NO_MINIMIZE | anyui::WIN_FLAG_NO_MAXIMIZE,
    );
    dlg.set_modal(&window_from_id(win_id));

    let label = anyui::Label::new(anyos_std::i18n::t("New tab name:"));
    label.set_position(10, 10);
    label.set_size(300, 20);
    dlg.add(&label);

    let field = anyui::TextField::new();
    field.set_position(10, 36);
    field.set_size(300, 28);
    field.set_text(&current_title);
    field.select_all();
    dlg.add(&field);

    let btn_ok = anyui::Button::new("OK");
    btn_ok.set_position(140, 76);
    btn_ok.set_size(80, 28);
    dlg.add(&btn_ok);

    let btn_cancel = anyui::Button::new(anyos_std::i18n::t("Cancel"));
    btn_cancel.set_position(230, 76);
    btn_cancel.set_size(80, 28);
    dlg.add(&btn_cancel);

    let dlg_id = dlg.id();
    let field_id = field.id();

    let apply_rename = move || {
        let mut buf = [0u8; 256];
        let len = anyui::Control::from_id(field_id).get_text(&mut buf);
        if len > 0 && len != u32::MAX {
            if let Ok(name) = core::str::from_utf8(&buf[..len as usize]) {
                let name = name.trim();
                if !name.is_empty() {
                    let a = app();
                    a.tabs[a.active_tab].title = activity::caption(name);
                    a.tabs[a.active_tab].manual_title = true;
                    update_tab_labels();
                }
            }
        }
        destroy_window(dlg_id);
    };

    let apply = apply_rename.clone();
    btn_ok.on_click(move |_| {
        apply();
    });

    field.on_submit(move |_| {
        apply_rename();
    });

    btn_cancel.on_click(move |_| {
        destroy_window(dlg_id);
    });

    dlg.on_close(move |_| {
        destroy_window(dlg_id);
    });
}
