// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The menu and the keys.

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::t;
use libanyui_client as anyui;
use anyui::{MenuBarBuilder, RichProp, Widget, MENU_FLAG_DISABLED};

use crate::{app, dialogs, file};

const NEW: u32 = 1;
const OPEN: u32 = 2;
const SAVE: u32 = 3;
const SAVE_AS: u32 = 4;
const PRINT: u32 = 5;
const QUIT: u32 = 6;
const UNDO: u32 = 10;
const REDO: u32 = 11;
const CUT: u32 = 12;
const COPY: u32 = 13;
const PASTE: u32 = 14;
const PASTE_PLAIN: u32 = 15;
const SELECT_ALL: u32 = 16;
const FIND: u32 = 17;
const REPLACE: u32 = 18;
const PICTURE: u32 = 20;
const TABLE: u32 = 21;
const LINK: u32 = 22;
const PAGE_BREAK: u32 = 23;
const ADD_ROW: u32 = 24;
const DELETE_ROW: u32 = 25;
const DELETE_TABLE: u32 = 26;
const SPACING: u32 = 30;
const INDENT: u32 = 31;
const OUTDENT: u32 = 32;
const SUPER: u32 = 33;
const SUB: u32 = 34;
const CLEAR: u32 = 35;
const MAKE_PLAIN: u32 = 36;
const MAKE_RICH: u32 = 37;
const BOLD: u32 = 38;
const ITALIC: u32 = 39;
const UNDERLINE: u32 = 40;
const STRIKE: u32 = 50;
const COLOR: u32 = 51;
const BACKGROUND: u32 = 52;
/// `Align` 0 to 3
const ALIGN: [(u32, &str); 4] = [(60, "Align left"), (61, "Center"), (62, "Align right"), (63, "Justify")];
/// The kinds of lists that the bar does not have, from `List` 3 on.
const LISTS: [(u32, &str); 4] = [(43, "a, b, c"), (44, "A, B, C"), (45, "i, ii, iii"), (46, "I, II, III")];

const BULLETS: u32 = 41;
const NUMBERS: u32 = 42;

/// Everything that a text file cannot have.
const RICH: [u32; 22] =
    [STRIKE, COLOR, BACKGROUND, BULLETS, NUMBERS, MAKE_PLAIN, BOLD, ITALIC, UNDERLINE, PICTURE, TABLE, LINK, PAGE_BREAK, ADD_ROW, DELETE_ROW, DELETE_TABLE, SPACING, INDENT, OUTDENT, SUPER, SUB, CLEAR];

/// The names of the keys in the language of the user.
fn keys(combination: &str) -> String {
    combination.split('+').map(t).collect::<Vec<_>>().join("+")
}

pub fn build_menu() {
    let mut builder = MenuBarBuilder::new()
        .menu(t("File"))
        .item_with_keys(NEW, t("New"), &keys("Ctrl+N"), 0)
        .item_with_keys(OPEN, t("Open..."), &keys("Ctrl+O"), 0)
        .separator()
        .item_with_keys(SAVE, t("Save"), &keys("Ctrl+S"), 0)
        .item_with_keys(SAVE_AS, t("Save As..."), &keys("Ctrl+Shift+S"), 0)
        .separator()
        .item_with_keys(PRINT, t("Print…"), &keys("Ctrl+P"), 0)
        .separator()
        .item(QUIT, t("Quit"), 0)
        .end_menu()
        .menu(t("Edit"))
        .item_with_keys(UNDO, t("Undo"), &keys("Ctrl+Z"), 0)
        .item_with_keys(REDO, t("Redo"), &keys("Ctrl+Y"), 0)
        .separator()
        .item_with_keys(CUT, t("Cut"), &keys("Ctrl+X"), 0)
        .item_with_keys(COPY, t("Copy"), &keys("Ctrl+C"), 0)
        .item_with_keys(PASTE, t("Paste"), &keys("Ctrl+V"), 0)
        .item_with_keys(PASTE_PLAIN, t("Paste without Formatting"), &keys("Ctrl+Shift+V"), 0)
        .separator()
        .item_with_keys(SELECT_ALL, t("Select All"), &keys("Ctrl+A"), 0)
        .separator()
        .item_with_keys(FIND, t("Find"), &keys("Ctrl+F"), 0)
        .item_with_keys(REPLACE, t("Replace"), &keys("Ctrl+H"), 0)
        .end_menu()
        .menu(t("Insert"))
        .item(PICTURE, t("Image..."), 0)
        .item(TABLE, t("Table..."), 0)
        .item_with_keys(LINK, t("Link..."), &keys("Ctrl+K"), 0)
        .item(PAGE_BREAK, t("Page Break"), 0)
        .separator()
        .item(ADD_ROW, t("Add Table Row"), 0)
        .item(DELETE_ROW, t("Delete Table Row"), 0)
        .item(DELETE_TABLE, t("Delete Table"), 0)
        .end_menu()
        .menu(t("Format"))
        .item_with_keys(BOLD, t("Bold"), &keys("Ctrl+B"), 0)
        .item_with_keys(ITALIC, t("Italic"), &keys("Ctrl+I"), 0)
        .item_with_keys(UNDERLINE, t("Underline"), &keys("Ctrl+U"), 0)
        .item(STRIKE, t("Strikethrough"), 0)
        .item(SUPER, t("Superscript"), 0)
        .item(SUB, t("Subscript"), 0)
        .separator()
        .item(COLOR, t("Text color"), 0)
        .item(BACKGROUND, t("Background color"), 0)
        .separator()
        .item(CLEAR, t("Clear formatting"), 0)
        .item(MAKE_PLAIN, t("Make Plain Text"), 0)
        .item(MAKE_RICH, t("Make Formatted Text"), MENU_FLAG_DISABLED)
        .end_menu()
        .menu(t("Paragraph"));
    for (id, name) in ALIGN {
        builder = builder.item(id, t(name), 0);
    }
    builder = builder
        .separator()
        .item(SPACING, t("Spacing..."), 0)
        .item(INDENT, t("Increase indent"), 0)
        .item(OUTDENT, t("Decrease indent"), 0)
        .separator()
        .item(BULLETS, t("Bulleted list"), 0)
        .item(NUMBERS, t("Numbered list"), 0);
    for (id, name) in LISTS {
        builder = builder.item(id, &alloc::format!("{} {name}", t("List")), 0);
    }
    let mut builder = builder.end_menu();
    let menu = anyui::MenuBar::set(app().win.id(), builder.build());
    menu.on_item(|e| run(e.item_id));
    app().menu.replace(Some(menu));
}

