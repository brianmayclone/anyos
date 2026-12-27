// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Runner — Spotlight-style quick application launcher (Alt+R).
//!
//! Scans /Applications/ for .app bundles and presents a floating,
//! semi-transparent search bar with autocomplete. Type to filter,
//! press Enter to launch, Escape to dismiss.

#![no_std]
#![no_main]

mod apps;
mod files;
mod intent;
mod task;
mod render;
mod search;
mod state;
mod ui;

use libanyui_client as anyui;

anyos_std::entry!(main);

fn main() {
    if !anyui::init() {
        return;
    }
    anyos_std::i18n::init();
    ui::build();
    anyui::run();
    // Launching can wait synchronously for a permission dialog. Remove the
    // always-on-top search window after its event callback has returned.
    let runner = state::get();
    if let Some(action) = runner.launch.take() {
        runner.win.destroy();
        match action {
            state::Launch::App(path) => {
                anyos_std::process::launch_app(&path, "");
            }
            state::Launch::File(path) => {
                let tid = anyos_std::process::spawn("/System/bin/open", &anyos_std::format!("open --choose {}", path));
                // This program ends now and would take it along.
                anyos_std::process::detach(tid);
            }
        }
    }
}
