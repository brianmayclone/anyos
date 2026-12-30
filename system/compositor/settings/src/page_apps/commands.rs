//! Programs of Linux, Windows and macOS that may start commands of anyOS with
//! `aos` without being asked again. The user can take that back here.
use crate::layout;
use alloc::string::String;
use anyos_std::{i18n::either as tr, permissions};
use libanyui_client as ui;
use ui::Widget;

/// Without such programs, the page does not mention them.
pub(super) fn build(panel: &ui::View) {
    let mut buf = alloc::vec![0u8; 32 * 1024];
    permissions::perm_list(&mut buf);
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    let list = core::str::from_utf8(&buf[..end]).unwrap_or("");
    let allowed: alloc::vec::Vec<&str> = list.lines()
        .filter_map(|line| line.split_once('\u{1f}'))
        .filter(|(_, granted)| u32::from_str_radix(granted, 16).is_ok_and(|bits| bits & permissions::COMMANDS != 0))
        .map(|(id, _)| id)
        .collect();
    if allowed.is_empty() {
        return;
    }
    layout::section_title(panel, tr("May run anyOS commands (aos)", "Dürfen anyOS-Befehle ausführen (aos)"));
    let card = layout::build_auto_card(panel);
    for (n, id) in allowed.into_iter().enumerate() {
        // The kernel made the identifier: a name, then a part of a digest.
        let name = id.split("~~").next().unwrap_or(id);
        let row = layout::build_setting_row(&card, name, n == 0);
        let button = ui::IconButton::new(tr("Withdraw", "Zurücknehmen"));
        button.set_dock(ui::DOCK_RIGHT);
        button.set_size(130, 28);
        button.set_margin(4, 8, 0, 8);
        let id = String::from(id);
        button.on_click(move |event| {
            if withdraw(&id) {
                let button = ui::Control::from_id(event.id);
                button.set_text(tr("Withdrawn", "Zurückgenommen"));
                button.set_enabled(false);
            } else {
                ui::show_notification(tr("Apps", "Apps"), tr("Could not save your settings.", "Die Einstellung ließ sich nicht speichern."), None, 3500);
            }
        });
        row.add(&button);
    }
}

fn withdraw(id: &str) -> bool {
    match permissions::perm_check(id, 0) {
        u32::MAX | permissions::COMMANDS => permissions::perm_delete(id),
        granted => permissions::perm_store(id, granted & !permissions::COMMANDS, 0),
    }
}
