//! The question before changes are lost.
use crate::{app, files, ui};
use anyos_std::i18n::t;
use libpdfdesk::dialog::{button, label, window};
use ui::Widget;

pub fn unsaved(name: &str, then: fn()) {
    let tc = ui::theme::colors();
    let (win, panel) = window(&app().win, t("Unsaved Changes"), 428, 148);
    let id = win.id();
    label(&panel, t("Save changes before closing?"), 18, 388, 17, tc.text);
    label(&panel, name, 50, 388, 13, tc.text_secondary);
    let close = move || ui::Window::from_id(id).destroy();
    button(&panel, t("Discard"), 20, 96, tc.control_bg).on_click(move |_| {
        close();
        then();
    });
    button(&panel, t("Cancel"), 150, 96, tc.control_bg).on_click(move |_| close());
    let save = move || {
        close();
        files::save();
        // After an error or without a place the file stays open.
        if app().doc.as_ref().is_some_and(|d| !d.pdf.is_changed()) {
            then();
        }
    };
    button(&panel, t("Save"), 284, 96, tc.accent).on_click(move |_| save());
    win.on_key_down(move |e| match e.keycode {
        ui::KEY_ESCAPE => close(),
        ui::KEY_ENTER => save(),
        _ => {}
    });
}
