// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Compose-window widget construction shared by compose flows.

use libanyui_client as anyui;
use libanyui_client::IconType;

pub(crate) struct Toolbar {
    pub(crate) view: anyui::Toolbar,
    pub(crate) send: anyui::IconButton,
    pub(crate) attach: anyui::IconButton,
    pub(crate) save_draft: anyui::IconButton,
}

pub(crate) fn build_toolbar(background: u32, text: u32, tr: fn(&str) -> &str) -> Toolbar {
    let view = anyui::Toolbar::new();
    view.set_dock(anyui::DOCK_TOP);
    view.set_size(700, 46);
    view.set_color(background);
    view.set_padding(4, 4, 4, 4);

    let send = view.add_icon_button("");
    send.set_size(34, 34);
    send.set_system_icon("mail-fast", IconType::Outline, text, 24);
    send.set_tooltip(tr("Send"));
    let attach = view.add_icon_button("");
    attach.set_size(34, 34);
    attach.set_system_icon("paperclip", IconType::Outline, text, 24);
    attach.set_tooltip(tr("Attach"));
    let save_draft = view.add_icon_button("");
    save_draft.set_size(34, 34);
    save_draft.set_system_icon("device-floppy", IconType::Outline, text, 24);
    save_draft.set_tooltip(tr("Save Draft"));
    Toolbar { view, send, attach, save_draft }
}
