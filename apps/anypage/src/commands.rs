// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The menu, and what each command does.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::t;
use libanyui_client as ui;
use libdocument::edit::Place;
use libdocument::length::Length;
use libdocument::*;
use libpages::Zoom;
use ui::{MenuBarBuilder, Widget, MENU_FLAG_DISABLED};

use crate::{app, changed, dialogs, files, HOST};

macro_rules! numbered { ($($name:ident)*) => { numbered!(@ 1u32, $($name)*); }; (@ $n:expr, $first:ident $($rest:ident)*) => { pub const $first: u32 = $n; numbered!(@ $n + 1, $($rest)*); }; (@ $n:expr,) => {}; }

numbered! {
    NEW OPEN SAVE SAVE_AS EXPORT PRINT QUIT
    UNDO REDO CUT COPY PASTE PASTE_PLAIN DELETE SELECT_ALL FIND REPLACE
    PICTURE TABLE SPREADSHEET EDIT_SPREADSHEET LINK PAGE_BREAK FOOTNOTE HEADER FOOTER PAGE_NUMBER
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

pub fn menu(win: &ui::Window, is_pdf: bool) -> ui::MenuBar {
    let mut builder = if is_pdf { crate::pdf::menu() } else { text_menu() };
    unsafe { SHOWN = [None; 4] };
    let menu = ui::MenuBar::set(win.id(), builder.build());
    menu.on_item(|e| run(e.item_id));
    menu
}

/// The menu under the right button in a text.
pub fn context(win: &ui::Window) -> ui::ContextMenu {
    const ITEMS: [(u32, &str); 6] = [(CUT, "Cut"), (COPY, "Copy"), (PASTE, "Paste"), (PASTE_PLAIN, "Paste without Formatting"), (0, "-"), (SELECT_ALL, "Select All")];
    let names = ITEMS.map(|(id, name)| if id == 0 { name } else { t(name) });
    let menu = ui::ContextMenu::new(&names.join("|"));
    menu.on_item_click(|e| {
        if let Some((id, _)) = ITEMS.get(e.index as usize).filter(|i| i.0 != 0) {
            run(*id);
        }
    });
    win.add(&menu);
    menu
}

fn text_menu() -> MenuBarBuilder {
    /// Title, then commands with name and keys. An empty name is a separator.
    type Menu = (&'static str, &'static [(u32, &'static str, &'static str)]);
    const LINE: (u32, &str, &str) = (0, "", "");
    const MENUS: [Menu; 6] = [
        ("File", &[(NEW, "New", "Ctrl+N"), (OPEN, "Open...", "Ctrl+O"), LINE, (SAVE, "Save", "Ctrl+S"), (SAVE_AS, "Save As...", "Ctrl+Shift+S"),
            (EXPORT, "Export as PDF...", ""), LINE, (PRINT, "Print…", "Ctrl+P"), LINE, (QUIT, "Quit", "Ctrl+Q")]),
        ("Edit", &[(UNDO, "Undo", "Ctrl+Z"), (REDO, "Redo", "Ctrl+Y"), LINE, (CUT, "Cut", "Ctrl+X"), (COPY, "Copy", "Ctrl+C"), (PASTE, "Paste", "Ctrl+V"),
            (PASTE_PLAIN, "Paste without Formatting", "Ctrl+Shift+V"), (DELETE, "Delete", ""), LINE, (SELECT_ALL, "Select All", "Ctrl+A"), LINE,
            (FIND, "Find", "Ctrl+F"), (REPLACE, "Replace", "Ctrl+H")]),
        ("Insert", &[(PICTURE, "Image...", ""), (TABLE, "Insert table", ""), (SPREADSHEET, "Spreadsheet from anyCal", ""), (LINK, "Link...", "Ctrl+K"), LINE, (PAGE_BREAK, "Page Break", "Ctrl+Enter"),
            (FOOTNOTE, "Footnote", ""), LINE, (HEADER, "Page header", ""), (FOOTER, "Page footer", ""), (PAGE_NUMBER, "Page Number", "")]),
        ("Format", &[(BOLD, "Bold", "Ctrl+B"), (ITALIC, "Italic", "Ctrl+I"), (UNDERLINE, "Underline", "Ctrl+U"), (STRIKE, "Strikethrough", ""),
            (SUPER, "Superscript", ""), (SUB, "Subscript", ""), LINE, (LEFT, "Align left", ""), (CENTRE, "Center", ""), (RIGHT, "Align right", ""),
            (JUSTIFY, "Justify", ""), LINE, (BULLETS, "Bulleted list", ""), (NUMBERS, "Numbered list", ""), (INDENT, "Increase indent", ""),
            (OUTDENT, "Decrease indent", ""), LINE, (PLAIN, "Clear formatting", "")]),
        ("Tables", &[(ROW_ABOVE, "Insert Row Above", ""), (ROW_BELOW, "Insert Row Below", ""), (COLUMN_LEFT, "Insert Column Left", ""),
            (COLUMN_RIGHT, "Insert Column Right", ""), LINE, (DELETE_ROW, "Delete Row", ""), (DELETE_COLUMN, "Delete Column", ""), (DELETE_TABLE, "Delete Table", "")]),
        ("View", &[(THUMBS, "Show or Hide Sidebar", ""), (INSPECTOR, "Show or Hide Inspector", ""), LINE, (ZOOM_IN, "Zoom In", "Ctrl++"),
            (ZOOM_OUT, "Zoom Out", "Ctrl+-"), (FULL_SIZE, "Actual Size", "Ctrl+0"), (FIT_WIDTH, "Fit Width", ""), (FIT_PAGE, "Fit Page", "")]),
    ];
    let mut builder = MenuBarBuilder::new();
    for (title, items) in MENUS {
        let mut menu = builder.menu(t(title));
        for (id, name, combination) in items {
            menu = match (*name, *combination) {
                ("", _) => menu.separator(),
                (name, "") => menu.item(*id, t(name), 0),
                // The last plus is a key itself.
                (name, "Ctrl++") => menu.item_with_keys(*id, t(name), &alloc::format!("{}++", t("Ctrl")), 0),
                (name, combination) => menu.item_with_keys(*id, t(name), &keys(combination), 0),
            };
        }
        builder = menu.end_menu();
    }
    builder
}

/// What the menu shows of the state, nothing for a new one.
static mut SHOWN: [Option<bool>; 4] = [None; 4];

/// Commands that make no sense now are grey.
pub fn show_state() {
    let a = app();
    let now = [a.text.editor.can_undo(), a.text.editor.can_redo(), a.text.editor.in_table().is_some(), !a.text.editor.selection().is_empty() || a.text.chosen.is_some()].map(Some);
    let old = unsafe { SHOWN };
    unsafe { SHOWN = now };
    let set = |id: u32, on: Option<bool>| a.menu.update_item(id, if on == Some(true) { 0 } else { MENU_FLAG_DISABLED });
    if now[..2] != old[..2] {
        a.bar.show_undo(now[0] == Some(true), now[1] == Some(true));
    }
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
    if a.pdf.is_some() {
        if !crate::pdf::has(id) {
            crate::pdf::DESK.run(id);
            return;
        }
        if !crate::pdf::DESK.finish(id) {
            return;
        }
    }
    if a.pdf.is_none() {
        a.inspector.finish();
    }
    a.text.editor.pause();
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
        SPREADSHEET | EDIT_SPREADSHEET => return crate::tables::edit(id == SPREADSHEET),
        COPY => return copy(),
        INSPECTOR => return a.inspector.toggle(),
        THUMBS => {
            let on = !a.side.is_shown();
            a.wanted = on;
            return a.side.set(on);
        }
        ZOOM_IN => return zoom(true),
        ZOOM_OUT => return zoom(false),
        FULL_SIZE => return zoom_to(Zoom::Percent(100)),
        FIT_WIDTH => return zoom_to(Zoom::Width),
        FIT_PAGE => return zoom_to(Zoom::Page),
        HEADER | FOOTER => {
            let done = a.text.enter_margin(a.text.page, id == FOOTER);
            a.focus();
            return HOST.react(done);
        }
        SELECT_ALL => {
            a.text.chosen = None;
            a.text.editor.select_all();
            a.focus();
            return HOST.react(libpages::Reaction::subject());
        }
        UNDO => drop(a.text.editor.undo()),
        REDO => drop(a.text.editor.redo()),
        CUT => {
            copy();
            delete();
        }
        DELETE => delete(),
        PASTE => paste(),
        PASTE_PLAIN => paste_plain(),
        TABLE => {
            let width = text_width();
            if !a.text.editor.insert_table(3, 3, width) {
                return too_deep();
            }
        }
        PAGE_BREAK => a.text.editor.insert_object(Object::PageBreak),
        FOOTNOTE => {
            if a.text.editor.selection().caret.address.story == 0 {
                a.text.editor.insert_note(NoteKind::Foot);
            }
        }
        PAGE_NUMBER => {
            if a.text.editor.selection().caret.address.story == 0 {
                a.text.editor.number_pages(section());
            } else {
                a.text.editor.insert_object(Object::Field(Field { kind: FieldKind::PageNumber, shown: String::from("1") }));
            }
        }
        BOLD | ITALIC | UNDERLINE | STRIKE | SUPER | SUB => letters(id),
        PLAIN => a.text.editor.plain(),
        LEFT | CENTRE | RIGHT | JUSTIFY => {
            let align = [Align::Left, Align::Centre, Align::Right, Align::Justify][(id - LEFT) as usize];
            a.text.editor.arrange(&Para { align: Some(align), ..Default::default() });
        }
        INDENT => a.text.editor.indent(1),
        OUTDENT => a.text.editor.indent(-1),
        BULLETS | NUMBERS => {
            let kind = if id == BULLETS { NumberKind::Bullet } else { NumberKind::Decimal };
            let on = a.text.editor.now().list == Some(kind);
            a.text.editor.set_list(Some(kind).filter(|_| !on));
        }
        ROW_ABOVE => a.text.editor.add_row(false),
        ROW_BELOW => a.text.editor.add_row(true),
        COLUMN_LEFT => a.text.editor.add_column(false),
        COLUMN_RIGHT => a.text.editor.add_column(true),
        DELETE_ROW => a.text.editor.remove_row(),
        DELETE_COLUMN => a.text.editor.remove_column(),
        DELETE_TABLE => a.text.editor.remove_table(),
        _ => return,
    }
    changed();
}

