// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Messages to the user.

use libanyui_client as ui;

pub fn complain(text: &str) {
    ui::MessageBox::show(ui::MessageBoxType::Alert, text, None);
}
