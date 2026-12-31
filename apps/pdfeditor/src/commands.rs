//! Commands for files. All others are in `libpdfdesk`.
use crate::{app, changed, files, ui, DESK};
use anyos_std::i18n::t;
use libpdfdesk::{keys, ADD_FILE, EXTRACT, SIDEBAR};

pub const OPEN: u32 = 1;
const SAVE: u32 = 2;
const SAVE_AS: u32 = 3;
const PRINT: u32 = 6;
const QUIT: u32 = 7;

/// In front of the tools.
pub const BUTTONS: &[(u32, &str, &str)] = &[
    (SIDEBAR, "layout-sidebar", "Page thumbnails"),
    (OPEN, "folder-open", "Open (Ctrl+O)"),
    (SAVE, "device-floppy", "Save (Ctrl+S)"),
    (0, "", ""),
];

pub fn menu() -> ui::MenuBarBuilder {
    let files = ui::MenuBarBuilder::new()
        .menu(t("File"))
        .item_with_keys(OPEN, t("Open..."), &keys("Ctrl+O"), 0)
        .item_with_keys(SAVE, t("Save"), &keys("Ctrl+S"), 0)
        .item_with_keys(SAVE_AS, t("Save as…"), &keys("Ctrl+Shift+S"), 0)
        .separator()
        .item(ADD_FILE, t("Add pages from a file…"), 0)
        .item(EXTRACT, t("Save pages as a new file…"), 0)
        .separator()
        .item_with_keys(PRINT, t("Print…"), &keys("Ctrl+P"), 0)
        .separator()
        .item_with_keys(QUIT, t("Quit"), &keys("Ctrl+Q"), 0)
        .end_menu();
    libpdfdesk::menus(files)
}

pub fn connect() {
    let a = app();
    a.menu.on_item(|e| run(e.item_id));
    a.win.on_close_request(|_| run(QUIT));
    a.win.on_theme_changed(|_| {
        app().view.theme_changed();
        changed();
    });
    a.win.on_key_down(|key| {
        let letter = char::from_u32(key.char_code).unwrap_or('\0').to_ascii_lowercase();
        let command = match (letter, key.shift()) {
            _ if !key.ctrl() || key.alt() => 0,
            ('o', _) => OPEN,
            ('s', false) => SAVE,
            ('s', true) => SAVE_AS,
            ('p', _) => PRINT,
            ('q', _) => QUIT,
            _ => 0,
        };
        if command == 0 {
            DESK.key(key);
        } else if enabled(command) {
            run(command);
        }
    });
}

fn enabled(id: u32) -> bool {
    match (&app().doc, id) {
        (_, OPEN | QUIT) => true,
        // What is still being written counts too.
        (Some(doc), SAVE) => app().view.has_field() || doc.pdf.is_changed() || doc.path.is_empty(),
        (doc, _) => doc.is_some(),
    }
}

/// Greys out what is not possible and marks what is on.
pub fn show_state() {
    let a = app();
    for id in [SAVE, SAVE_AS, PRINT] {
        a.menu.update_item(id, if enabled(id) { 0 } else { ui::MENU_FLAG_DISABLED });
    }
    a.bar.enable(SAVE, enabled(SAVE));
    DESK.show_state(&a.menu);
}

pub fn run(id: u32) {
    if DESK.run(id) || !DESK.finish(id) || !enabled(id) {
        return;
    }
    match id {
        OPEN => files::leave(files::open_dialog),
        SAVE => files::save(),
        SAVE_AS => {
            files::save_as();
        }
        PRINT => files::print(),
        QUIT => files::leave(ui::quit),
        _ => {}
    }
}
