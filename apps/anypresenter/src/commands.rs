// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The menu, and what each command does.

use alloc::string::String;
use alloc::vec::Vec;

use anyos_std::i18n::t;
use libanyui_client as ui;
use libdocument::edit::Now;
use libdocument::{Align, Letters, NumberKind, Para, Underline};
use libslides::desk::{Edge, Move, Stroke};
use libslides::Desk;
use ui::{MenuBarBuilder, Widget, MENU_FLAG_DISABLED};

use crate::board::Zoom;
use crate::{app, changed, clip, files, insert, show, start};

macro_rules! numbered { ($($name:ident)*) => { numbered!(@ 1u32, $($name)*); }; (@ $n:expr, $first:ident $($rest:ident)*) => { pub const $first: u32 = $n; numbered!(@ $n + 1, $($rest)*); }; (@ $n:expr,) => {}; }

numbered! {
    NEW OPEN SAVE SAVE_AS EXPORT PRINT QUIT
    UNDO REDO CUT COPY PASTE DUPLICATE DELETE SELECT_ALL
    TEXT_BOX PICTURE
    NEW_SLIDE COPY_SLIDE DELETE_SLIDE HIDE SLIDE_UP SLIDE_DOWN
    BOLD ITALIC UNDERLINE STRIKE LEFT CENTRE RIGHT JUSTIFY BULLETS NUMBERS INDENT OUTDENT
    FRONT FORWARD BACKWARD BACK GROUP UNGROUP
    ALIGN_LEFT ALIGN_CENTRE ALIGN_RIGHT ALIGN_TOP ALIGN_MIDDLE ALIGN_BOTTOM SPREAD_ACROSS SPREAD_DOWN
    SHOW SHOW_HERE SPEAKER
    LIST NOTES INSPECTOR ZOOM_IN ZOOM_OUT FULL_SIZE FIT
}

/// The first of [`insert::SHAPES`].
pub const SHAPE: u32 = 200;

const STEPS: [u32; 10] = [25, 50, 75, 100, 125, 150, 200, 250, 300, 400];

/// The names of the keys in the language of the user.
fn keys(combination: &str) -> String {
    combination.split('+').map(t).collect::<Vec<_>>().join("+")
}

