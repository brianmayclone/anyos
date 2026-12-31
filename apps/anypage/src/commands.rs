// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The menu, and what each command does.

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::t;
use libanyui_client as ui;
use libdocument::edit::Place;
use libdocument::length::Length;
use libdocument::*;
use libpages::Zoom;
use ui::{MenuBarBuilder, MENU_FLAG_DISABLED};

use crate::{app, changed, dialogs, files, refresh};

macro_rules! numbered { ($($name:ident)*) => { numbered!(@ 1u32, $($name)*); }; (@ $n:expr, $first:ident $($rest:ident)*) => { pub const $first: u32 = $n; numbered!(@ $n + 1, $($rest)*); }; (@ $n:expr,) => {}; }

numbered! {
    NEW OPEN SAVE SAVE_AS EXPORT PRINT QUIT
    UNDO REDO CUT COPY PASTE PASTE_PLAIN DELETE SELECT_ALL FIND REPLACE
    PICTURE TABLE LINK PAGE_BREAK FOOTNOTE HEADER FOOTER PAGE_NUMBER
    BOLD ITALIC UNDERLINE STRIKE SUPER SUB PLAIN
    LEFT CENTRE RIGHT JUSTIFY INDENT OUTDENT BULLETS NUMBERS
    ROW_ABOVE ROW_BELOW COLUMN_LEFT COLUMN_RIGHT DELETE_ROW DELETE_COLUMN DELETE_TABLE
    INSPECTOR THUMBS ZOOM_IN ZOOM_OUT FULL_SIZE FIT_WIDTH FIT_PAGE
}

const IN_TABLE: [u32; 7] = [ROW_ABOVE, ROW_BELOW, COLUMN_LEFT, COLUMN_RIGHT, DELETE_ROW, DELETE_COLUMN, DELETE_TABLE];

/// The names of the keys in the language of the user.
fn keys(combination: &str) -> String {
    combination.split('+').map(t).collect::<Vec<_>>().join("+")
}

pub fn menu(win: &ui::Window) -> ui::MenuBar {
    /// Title, then commands with name and keys. An empty name is a separator.
    type Menu = (&'static str, &'static [(u32, &'static str, &'static str)]);
    const LINE: (u32, &str, &str) = (0, "", "");
    const MENUS: [Menu; 6] = [
        ("File", &[(NEW, "New", "Ctrl+N"), (OPEN, "Open...", "Ctrl+O"), LINE, (SAVE, "Save", "Ctrl+S"), (SAVE_AS, "Save As...", "Ctrl+Shift+S"),
            (EXPORT, "Export as PDF...", ""), LINE, (PRINT, "Print…", "Ctrl+P"), LINE, (QUIT, "Quit", "Ctrl+Q")]),
        ("Edit", &[(UNDO, "Undo", "Ctrl+Z"), (REDO, "Redo", "Ctrl+Y"), LINE, (CUT, "Cut", "Ctrl+X"), (COPY, "Copy", "Ctrl+C"), (PASTE, "Paste", "Ctrl+V"),
            (PASTE_PLAIN, "Paste without Formatting", "Ctrl+Shift+V"), (DELETE, "Delete", ""), LINE, (SELECT_ALL, "Select All", "Ctrl+A"), LINE,
            (FIND, "Find", "Ctrl+F"), (REPLACE, "Replace", "Ctrl+H")]),
        ("Insert", &[(PICTURE, "Image...", ""), (TABLE, "Table", ""), (LINK, "Link...", "Ctrl+K"), LINE, (PAGE_BREAK, "Page Break", "Ctrl+Enter"),
            (FOOTNOTE, "Footnote", ""), LINE, (HEADER, "Header", ""), (FOOTER, "Footer", ""), (PAGE_NUMBER, "Page Number", "")]),
        ("Format", &[(BOLD, "Bold", "Ctrl+B"), (ITALIC, "Italic", "Ctrl+I"), (UNDERLINE, "Underline", "Ctrl+U"), (STRIKE, "Strikethrough", ""),
            (SUPER, "Superscript", ""), (SUB, "Subscript", ""), LINE, (LEFT, "Align left", ""), (CENTRE, "Center", ""), (RIGHT, "Align right", ""),
            (JUSTIFY, "Justify", ""), LINE, (BULLETS, "Bulleted list", ""), (NUMBERS, "Numbered list", ""), (INDENT, "Increase indent", ""),
            (OUTDENT, "Decrease indent", ""), LINE, (PLAIN, "Clear formatting", "")]),
        ("Table", &[(ROW_ABOVE, "Insert Row Above", ""), (ROW_BELOW, "Insert Row Below", ""), (COLUMN_LEFT, "Insert Column Left", ""),
            (COLUMN_RIGHT, "Insert Column Right", ""), LINE, (DELETE_ROW, "Delete Row", ""), (DELETE_COLUMN, "Delete Column", ""), (DELETE_TABLE, "Delete Table", "")]),
        ("View", &[(THUMBS, "Show or Hide Pages", ""), (INSPECTOR, "Show or Hide Inspector", ""), LINE, (ZOOM_IN, "Zoom In", "Ctrl++"),
            (ZOOM_OUT, "Zoom Out", "Ctrl+-"), (FULL_SIZE, "Actual Size", "Ctrl+0"), (FIT_WIDTH, "Fit Width", ""), (FIT_PAGE, "Fit Page", "")]),
    ];
    let mut builder = MenuBarBuilder::new();
    for (title, items) in MENUS {
        builder = builder.menu(t(title));
        for (id, name, combination) in items {
            builder = match (*name, *combination) {
                ("", _) => builder.separator(),
                (name, "") => builder.item(*id, t(name), 0),
                // The last plus is a key itself.
                (name, "Ctrl++") => builder.item_with_keys(*id, t(name), &alloc::format!("{}++", t("Ctrl")), 0),
                (name, combination) => builder.item_with_keys(*id, t(name), &keys(combination), 0),
            };
        }
        builder = builder.end_menu();
    }
    let menu = ui::MenuBar::set(win.id(), builder.build());
    menu.on_item(|e| run(e.item_id));
    menu
}

