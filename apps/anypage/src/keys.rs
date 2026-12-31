// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The keys of the page view.

use libanyui_client as ui;
use libdocument::edit::Step;
use ui::KeyEvent;

use crate::commands::{self as c, run};
use crate::{app, changed, refresh};

pub fn connect() {
    app().view.pane.canvas.on_key_down(|e| {
        if !command(e) {
            typed(e);
        }
    });
    // Keys that a field of the inspector does not use.
    app().win.on_key_down(|e| {
        if !app().view.pane.canvas.has_focus() {
            command(e);
        }
    });
}

/// Keys that work anywhere in the window.
fn command(e: &KeyEvent) -> bool {
    if app().find.handle_key(e) {
        return true;
    }
    if !e.ctrl() || e.alt() || e.altgr() {
        return false;
    }
    let id = match (char::from_u32(e.char_code).unwrap_or(' ').to_ascii_lowercase(), e.shift()) {
        ('n', false) => c::NEW,
        ('o', false) => c::OPEN,
        ('s', false) => c::SAVE,
        ('s', true) => c::SAVE_AS,
        ('p', false) => c::PRINT,
        ('q', false) => c::QUIT,
        ('+' | '=' | '*', _) => c::ZOOM_IN,
        ('-' | '_', _) => c::ZOOM_OUT,
        ('0', false) => c::FULL_SIZE,
        _ => return false,
    };
    run(id);
    true
}

fn typed(e: &KeyEvent) {
    let a = app();
    let step = match (e.keycode, e.ctrl()) {
        (ui::KEY_LEFT, false) => Some(Step::Left),
        (ui::KEY_RIGHT, false) => Some(Step::Right),
        (ui::KEY_LEFT, true) => Some(Step::WordLeft),
        (ui::KEY_RIGHT, true) => Some(Step::WordRight),
        (ui::KEY_UP, false) => Some(Step::Up),
        (ui::KEY_DOWN, false) => Some(Step::Down),
        (ui::KEY_UP, true) => Some(Step::ParagraphUp),
        (ui::KEY_DOWN, true) => Some(Step::ParagraphDown),
        (ui::KEY_HOME, false) => Some(Step::LineStart),
        (ui::KEY_END, false) => Some(Step::LineEnd),
        (ui::KEY_HOME, true) => Some(Step::Start),
        (ui::KEY_END, true) => Some(Step::End),
        (ui::KEY_PAGE_UP, _) => Some(Step::PageUp),
        (ui::KEY_PAGE_DOWN, _) => Some(Step::PageDown),
        _ => None,
    };
    if let Some(step) = step {
        a.view.chosen = None;
        a.editor.go(step, e.shift(), &a.view.layout, a.view.page);
        a.view.reveal();
        return refresh();
    }
    if e.ctrl() && !e.altgr() {
        let id = match (e.keycode, char::from_u32(e.char_code).unwrap_or(' ').to_ascii_lowercase(), e.shift()) {
            (ui::KEY_ENTER, ..) => c::PAGE_BREAK,
            (ui::KEY_BACKSPACE, ..) => {
                a.editor.erase_word(true);
                return changed();
            }
            (ui::KEY_DELETE, ..) => {
                a.editor.erase_word(false);
                return changed();
            }
            (_, 'z', false) => c::UNDO,
            (_, 'z', true) | (_, 'y', _) => c::REDO,
            (_, 'x', _) => c::CUT,
            (_, 'c', _) => c::COPY,
            (_, 'v', false) => c::PASTE,
            (_, 'v', true) => c::PASTE_PLAIN,
            (_, 'a', _) => c::SELECT_ALL,
            (_, 'b', _) => c::BOLD,
            (_, 'i', _) => c::ITALIC,
            (_, 'u', _) => c::UNDERLINE,
            (_, 'k', _) => c::LINK,
            _ => return,
        };
        return run(id);
    }
    match e.keycode {
        ui::KEY_ENTER if e.shift() => a.editor.insert("\u{2028}"),
        ui::KEY_ENTER => a.editor.enter(),
        ui::KEY_BACKSPACE | ui::KEY_DELETE if a.view.chosen.is_some() => return run(c::DELETE),
        ui::KEY_BACKSPACE => a.editor.backspace(),
        ui::KEY_DELETE => a.editor.delete(),
        ui::KEY_TAB => {
            let item = a.editor.now().list.is_some();
            let start = a.editor.selection().caret.at == 0 || !a.editor.selection().is_empty();
            if !a.editor.next_cell(e.shift()) {
                match (item && start, e.shift()) {
                    (true, back) => a.editor.indent(if back { -1 } else { 1 }),
                    (false, true) => a.editor.indent(-1),
                    (false, false) => a.editor.insert("\t"),
                }
            }
        }
        ui::KEY_ESCAPE => {
            a.view.chosen = None;
            // Out of a header or a note, back to the text.
            if a.editor.selection().caret.address.story != 0 {
                a.view.go_to(a.view.page);
            }
            return refresh();
        }
        _ => {
            let Some(letter) = char::from_u32(e.char_code).filter(|c| *c >= ' ' && *c != '\u{7F}' && !e.alt()) else { return };
            let mut bytes = [0; 4];
            a.view.chosen = None;
            a.editor.insert(letter.encode_utf8(&mut bytes));
        }
    }
    changed();
}