pub fn menu(win: &ui::Window) -> ui::MenuBar {
    /// Title, then commands with name and keys. An empty name is a separator.
    type Menu = (&'static str, &'static [(u32, &'static str, &'static str)]);
    const LINE: (u32, &str, &str) = (0, "", "");
    const MENUS: [Menu; 7] = [
        ("File", &[(NEW, "New...", "Ctrl+N"), (OPEN, "Open...", "Ctrl+O"), LINE, (SAVE, "Save", "Ctrl+S"), (SAVE_AS, "Save As...", "Ctrl+Shift+S"),
            (EXPORT, "Export as PDF...", ""), LINE, (PRINT, "Print…", "Ctrl+P"), LINE, (QUIT, "Quit", "Ctrl+Q")]),
        ("Edit", &[(UNDO, "Undo", "Ctrl+Z"), (REDO, "Redo", "Ctrl+Y"), LINE, (CUT, "Cut", "Ctrl+X"), (COPY, "Copy", "Ctrl+C"), (PASTE, "Paste", "Ctrl+V"),
            (DUPLICATE, "Duplicate", "Ctrl+D"), (DELETE, "Delete", ""), LINE, (SELECT_ALL, "Select All", "Ctrl+A")]),
        ("Slide", &[(NEW_SLIDE, "New Slide", "Ctrl+M"), (COPY_SLIDE, "Duplicate Slide", ""), (DELETE_SLIDE, "Delete Slide", ""), LINE,
            (SLIDE_UP, "Move Slide Up", ""), (SLIDE_DOWN, "Move Slide Down", ""), LINE, (HIDE, "Skip or Show Slide", "")]),
        ("Format", &[(BOLD, "Bold", "Ctrl+B"), (ITALIC, "Italic", "Ctrl+I"), (UNDERLINE, "Underline", "Ctrl+U"), (STRIKE, "Strikethrough", ""), LINE,
            (LEFT, "Align left", ""), (CENTRE, "Center", ""), (RIGHT, "Align right", ""), (JUSTIFY, "Justify", ""), LINE,
            (BULLETS, "Bulleted list", ""), (NUMBERS, "Numbered list", ""), (INDENT, "Increase indent", ""), (OUTDENT, "Decrease indent", "")]),
        ("Arrange", &[(FRONT, "Bring to Front", ""), (FORWARD, "Bring Forward", ""), (BACKWARD, "Send Backward", ""), (BACK, "Send to Back", ""), LINE,
            (ALIGN_LEFT, "Align Left Edges", ""), (ALIGN_CENTRE, "Align Centers", ""), (ALIGN_RIGHT, "Align Right Edges", ""), (ALIGN_TOP, "Align Top Edges", ""),
            (ALIGN_MIDDLE, "Align Middles", ""), (ALIGN_BOTTOM, "Align Bottom Edges", ""), LINE, (SPREAD_ACROSS, "Distribute Horizontally", ""),
            (SPREAD_DOWN, "Distribute Vertically", ""), LINE, (GROUP, "Group", "Ctrl+G"), (UNGROUP, "Ungroup", "Ctrl+Shift+G")]),
        ("Slide Show", &[(SHOW, "From Beginning", "F5"), (SHOW_HERE, "From Current Slide", "Shift+F5"), (SPEAKER, "With Speaker View", "Alt+F5")]),
        ("View", &[(LIST, "Show or Hide Slides", ""), (NOTES, "Show or Hide Notes", ""), (INSPECTOR, "Show or Hide Inspector", ""), LINE, (ZOOM_IN, "Zoom In", "Ctrl++"),
            (ZOOM_OUT, "Zoom Out", "Ctrl+-"), (FULL_SIZE, "Actual Size", "Ctrl+0"), (FIT, "Fit Slide", "Ctrl+9")]),
    ];
    let mut builder = MenuBarBuilder::new();
    for (number, (title, items)) in MENUS.into_iter().enumerate() {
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
        if number == 1 {
            let mut menu = builder.menu(t("Insert")).item(TEXT_BOX, t("Text Box"), 0).item(PICTURE, t("Image..."), 0).separator();
            for (n, (_, name)) in insert::SHAPES.iter().enumerate() {
                menu = menu.item(SHAPE + n as u32, t(name), 0);
            }
            builder = menu.end_menu();
        }
    }
    unsafe { SHOWN = None };
    let menu = ui::MenuBar::set(win.id(), builder.build());
    menu.on_item(|e| run(e.item_id));
    menu
}

/// What the menu shows of the state.
static mut SHOWN: Option<[bool; 6]> = None;

/// Commands that make no sense now are grey.
pub fn show_state() {
    let a = app();
    let desk = &a.desk;
    let some = !desk.chosen().is_empty();
    let now = [desk.can_undo(), desk.can_redo(), some, desk.can_group(), desk.can_ungroup(), desk.deck().slides.len() > 1];
    let old = unsafe { (*core::ptr::addr_of_mut!(SHOWN)).replace(now) };
    let set = |number: usize, ids: &[u32]| {
        if old.map(|o| o[number]) != Some(now[number]) {
            ids.iter().for_each(|id| a.menu.update_item(*id, if now[number] { 0 } else { MENU_FLAG_DISABLED }));
        }
    };
    set(0, &[UNDO]);
    set(1, &[REDO]);
    set(2, &[FRONT, FORWARD, BACKWARD, BACK, ALIGN_LEFT, ALIGN_CENTRE, ALIGN_RIGHT, ALIGN_TOP, ALIGN_MIDDLE, ALIGN_BOTTOM, SPREAD_ACROSS, SPREAD_DOWN,
        BOLD, ITALIC, UNDERLINE, STRIKE, LEFT, CENTRE, RIGHT, JUSTIFY, BULLETS, NUMBERS, INDENT, OUTDENT]);
    set(3, &[GROUP]);
    set(4, &[UNGROUP]);
    set(5, &[DELETE_SLIDE, SLIDE_UP, SLIDE_DOWN]);
    a.bar.show_undo(now[0], now[1]);
}

