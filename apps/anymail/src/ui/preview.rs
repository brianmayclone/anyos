// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Message preview construction, opening messages and adjusting the zoom.

use crate::{app, html_view, load_selected_full, msgview, set_status};
use super::msgpane;
pub(crate) mod zoom;
use anyos_std::format;
use libanyui_client as anyui;
use libanyui_client::Widget;

pub(crate) fn build(
    header_background: u32,
    body_background: u32,
    secondary_text: u32,
    text: u32,
) -> (anyui::View, anyui::Label, anyui::TextEditor) {
    let panel = anyui::View::new();
    let header = anyui::Label::new("");
    header.set_dock(anyui::DOCK_TOP);
    header.set_size(800, 96);
    header.set_color(header_background);
    header.set_text_color(secondary_text);
    header.set_font_size(13);
    header.set_padding(18, 10, 18, 10);
    panel.add(&header);

    let body = anyui::TextEditor::new(800, 350);
    body.set_dock(anyui::DOCK_FILL);
    body.set_color(body_background);
    body.set_text_color(text);
    body.set_show_line_numbers(false);
    // A message to read has no marked line: a colour without opacity.
    body.set_palette([0, 0, 0, 1, 0]);
    panel.add(&body);
    (panel, header, body)
}

#[derive(Clone, Copy)]
pub(super) enum OpenKind {
    Tab,
    Window,
    Source,
}

/// Open the selected message in a tab, its own window or as raw source. With
/// a message tab in front, "source" applies to that tab.
pub(super) fn open_selected(kind: OpenKind) {
    if let (OpenKind::Source, Some(full)) = (kind, msgview::active_full()) {
        msgview::open_source(full);
        return;
    }
    let Some(full) = load_selected_full() else {
        set_status(anyos_std::i18n::t("Select a message first."));
        return;
    };
    match kind {
        OpenKind::Tab => msgview::open_tab(full),
        OpenKind::Window => msgview::open_window(full),
        OpenKind::Source => msgview::open_source(&full),
    }
}

pub(super) fn print_active() {
    let owner = app().win.clone();
    if let Some(full) = msgview::active_full() {
        super::printing::show(&owner, full);
    } else if let Some(full) = load_selected_full() {
        super::printing::show(&owner, &full);
    } else {
        set_status(anyos_std::i18n::t("Select a message first."));
    }
}

pub(super) fn zoom_active(delta: i16) {
    let next = zoom::active(delta);
    set_status(&format!("{}: {}%", anyos_std::i18n::t("Message zoom"), next));
}
