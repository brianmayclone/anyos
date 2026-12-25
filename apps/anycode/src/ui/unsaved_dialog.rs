//! Shared close, quit and workspace-switch confirmation.
use crate::{app, logic::{commands, debugging, webviews}, util::path};
use alloc::vec::Vec;
use anyos_std::i18n::t;
use super::notebook_view;
use libanyui_client as ui;
use ui::Widget;

// Window callbacks can outlive a tab. Verify the identities and versions again
// before discarding anything, even when the editor window regained focus.
fn modified(only: Option<usize>) -> Vec<(u32, u32)> {
    let s = app();
    s.file_mgr
        .files
        .iter()
        .enumerate()
        .filter_map(|(i, f)| {
            if !f.modified || only.is_some_and(|one| one != i) {
                return None;
            }
            let id = match webviews::identity(&f.path) {
                Some(page) => page,
                None if notebook_view::of_file(&f.path).is_some() => notebook_view::of_file(&f.path)?.identity(),
                None => s.editor_view.editor_widget(i)?.id(),
            };
            Some((id, f.version))
        })
        .collect()
}

pub fn before(only: Option<usize>, done: impl Fn() + Clone + 'static) {
    let pending = modified(only);
    if pending.is_empty() {
        done();
        return;
    }
    let tc = ui::theme::colors();
    let win = ui::Window::new(t("Unsaved Changes"), -1, -1, 428, 148);
    win.set_modal(&crate::app().main_window());
    let id = win.id();
    let panel = ui::View::new();
    panel.set_dock(ui::DOCK_FILL);
    panel.set_color(tc.editor_bg);
    win.add(&panel);

    let title = ui::Label::new(t("Save changes before closing?"));
    title.set_position(20, 18);
    title.set_size(388, 26);
    title.set_font_size(17);
    title.set_text_color(tc.text);
    panel.add(&title);
    let detail = ui::Label::new(match only {
        Some(i) => webviews::title(&app().file_mgr.files[i].path)
            .unwrap_or_else(|| path::basename(&app().file_mgr.files[i].path)),
        None => t("Unsaved changes will be lost if you discard them."),
    });
    detail.set_position(20, 50);
    detail.set_size(388, 24);
    detail.set_text_color(tc.text_secondary);
    panel.add(&detail);
    let button = |label: &str, x, color| {
        let b = ui::Button::new(t(label));
        b.set_color(color);
        b.set_position(x, 96);
        b.set_size(124, 32);
        panel.add(&b);
        b
    };
    let discard = button("Discard", 20, tc.control_bg);
    let cancel = button("Cancel", 150, tc.control_bg);
    let save = button(
        if only.is_some() { "Save" } else { "Save All" },
        284,
        tc.accent,
    );
    cancel.on_click(move |_| ui::Window::from_id(id).destroy());
    win.on_key_down(move |e| {
        if e.keycode == ui::KEY_ESCAPE {
            ui::Window::from_id(id).destroy();
        }
    });
    let accepted = done.clone();
    let unchanged = move || modified(only) == pending;
    let check = unchanged.clone();
    discard.on_click(move |_| {
        ui::Window::from_id(id).destroy();
        if check() {
            for (i, file) in app().file_mgr.files.iter().enumerate() {
                if file.modified && only.is_none_or(|one| one == i) {
                    debugging::text_discarded(&file.path);
                }
            }
            accepted();
        }
    });
    save.on_click(move |_| {
        ui::Window::from_id(id).destroy();
        if !unchanged() {
            return;
        }
        if let Some(i) = only {
            commands::save_tab(i);
        } else {
            commands::save_all();
        }
        // Cancelling Save As or encountering a write error keeps the tabs.
        if modified(only).is_empty() {
            done();
            return;
        }
        // Extensions save on their own and take a moment.
        let done = done.clone();
        webviews::when_saved(move || {
            if modified(only).is_empty() {
                done();
            }
        });
    });
}