/// Commands that make no sense now are grey.
pub fn show_state() {
    static mut SHOWN: [bool; 4] = [true; 4];
    let a = app();
    let now = [a.editor.can_undo(), a.editor.can_redo(), a.editor.in_table().is_some(), !a.editor.selection().is_empty() || a.view.chosen.is_some()];
    let old = unsafe { SHOWN };
    unsafe { SHOWN = now };
    let set = |id: u32, on: bool| a.menu.update_item(id, if on { 0 } else { MENU_FLAG_DISABLED });
    if now[0] != old[0] {
        set(UNDO, now[0]);
    }
    if now[1] != old[1] {
        set(REDO, now[1]);
    }
    if now[2] != old[2] {
        IN_TABLE.iter().for_each(|id| set(*id, now[2]));
    }
    if now[3] != old[3] {
        [CUT, COPY, DELETE].iter().for_each(|id| set(*id, now[3]));
    }
}

pub fn run(id: u32) {
    let a = app();
    a.editor.pause();
    match id {
        NEW => return files::new(),
        OPEN => return files::choose(),
        SAVE => return files::save(),
        SAVE_AS => return files::save_as(),
        EXPORT => return files::export(),
        PRINT => return files::print(),
        QUIT => return files::unless_unsaved(ui::quit),
        FIND => return a.find.open(false),
        REPLACE => return a.find.open(true),
        PICTURE => return dialogs::picture(),
        LINK => return dialogs::link(),
        COPY => return copy(),
        INSPECTOR => return a.inspector.toggle(),
        THUMBS => return a.thumbs.toggle(),
        ZOOM_IN => return zoom(1, None),
        ZOOM_OUT => return zoom(-1, None),
        FULL_SIZE => return zoom_to(Zoom::Percent(100)),
        FIT_WIDTH => return zoom_to(Zoom::Width),
        FIT_PAGE => return zoom_to(Zoom::Page),
        HEADER => return enter(false),
        FOOTER => return enter(true),
        SELECT_ALL => {
            a.view.chosen = None;
            a.editor.select_all();
            a.view.focus();
            return refresh();
        }
        UNDO => drop(a.editor.undo()),
        REDO => drop(a.editor.redo()),
        CUT => {
            copy();
            delete();
        }
        DELETE => delete(),
        PASTE => paste(),
        PASTE_PLAIN => paste_plain(),
        TABLE => {
            let width = text_width();
            a.editor.insert_table(3, 3, width);
        }
        PAGE_BREAK => a.editor.insert_object(Object::PageBreak),
        FOOTNOTE => {
            if a.editor.selection().caret.address.story == 0 {
                a.editor.insert_note(NoteKind::Foot);
            }
        }
        PAGE_NUMBER => {
            if a.editor.selection().caret.address.story == 0 {
                a.editor.number_pages(section());
            } else {
                a.editor.insert_object(Object::Field(Field { kind: FieldKind::PageNumber, shown: String::from("1") }));
            }
        }
        BOLD | ITALIC | UNDERLINE | STRIKE | SUPER | SUB => letters(id),
        PLAIN => a.editor.plain(),
        LEFT | CENTRE | RIGHT | JUSTIFY => {
            let align = [Align::Left, Align::Centre, Align::Right, Align::Justify][(id - LEFT) as usize];
            a.editor.arrange(&Para { align: Some(align), ..Default::default() });
        }
        INDENT => a.editor.indent(1),
        OUTDENT => a.editor.indent(-1),
        BULLETS | NUMBERS => {
            let kind = if id == BULLETS { NumberKind::Bullet } else { NumberKind::Decimal };
            let on = a.editor.now().list == Some(kind);
            a.editor.set_list(Some(kind).filter(|_| !on));
        }
        ROW_ABOVE => a.editor.add_row(false),
        ROW_BELOW => a.editor.add_row(true),
        COLUMN_LEFT => a.editor.add_column(false),
        COLUMN_RIGHT => a.editor.add_column(true),
        DELETE_ROW => a.editor.remove_row(),
        DELETE_COLUMN => a.editor.remove_column(),
        DELETE_TABLE => a.editor.remove_table(),
        _ => return,
    }
    changed();
}

