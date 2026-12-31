//! The name of the computer and the window that changes it.
use anyos_std::{i18n::t, sys, String};
use libanyui_client as ui;
use ui::Widget;

use crate::{layout, types::BuiltinId};

/// As the system has it, not as somebody typed it.
fn current() -> String {
    let mut name = [0u8; 64];
    let len = sys::get_hostname(&mut name) as usize;
    let name = name.get(..len).and_then(|n| core::str::from_utf8(n).ok());
    name.filter(|n| !n.is_empty()).unwrap_or(t("anyOS Computer")).into()
}

pub fn build_card(panel: &ui::View) {
    let card = layout::build_auto_card(panel);
    let row = layout::build_setting_row(&card, t("Hostname"), true);

    let name = ui::Label::new(&current());
    name.set_position(196, 12);
    name.set_size(200, 20);
    name.set_text_color(layout::text_dim());
    name.set_font_size(13);
    row.add(&name);

    let rename = ui::Button::new(t("Rename..."));
    rename.set_dock(ui::DOCK_RIGHT);
    rename.set_margin(8, 8, 0, 8);
    rename.set_size(90, 28);
    rename.on_click(|_| open());
    row.add(&rename);
}

fn open() {
    let win = ui::Window::new(t("Rename Computer"), -1, -1, 380, 170);
    let root = ui::View::new();
    root.set_dock(ui::DOCK_FILL);
    root.set_color(layout::bg());

    let text = ui::Label::new(t("Enter a new name for this computer:"));
    text.set_dock(ui::DOCK_TOP);
    text.set_size(340, 24);
    text.set_font_size(13);
    text.set_text_color(layout::text());
    text.set_margin(20, 20, 20, 0);
    root.add(&text);

    let field = ui::TextField::new();
    field.set_dock(ui::DOCK_TOP);
    field.set_size(340, 28);
    field.set_margin(20, 8, 20, 0);
    field.set_max_length(63);
    field.set_text(&current());
    root.add(&field);

    let buttons = ui::View::new();
    buttons.set_dock(ui::DOCK_BOTTOM);
    buttons.set_size(340, 28);
    buttons.set_margin(20, 0, 20, 20);
    let button = |label: &str| {
        let b = ui::Button::new(label);
        b.set_dock(ui::DOCK_RIGHT);
        b.set_margin(8, 0, 0, 0);
        b.set_size(90, 28);
        buttons.add(&b);
        b
    };
    // The first one docked to the right is outermost.
    let rename = button(t("Rename"));
    rename.set_color(layout::accent());
    let cancel = button(t("Cancel"));
    root.add(&buttons);
    win.add(&root);

    rename.on_click(move |_| save(win, field, rename));
    field.on_submit(move |_| save(win, field, rename));
    cancel.on_click(move |_| win.destroy());
    win.on_close(move |_| win.destroy());
    field.focus();
    field.select_all();
}

fn save(win: ui::Window, field: ui::TextField, rename: ui::Button) {
    let mut typed = [0u8; 256];
    let len = field.get_text(&mut typed) as usize;
    let name = typed.get(..len).and_then(|n| core::str::from_utf8(n).ok()).unwrap_or("").trim();
    if !libconf_schema::computer::valid(name) {
        let text = t("Use 1 to 63 letters (A to Z), digits and hyphens. The name cannot start or end with a hyphen.");
        ui::MessageBox::show(ui::MessageBoxType::Alert, text, None);
        return;
    }
    if name == current() {
        return win.destroy();
    }
    rename.set_enabled(false);
    crate::change::apply(&anyos_std::format!("computer-name {name}"), move |result| match result {
        Ok(()) => {
            win.destroy();
            crate::refresh_page(BuiltinId::General);
        }
        Err(text) => {
            rename.set_enabled(true);
            ui::MessageBox::show(ui::MessageBoxType::Alert, t(&text), None);
        }
    });
}
