// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Opens the page of the settings that installs updates of the system. The
//! program exists so that the Dock, the launcher and the search know the name.

#![no_std]
#![no_main]

use libanyui_client as ui;

anyos_std::entry!(main);

fn main() {
    if anyos_std::process::launch_app("/Applications/Settings.app", "settings --update") == u32::MAX && ui::init() {
        anyos_std::i18n::init();
        ui::MessageBox::show(
            ui::MessageBoxType::Alert,
            anyos_std::i18n::t("Could not open Settings. Open Settings → Update to try again."),
            None,
        );
    }
}
