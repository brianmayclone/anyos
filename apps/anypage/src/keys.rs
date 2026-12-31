// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Keys for commands. The document gets all others first.

use libanyui_client as ui;
use ui::KeyEvent;

use crate::commands::{of_key, run};
use crate::{app, pdf, HOST};

pub fn connect() {
    app().view.main.canvas.on_key_down(|e| {
        if app().pdf.is_none() && !app().find.handle_key(e) && !HOST.key(e) {
            of_key(e, true).into_iter().for_each(run);
        }
    });
    // Keys that a field beside the pages does not use.
    app().win.on_key_down(|e| {
        if app().pdf.is_some() {
            pdf::key(e);
        } else if !app().view.main.canvas.has_focus() && !app().find.handle_key(e) {
            of_key(e, false).into_iter().for_each(run);
        }
    });
}
