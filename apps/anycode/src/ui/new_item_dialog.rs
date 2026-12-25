use anyos_std::i18n::t;
use libanyui_client as ui;
use ui::Widget;

use crate::logic::commands;

pub fn show() {
    let tc = ui::theme::colors();
    let project = crate::app().current_project.is_some();
    let win = ui::Window::new(t("New Item"), -1, -1, 396, if project { 362 } else { 178 });
    win.set_modal(&crate::app().main_window());
    let win_id = win.id();
    let content = ui::View::new();
    content.set_dock(ui::DOCK_FILL);
    content.set_color(tc.editor_bg);
    content.set_padding(14, 14, 14, 14);
    win.add(&content);

    let actions = ui::Card::new();
    actions.set_dock(ui::DOCK_TOP);
    actions.set_auto_size(true);
    actions.set_padding(0, 4, 0, 4);
    actions.set_color(tc.sidebar_bg);
    content.add(&actions);
    let entries = [
        ("file-plus", tc.accent, "Text File", "Ctrl+N"),
        ("apps", 0xFF38AD84, "Project", ""),
        ("notebook", 0xFF38AD84, "Notebook", ".ipynb"),
        ("database", tc.accent, "Database", ".db"),
        ("layout", tc.accent, "UI Form", ".Designer"),
        ("sitemap", 0xFFB084DE, "Storyboard", ".Storyboard"),
        ("plug", tc.success, "Connected Service", ""),
    ];
    // The items after them write into the active project's source tree.
    for (i, &(icon, color, name, hint)) in
        entries.iter().take(if project { 7 } else { 2 }).enumerate()
    {
        let row = super::welcome_tab::action(icon, color, t(name), &super::keys(hint));
        row.on_click_raw(activate, ((win_id as u64) << 32) | i as u64);
        actions.add(&row);
    }

    let cancel = ui::Button::new(t("Cancel"));
    cancel.set_dock(ui::DOCK_RIGHT);
    cancel.set_margin(0, 14, 2, 0);
    cancel.set_size(96, 32);
    cancel.set_color(tc.control_bg);
    content.add(&cancel);
    cancel.on_click(move |_| ui::Window::from_id(win_id).destroy());
    win.on_key_down(move |e| {
        if e.keycode == ui::KEY_ESCAPE {
            ui::Window::from_id(win_id).destroy();
        }
    });
}

extern "C" fn activate(_: u32, _: u32, data: u64) {
    ui::Window::from_id((data >> 32) as u32).destroy();
    match data as u32 {
        0 => commands::new_text_file(),
        1 => commands::show_new_project_dialog(),
        2 => commands::show_new_notebook_dialog(),
        3 => commands::show_new_database_dialog(),
        4 => commands::show_new_ui_form_dialog(),
        5 => commands::show_new_storyboard_dialog(),
        6 => commands::manage_connected_services(),
        _ => {}
    }
}
