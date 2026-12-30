//! Programs of Linux, Windows and macOS that may start commands of anyOS with
//! `aos` without being asked again. The user can take that back here.
use crate::layout;
use alloc::string::String;
use anyos_std::{i18n::either as tr, permissions};
use libanyui_client as ui;
use ui::Widget;

/// Without such programs, the page does not mention them.
pub(super) fn build(panel: &ui::View) {
    // As much as the call gives at once
    let mut buf = alloc::vec![0u8; 64 * 1024];
    let complete = permissions::perm_list(&mut buf) >= permissions::perm_list(&mut []);
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    let list = core::str::from_utf8(&buf[..end]).unwrap_or("");
    let allowed: alloc::vec::Vec<(&str, &str)> = list.lines()
        .filter_map(|line| {
            let mut parts = line.split('\u{1f}');
            let (id, granted) = (parts.next()?, parts.next()?);
            let granted = u32::from_str_radix(granted, 16).ok()? & permissions::COMMANDS != 0;
            // The kernel made the identifier: a name, then a part of a digest.
            granted.then(|| (id, parts.next().unwrap_or_else(|| id.split("~~").next().unwrap_or(id))))
        })
        .collect();
    if allowed.is_empty() {
        return;
    }
    layout::section_title(panel, tr("May run anyOS commands (aos)", "Dürfen anyOS-Befehle ausführen (aos)"));
    let card = layout::build_auto_card(panel);
    for (n, (id, name)) in allowed.into_iter().enumerate() {
        let row = layout::build_setting_row(&card, &shortened(name), n == 0);
        row.set_tooltip(name);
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
    if !complete {
        layout::build_setting_row(&card, tr("There are more. Withdraw some to see them.", "Es gibt weitere. Nimm einige zurück, um sie zu sehen."), false);
    }
}

/// Place, name and arguments, as far as they fit beside the button
fn shortened(text: &str) -> String {
    match text.char_indices().nth(56) {
        Some((at, _)) => alloc::format!("{}…", &text[..at]),
        None => text.into(),
    }
}

fn withdraw(id: &str) -> bool {
    match permissions::perm_check(id, 0) {
        u32::MAX | permissions::COMMANDS => permissions::perm_delete(id),
        granted => permissions::perm_store(id, granted & !permissions::COMMANDS, 0),
    }
}