/// `pages`: the document has the keys, not a field beside it.
pub fn of_key(e: &ui::KeyEvent, pages: bool) -> Option<u32> {
    let letter = char::from_u32(e.char_code).unwrap_or(' ').to_ascii_lowercase();
    if !e.ctrl() || e.alt() {
        return Some(DELETE).filter(|_| pages && matches!(e.keycode, ui::KEY_BACKSPACE | ui::KEY_DELETE));
    }
    Some(match (letter, e.shift()) {
        ('n', false) => NEW,
        ('o', false) => OPEN,
        ('s', false) => SAVE,
        ('s', true) => SAVE_AS,
        ('p', false) => PRINT,
        ('q', false) => QUIT,
        ('+' | '=' | '*', _) => ZOOM_IN,
        ('-' | '_', _) => ZOOM_OUT,
        ('0', false) => FULL_SIZE,
        _ if !pages => return None,
        _ if e.keycode == ui::KEY_ENTER => PAGE_BREAK,
        ('z', false) => UNDO,
        ('z', true) | ('y', _) => REDO,
        ('x', _) => CUT,
        ('c', _) => COPY,
        ('v', false) => PASTE,
        ('v', true) => PASTE_PLAIN,
        ('a', _) => SELECT_ALL,
        ('b', _) => BOLD,
        ('i', _) => ITALIC,
        ('u', _) => UNDERLINE,
        ('k', _) => LINK,
        _ => return None,
    })
}

