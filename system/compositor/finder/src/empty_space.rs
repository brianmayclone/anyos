//! The free area of a folder: deselecting, its menu and new folders.
use super::{app, get_selected_indices, i18n, refresh_with, refuse_read_only, selection_shown, start_rename, ui, update_context_menu};
use anyos_std::{fs, String};
use libfiles::transfers;

pub const MENU: &str = "New Folder|Paste";

/// The icon view is made of a scroll area and the panel with the icons.
pub fn attach(area: &ui::Control, menu: &ui::ContextMenu) {
    area.on_click_raw(clicked, 0);
    area.on_context_menu_raw(clicked, 0);
    area.set_context_menu(menu);
}

extern "C" fn clicked(_: u32, _: u32, _: u64) {
    super::icon_clear_selection();
    app().grid.set_selected_row(u32::MAX);
    update_context_menu();
    selection_shown();
}

/// Create a folder with a free name here and offer to name it.
pub fn new_folder() {
    let s = app();
    if s.rename_active || s.copying.is_some() || refuse_read_only(&s.cwd) {
        return;
    }
    let path = transfers::available(s.cwd.trim_end_matches('/'), i18n::t("New Folder"));
    let Some(path) = path.filter(|path| fs::mkdir(path) == 0) else {
        ui::MessageBox::show(ui::MessageBoxType::Warning, i18n::t("Could not create folder."), None);
        return;
    };
    refresh_with(&[String::from(path.rsplit('/').next().unwrap_or(""))]);
    if let [index] = get_selected_indices()[..] {
        start_rename(index);
    }
}