pub fn run(id: u32) {
    let a = app();
    a.inspector.finish();
    let slides = a.list.has_focus();
    match id {
        NEW => return start::choose(true),
        OPEN => return files::choose(),
        SAVE => return files::save(),
        SAVE_AS => return files::save_as(),
        EXPORT => return files::export(),
        PRINT => return files::print(),
        QUIT => return files::unless_unsaved(crate::safety::quit),
        PICTURE => return insert::picture(),
        SHOW => return show::begin(0, false),
        SHOW_HERE => return show::begin(a.desk.place(), false),
        SPEAKER => return show::begin(a.desk.place(), true),
        LIST => a.list.toggle(),
        NOTES => a.notes.toggle(),
        INSPECTOR => a.inspector.toggle(),
        ZOOM_IN | ZOOM_OUT => zoom(id == ZOOM_IN),
        FULL_SIZE => a.board.set_zoom(Zoom::Percent(100)),
        FIT => a.board.set_zoom(Zoom::Fit),
        UNDO => drop(a.desk.undo()),
        REDO => drop(a.desk.redo()),
        COPY => clip::copy(slides),
        CUT => {
            clip::copy(slides);
            delete(slides);
        }
        PASTE => clip::paste(),
        DELETE => delete(slides),
        DUPLICATE if slides || a.desk.chosen().is_empty() => duplicate_slides(),
        DUPLICATE => {
            let copy = a.desk.copy();
            a.desk.paste(&copy, libslides::length::INCH / 4);
        }
        SELECT_ALL if slides => a.list.choose(a.desk.deck().slides.iter().map(|s| s.id).collect()),
        SELECT_ALL if a.desk.writing().is_some() => a.desk.select(|e| e.select_all()),
        SELECT_ALL => a.desk.choose_all(),
        TEXT_BOX => insert::text_box(),
        NEW_SLIDE => {
            a.desk.add_slide(None);
            a.list.choose(Vec::new());
        }
        COPY_SLIDE => duplicate_slides(),
        DELETE_SLIDE => delete(true),
        HIDE => a.desk.hide_slides(&a.list.places(&a.desk)),
        SLIDE_UP | SLIDE_DOWN => {
            let places = a.list.places(&a.desk);
            let (first, last) = (places[0], places[places.len() - 1]);
            a.desk.move_slides(&places, if id == SLIDE_UP { first.saturating_sub(1) } else { last + 2 });
        }
        BOLD | ITALIC | UNDERLINE | STRIKE => letters(id),
        LEFT | CENTRE | RIGHT | JUSTIFY => {
            let align = [Align::Left, Align::Centre, Align::Right, Align::Justify][(id - LEFT) as usize];
            a.desk.change_text(|e| e.arrange(&Para { align: Some(align), ..Default::default() }));
        }
        BULLETS | NUMBERS => {
            let kind = if id == BULLETS { NumberKind::Bullet } else { NumberKind::Decimal };
            let on = a.desk.now().is_some_and(|n| n.list == Some(kind));
            set_list(&mut a.desk, Some(kind).filter(|_| !on));
        }
        INDENT => a.desk.indent(1),
        OUTDENT => a.desk.indent(-1),
        FRONT => a.desk.arrange(Move::Front),
        FORWARD => a.desk.arrange(Move::Forward),
        BACKWARD => a.desk.arrange(Move::Backward),
        BACK => a.desk.arrange(Move::Back),
        GROUP => a.desk.group(),
        UNGROUP => a.desk.ungroup(),
        ALIGN_LEFT => a.desk.align(Edge::Left),
        ALIGN_CENTRE => a.desk.align(Edge::Centre),
        ALIGN_RIGHT => a.desk.align(Edge::Right),
        ALIGN_TOP => a.desk.align(Edge::Top),
        ALIGN_MIDDLE => a.desk.align(Edge::Middle),
        ALIGN_BOTTOM => a.desk.align(Edge::Bottom),
        SPREAD_ACROSS => a.desk.distribute(false),
        SPREAD_DOWN => a.desk.distribute(true),
        _ if id >= SHAPE => insert::shape((id - SHAPE) as usize),
        _ => return,
    }
    a.board.wake();
    if !slides {
        a.focus();
    }
    changed();
}