fn letters(id: u32) {
    let editor = &mut app().text.editor;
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
    app().text.section()
}

/// Width of a line where the caret stands.
pub fn text_width() -> Length {
    let a = app();
    let page = a.text.editor.document().section_at(section());
    let columns = page.columns.count.max(1) as Length;
    let all = page.page.width - page.page.left - page.page.right - page.page.gutter;
    ((all - (columns - 1) * page.columns.gap) / columns).max(length::CENTIMETRE)
}

// ── Clipboard ────────────────────────────────────────────────────────

/// The clipboard takes no more HTML than this.
const LONGEST_HTML: usize = 16 << 20;
/// The clipboard refuses longer plain text.
const LONGEST_TEXT: usize = 1 << 16;
/// Whether it was said that other programs get only the beginning of a long text.
static mut TOLD_LENGTH: bool = false;

/// What was copied here, with the number that the clipboard had then.
static mut COPIED: Option<(u32, Vec<Block>)> = None;

/// Styles and pictures of the copy belong to the document before.
pub fn forget_copy() {
    unsafe { COPIED = None };
}

fn copy() {
    let a = app();
    let (blocks, text) = match &a.text.chosen {
        Some((address, at)) => {
            let Some(part) = a.text.editor.paragraph(address).map(|p| p.slice(*at..*at + text::OBJECT.len_utf8())) else { return };
            (alloc::vec![Block::Paragraph(alloc::rc::Rc::new(part))], String::from(" "))
        }
        None if a.text.editor.selection().is_empty() => return,
        None => (a.text.editor.copy(), a.text.editor.text()),
    };
    let mut end = text.len().min(LONGEST_TEXT);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    ui::clipboard_set(if text.is_empty() { " " } else { &text[..end] });
    let html = libhtmldoc::write(&blocks, a.text.editor.document());
    let fits = html.len() <= LONGEST_HTML;
    if fits {
        ui::clipboard_set_html(&html);
    }
    unsafe { COPIED = ui::clipboard_sequence().map(|number| (number, blocks)) };
    if !fits {
        dialogs::complain(t("This copy is very large. It can be pasted completely only in this window, elsewhere pictures and formatting are missing."));
    } else if end < text.len() && !unsafe { core::mem::replace(&mut *core::ptr::addr_of_mut!(TOLD_LENGTH), true) } {
        dialogs::complain(t("This text is very long. Some other programs can paste only its beginning."));
    }
}