pub fn update_menu() {
    let plain = app().file.borrow().plain.is_some();
    if let Some(menu) = &*app().menu.borrow() {
        for id in RICH.into_iter().chain(LISTS.map(|(id, _)| id)).chain(ALIGN.map(|(id, _)| id)) {
            menu.update_item(id, if plain { MENU_FLAG_DISABLED } else { 0 });
        }
        menu.update_item(MAKE_RICH, if plain { 0 } else { MENU_FLAG_DISABLED });
    }
}

/// After a command that changed the text or its formatting.
pub fn done() {
    crate::update();
    app().editor.focus();
}

fn run(id: u32) {
    let s = app();
    let editor = s.editor;
    let indent = |by: i32| {
        let level = editor.prop(RichProp::Indent) + by;
        editor.set_prop(RichProp::Indent, level.max(0) as u32);
    };
    match id {
        NEW => return file::new(),
        OPEN => return file::choose(),
        SAVE => return file::save(),
        SAVE_AS => return file::save_as(),
        PRINT => return file::print(),
        QUIT => return file::unless_unsaved(anyui::quit),
        FIND => return s.find.open(false),
        REPLACE => return s.find.open(true),
        PICTURE => return dialogs::picture(),
        TABLE => return dialogs::table(),
        LINK => return dialogs::link(),
        COLOR => return dialogs::color(RichProp::Color),
        BACKGROUND => return dialogs::color(RichProp::Background),
        SPACING => return dialogs::spacing(),
        MAKE_PLAIN | MAKE_RICH => return file::convert(),
        UNDO => drop(editor.undo()),
        REDO => drop(editor.redo()),
        CUT => drop(editor.cut()),
        COPY => drop(editor.copy()),
        PASTE => drop(editor.paste()),
        PASTE_PLAIN => drop(editor.paste_plain()),
        SELECT_ALL => editor.select_all(),
        PAGE_BREAK => drop(editor.insert_page_break()),
        ADD_ROW => drop(editor.add_row()),
        DELETE_ROW => drop(editor.delete_row()),
        DELETE_TABLE => drop(editor.delete_table()),
        INDENT => indent(1),
        OUTDENT => indent(-1),
        BOLD => editor.toggle(RichProp::Bold),
        ITALIC => editor.toggle(RichProp::Italic),
        UNDERLINE => editor.toggle(RichProp::Underline),
        STRIKE => editor.toggle(RichProp::Strike),
        SUPER => editor.toggle(RichProp::Super),
        SUB => editor.toggle(RichProp::Sub),
        CLEAR => editor.clear_formatting(),
        BULLETS..=46 => {
            let kind = id - 40;
            let on = editor.prop(RichProp::List) == kind as i32;
            editor.set_prop(RichProp::List, if on { 0 } else { kind });
        }
        60..=63 => editor.set_prop(RichProp::Align, id - 60),
        _ => {}
    }
    done();
}

/// Keys that the editor does not use itself.
pub fn key(e: &anyui::KeyEvent) {
    if app().find.handle_key(e) || !e.ctrl() || e.alt() {
        return;
    }
    match ((e.char_code as u8).to_ascii_lowercase(), e.shift()) {
        (b'n', false) => run(NEW),
        (b'o', false) => run(OPEN),
        (b's', false) => run(SAVE),
        (b's', true) => run(SAVE_AS),
        (b'p', false) => run(PRINT),
        (b'k', false) if app().file.borrow().plain.is_none() => run(LINK),
        _ => {}
    }
}
