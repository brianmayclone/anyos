// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! PDF files. They have a bar and menus of their own, `libpdfdesk` brings them.

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::t;
use libanyui_client as ui;
use libpages::Paged;
use libpdfdesk::{keys, Desk, PdfPages, ADD_FILE, EXTRACT, SIDEBAR};
use ui::{FilePanel, KeyEvent, Widget};

use crate::commands::{self as c, zoom_to};
use crate::dialogs::complain;
use crate::files::File;
use crate::{app, HOST};

pub const DESK: Desk = Desk {
    host: HOST,
    bar: || &mut app().pdf_bar,
    pdf: || {
        let a = app();
        Some((&mut a.view, a.pdf.as_mut()?))
    },
    path: || app().file.path.clone(),
    run: c::run,
};

/// In front of the tools.
pub const BUTTONS: &[(u32, &str, &str)] = &[
    (SIDEBAR, "layout-sidebar", "Pages"),
    (c::OPEN, "folder-open", "Open (Ctrl+O)"),
    (c::SAVE, "device-floppy", "Save (Ctrl+S)"),
    (0, "", ""),
];

pub fn is_pdf(data: &[u8]) -> bool {
    data[..data.len().min(1024)].windows(5).any(|part| part == b"%PDF-")
}

pub fn menu() -> ui::MenuBarBuilder {
    let files = ui::MenuBarBuilder::new()
        .menu(t("File"))
        .item_with_keys(c::NEW, t("New"), &keys("Ctrl+N"), 0)
        .item_with_keys(c::OPEN, t("Open..."), &keys("Ctrl+O"), 0)
        .separator()
        .item_with_keys(c::SAVE, t("Save"), &keys("Ctrl+S"), 0)
        .item_with_keys(c::SAVE_AS, t("Save As..."), &keys("Ctrl+Shift+S"), 0)
        .separator()
        .item(ADD_FILE, t("Add pages from a file…"), 0)
        .item(EXTRACT, t("Save pages as a new file…"), 0)
        .separator()
        .item_with_keys(c::PRINT, t("Print…"), &keys("Ctrl+P"), 0)
        .separator()
        .item_with_keys(c::QUIT, t("Quit"), &keys("Ctrl+Q"), 0)
        .end_menu();
    libpdfdesk::menus(files)
}

pub fn open(path: String, data: Vec<u8>) {
    let pdf = match Desk::read(data) {
        Ok(pdf) => pdf,
        Err(refused) => return complain(refused.text()),
    };
    let a = app();
    c::forget_copy();
    a.find.close();
    a.file = File::at(path);
    let pdf = a.pdf.insert(pdf);
    a.pdf_bar.opened();
    a.view.opened(pdf);
    crate::dress();
    zoom_to(libpages::Zoom::Width);
    app().view.main.scroll_to(0, 0);
    show_state();
}

/// Greys out what is not possible and marks what is on.
pub fn show_state() {
    let a = app();
    let Some(pdf) = &a.pdf else { return };
    // What is still being written counts too.
    let on = a.view.has_field() || pdf.is_changed() || a.file.path.is_empty();
    a.menu.update_item(c::SAVE, if on { 0 } else { ui::MENU_FLAG_DISABLED });
    a.pdf_bar.enable(c::SAVE, on);
    DESK.show_state(&a.menu);
}

/// Commands of the program that a PDF file has too. False if it has not.
pub fn has(id: u32) -> bool {
    matches!(id, c::NEW | c::OPEN | c::SAVE | c::SAVE_AS | c::PRINT | c::QUIT)
}

pub fn key(e: &KeyEvent) {
    match c::of_key(e, false).filter(|id| has(*id)) {
        Some(id) => c::run(id),
        None => {
            DESK.key(e);
        }
    }
}

/// `then` runs only after the file is safe.
pub fn save(new_place: bool, then: impl FnOnce()) {
    let a = app();
    let Some(pdf) = &mut a.pdf else { return };
    let mut path = a.file.path.clone();
    if new_place || path.is_empty() {
        let name = a.file.name();
        let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
        let panel = FilePanel {
            owner: a.win.id(), save: true, files: true, name: &name, folder,
            types: &[("PDF", "pdf")], first_type: 1, complete: true, ..Default::default()
        };
        let Some(chosen) = panel.run().pop() else { return app().focus() };
        path = chosen;
    } else if !pdf.is_changed() {
        return then();
    }
    let Ok(data) = pdf.save() else {
        return complain(t("The changes could not be written. The file was not changed."));
    };
    // The old file stays until the new one is complete.
    if let Err(error) = anyos_std::fs::write_bytes(&path, &data) {
        return complain(t(error.save_message()));
    }
    pdf.mark_saved();
    a.file.path = path;
    a.titled = None;
    show_state();
    a.focus();
    then();
}

/// The file for the printer. `range` counts from 1.
pub fn printed(range: Option<(u32, u32)>) -> Option<Vec<u8>> {
    let pdf = app().pdf.as_ref()?;
    match range {
        None => pdf.save().ok(),
        Some((first, last)) => {
            let pages: Vec<usize> = (first.max(1) as usize - 1..(last as usize).min(pdf.pages())).collect();
            pdf.extract(&pages)
        }
    }
}
