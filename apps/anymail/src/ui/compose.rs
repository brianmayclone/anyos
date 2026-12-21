// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Compose commands, address suggestions and toolbar construction.

use crate::{compose_win, link, msgview, AddressBook, ComposeMode, FullMessage};
use anyos_std::{format, String, Vec};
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

pub(crate) fn build_contact_suggestions(address_book: &AddressBook) -> String {
    let mut suggestions = Vec::new();
    for contact in &address_book.contacts {
        if !contact.name.is_empty() {
            suggestions.push(format!("{} <{}>", contact.name, contact.email));
        } else {
            suggestions.push(contact.email.clone());
        }
    }
    suggestions.join("|")
}

pub(crate) fn open_compose(mode: ComposeMode) {
    open_compose_with(mode, None);
}

/// Open the compose window; `prefill` (from a `mailto:` link) only applies
/// to new messages.
pub(crate) fn open_compose_with(mode: ComposeMode, prefill: Option<link::Mailto>) {
    open_compose_src(mode, prefill, msgview::active_full());
}

/// Reply/forward `full` (message of a tab or window).
pub(crate) fn open_compose_from(mode: ComposeMode, full: &FullMessage) {
    open_compose_src(mode, None, Some(full));
}

fn open_compose_src(mode: ComposeMode, prefill: Option<link::Mailto>, src: Option<&FullMessage>) {
    compose_win::open(mode, prefill, src);
}