fn letters(id: u32) {
    let editor = &mut app().editor;
    let now = editor.now().letters;
    let mut letters = Letters::default();
    let on = |value: Option<bool>| Some(value != Some(true));
    match id {
        BOLD => letters.bold = on(now.bold),
        ITALIC => letters.italic = on(now.italic),
        STRIKE => letters.strike = on(now.strike),
        UNDERLINE => {
            let none = matches!(now.underline, None | Some(Underline::None));
            letters.underline = Some(if none { Underline::Single } else { Underline::None });
        }
        _ => {
            let shift = if id == SUPER { Shift::Super } else { Shift::Sub };
            letters.shift = Some(if now.shift == Some(shift) { Shift::None } else { shift });
        }
    }
    editor.format(&letters);
}

/// The section of the page with the caret.
pub fn section() -> usize {
    let view = &app().view;
    view.layout.pages.get(view.page).map_or(0, |p| p.section)
}

/// Width of a line where the caret stands.
pub fn text_width() -> Length {
    let a = app();
    let page = &a.editor.document().section_at(section());
    let columns = page.columns.count.max(1) as Length;
    let all = page.page.width - page.page.left - page.page.right - page.page.gutter;
    ((all - (columns - 1) * page.columns.gap) / columns).max(length::CENTIMETRE)
}

// ── Header and footer ────────────────────────────────────────────────

/// Puts the caret into the header or footer of the page. An empty one is made.
fn enter(footer: bool) {
    let a = app();
    let story = a.editor.make_margin(section(), footer);
    a.view.chosen = None;
    if let Some(address) = a.editor.first_of(story) {
        let end = a.editor.paragraph(&address).map_or(0, |p| p.text().len());
        a.editor.place(Place::new(address, end), false);
    }
    changed();
}

/// A double click outside of the text of a page. False if it is beside the text.
pub fn enter_margin(page: usize, y: Length) -> bool {
    let a = app();
    let Some(text) = a.view.layout.pages.get(page).map(|p| p.text) else { return false };
    if y >= text.y && y < text.bottom() {
        return false;
    }
    a.view.page = page;
    enter(y >= text.bottom());
    true
}

// ── Clipboard ────────────────────────────────────────────────────────

/// What was copied here, with the number that the clipboard had then.
static mut COPIED: Option<(u32, Vec<Block>)> = None;

/// Styles and pictures of the copy belong to the document before.
pub fn forget_copy() {
    unsafe { COPIED = None };
}

fn copy() {
    let a = app();
    let (blocks, text) = match &a.view.chosen {
        Some((address, at)) => {
            let Some(part) = a.editor.paragraph(address).map(|p| p.slice(*at..*at + text::OBJECT.len_utf8())) else { return };
            (alloc::vec![Block::Paragraph(alloc::rc::Rc::new(part))], String::from(" "))
        }
        None if a.editor.selection().is_empty() => return,
        None => (a.editor.copy(), a.editor.text()),
    };
    ui::clipboard_set(if text.is_empty() { " " } else { &text });
    unsafe { COPIED = ui::clipboard_sequence().map(|number| (number, blocks)) };
}

#[allow(static_mut_refs)]
fn paste() {
    let a = app();
    let own = unsafe { COPIED.as_ref() }.filter(|c| ui::clipboard_sequence() == Some(c.0));
    match own {
        Some((_, blocks)) => a.editor.paste(blocks.clone()),
        None => paste_plain(),
    }
}

fn paste_plain() {
    let mut buffer = alloc::vec![0u8; 1 << 20];
    let length = ui::clipboard_get(&mut buffer) as usize;
    let text = String::from_utf8_lossy(&buffer[..length.min(buffer.len())]);
    if !text.is_empty() {
        app().editor.insert(&text);
    }
}

fn delete() {
    let a = app();
    if let Some((address, at)) = a.view.chosen.take() {
        a.editor.select(edit::Selection {
            anchor: Place::new(address.clone(), at),
            caret: Place::new(address, at + text::OBJECT.len_utf8()),
        });
    }
    if !a.editor.selection().is_empty() {
        a.editor.delete();
    }
}

// ── Zoom ─────────────────────────────────────────────────────────────

pub const STEPS: [u32; 9] = [50, 75, 100, 125, 150, 175, 200, 300, 400];

pub fn zoom(by: i32, at: Option<(i32, i32)>) {
    let now = app().view.percent();
    let next = if by > 0 { STEPS.iter().find(|s| **s > now) } else { STEPS.iter().rev().find(|s| **s < now) };
    if let Some(next) = next {
        app().view.zoom_to(Zoom::Percent(*next), at);
        app().bar.show_zoom();
    }
}

pub fn zoom_to(zoom: Zoom) {
    app().view.zoom_to(zoom, None);
    app().bar.show_zoom();
    app().view.focus();
}
