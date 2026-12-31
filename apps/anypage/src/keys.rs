// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Keys for commands. The document gets all others first.

use libanyui_client as ui;
use ui::KeyEvent;

use crate::commands::{of_key, run};
use crate::{app, pdf, HOST};

pub fn connect() {
    // Only the window listens, as every key comes here once. A second place would
    // run a command again when its dialog has taken the focus from the pages.
    app().win.on_key_down(|e| {
        if app().pdf.is_some() {
            return pdf::key(e);
        }
        let pages = app().view.main.canvas.has_focus();
        if !app().find.handle_key(e) && !(pages && HOST.key(e)) {
            of_key(e, pages).into_iter().for_each(run);
        }
    });
}
