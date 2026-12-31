// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Keys for commands. The document gets all others first.

use libanyui_client as ui;
use ui::KeyEvent;

use crate::commands::{self as c, run};
use crate::{app, HOST};

pub fn connect() {
    app().view.main.canvas.on_key_down(|e| {
        if !app().find.handle_key(e) && !HOST.key(e) {
            command(e, true);
        }
    });
    // Keys that a field beside the pages does not use.
    app().win.on_key_down(|e| {
        if !app().view.main.canvas.has_focus() && !app().find.handle_key(e) {
            command(e, false);
        }
    });
}

fn command(e: &KeyEvent, pages: bool) {
    let letter = char::from_u32(e.char_code).unwrap_or(' ').to_ascii_lowercase();
    if !e.ctrl() || e.alt() {
        if pages && matches!(e.keycode, ui::KEY_BACKSPACE | ui::KEY_DELETE) {
            run(c::DELETE);
        }
        return;
    }
    let id = match (letter, e.shift()) {
        ('n', false) => c::NEW,
        ('o', false) => c::OPEN,
        ('s', false) => c::SAVE,
        ('s', true) => c::SAVE_AS,
        ('p', false) => c::PRINT,
        ('q', false) => c::QUIT,
        ('+' | '=' | '*', _) => c::ZOOM_IN,
        ('-' | '_', _) => c::ZOOM_OUT,
        ('0', false) => c::FULL_SIZE,
        _ if !pages => return,
        _ if e.keycode == ui::KEY_ENTER => c::PAGE_BREAK,
        ('z', false) => c::UNDO,
        ('z', true) | ('y', _) => c::REDO,
        ('x', _) => c::CUT,
        ('c', _) => c::COPY,
        ('v', false) => c::PASTE,
        ('v', true) => c::PASTE_PLAIN,
        ('a', _) => c::SELECT_ALL,
        ('b', _) => c::BOLD,
        ('i', _) => c::ITALIC,
        ('u', _) => c::UNDERLINE,
        ('k', _) => c::LINK,
        _ => return,
    };
    run(id);
}