#[allow(static_mut_refs)]
fn paste() {
    let a = app();
    let own = unsafe { COPIED.as_ref() }.filter(|c| ui::clipboard_sequence() == Some(c.0));
    match own {
        Some((_, blocks)) => {
            if !a.text.editor.paste(blocks.clone()) {
                too_deep();
            }
        }
        None => match ui::clipboard_get_html() {
            Some(html) => paste_html(&html),
            None => paste_plain(),
        },
    }
}

/// What another program copied, with its look.
fn paste_html(html: &str) {
    let (mut losses, mut empty) = (Vec::new(), false);
    let done = app().text.editor.paste_from(|document| {
        let pasted = libhtmldoc::read(html, document);
        (losses, empty) = (pasted.losses, pasted.blocks.is_empty());
        pasted.blocks
    });
    if empty {
        // HTML without anything to show, the text beside it may have more.
        return paste_plain();
    }
    if !done {
        return too_deep();
    }
    if !losses.is_empty() {
        changed();
        dialogs::complain(&format!("{}\n{}", t("Not everything could be pasted:"), crate::files::named(&losses)));
    }
}

fn too_deep() {
    dialogs::complain(t("There are too many tables inside of each other here."));
}

fn paste_plain() {
    // A full buffer means that there may be more.
    let mut size = 1 << 20;
    let mut buffer = alloc::vec![0u8; size];
    let mut length = ui::clipboard_get(&mut buffer) as usize;
    while length >= size && size < 64 << 20 {
        size *= 4;
        buffer = alloc::vec![0u8; size];
        length = ui::clipboard_get(&mut buffer) as usize;
    }
    if length >= size {
        return dialogs::complain(t("The clipboard holds too much text."));
    }
    let text = String::from_utf8_lossy(&buffer[..length]);
    if !text.is_empty() {
        app().text.editor.insert(&text);
    }
}

fn delete() {
    let a = app();
    if let Some((address, at)) = a.text.chosen.take() {
        a.text.editor.select(edit::Selection {
            anchor: Place::new(address.clone(), at),
            caret: Place::new(address, at + text::OBJECT.len_utf8()),
        });
    }
    if !a.text.editor.selection().is_empty() {
        a.text.editor.delete();
    }
}

// ── Zoom ─────────────────────────────────────────────────────────────

pub fn zoom_to(zoom: Zoom) {
    let a = app();
    match &a.pdf {
        Some(pdf) => a.view.set_zoom(pdf, zoom, None),
        None => a.view.set_zoom(&a.text, zoom, None),
    }
    a.bar.show_zoom();
    a.focus();
}

fn zoom(larger: bool) {
    let a = app();
    a.view.zoom_by(&a.text, larger, None);
    a.bar.show_zoom();
}