fn duplicate_slides() {
    let a = app();
    let places = a.list.places(&a.desk);
    a.desk.duplicate_slides(&places);
    a.list.choose(Vec::new());
}

fn delete(slides: bool) {
    let a = app();
    if slides {
        let places = a.list.places(&a.desk);
        a.desk.delete_slides(&places);
        a.list.choose(Vec::new());
    } else if a.desk.writing().is_some() {
        a.desk.write(Stroke::Other, |e| e.delete());
    } else {
        a.desk.delete_shapes();
    }
}

/// Without a list the second line begins below the first one.
pub fn set_list(desk: &mut Desk, kind: Option<NumberKind>) {
    desk.change_text(|e| {
        e.set_list(kind);
        if kind.is_none() {
            e.arrange(&Para { left: Some(0), first: Some(0), ..Default::default() });
        }
    });
}

fn letters(id: u32) {
    let desk = &mut app().desk;
    let Some(Now { letters: now, .. }) = desk.now() else { return };
    let mut letters = Letters::default();
    let on = |value: Option<bool>| Some(value != Some(true));
    match id {
        BOLD => letters.bold = on(now.bold),
        ITALIC => letters.italic = on(now.italic),
        STRIKE => letters.strike = on(now.strike),
        _ => {
            let none = matches!(now.underline, None | Some(Underline::None));
            letters.underline = Some(if none { Underline::Single } else { Underline::None });
        }
    }
    desk.change_text(|e| e.format(&letters));
}

fn zoom(larger: bool) {
    let board = &mut app().board;
    let now = board.percent();
    let next = if larger { STEPS.iter().find(|s| **s > now) } else { STEPS.iter().rev().find(|s| **s < now) };
    if let Some(next) = next {
        board.set_zoom(Zoom::Percent(*next));
    }
}

/// `slide`: the slide or the list has the keys, not a field beside it.
pub fn of_key(e: &ui::KeyEvent, slide: bool) -> Option<u32> {
    let letter = char::from_u32(e.char_code).unwrap_or(' ').to_ascii_lowercase();
    if e.keycode == ui::KEY_F5 {
        return Some(if e.alt() { SPEAKER } else if e.shift() { SHOW_HERE } else { SHOW });
    }
    if !e.ctrl() || e.alt() {
        return Some(DELETE).filter(|_| slide && matches!(e.keycode, ui::KEY_BACKSPACE | ui::KEY_DELETE));
    }
    Some(match (letter, e.shift()) {
        ('n', false) => NEW,
        ('o', false) => OPEN,
        ('s', false) => SAVE,
        ('s', true) => SAVE_AS,
        ('p', false) => PRINT,
        ('q', false) => QUIT,
        ('m', _) => NEW_SLIDE,
        ('+' | '=' | '*', _) => ZOOM_IN,
        ('-' | '_', _) => ZOOM_OUT,
        ('0', false) => FULL_SIZE,
        ('9', false) => FIT,
        _ if !slide => return None,
        ('z', false) => UNDO,
        ('z', true) | ('y', _) => REDO,
        ('x', _) => CUT,
        ('c', _) => COPY,
        ('v', _) => PASTE,
        ('d', _) => DUPLICATE,
        ('a', _) => SELECT_ALL,
        ('b', _) => BOLD,
        ('i', _) => ITALIC,
        ('u', _) => UNDERLINE,
        ('g', false) => GROUP,
        ('g', true) => UNGROUP,
        _ => return None,
    })
}
