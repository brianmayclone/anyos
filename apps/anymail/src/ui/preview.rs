// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Message preview construction.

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
    panel.add(&body);
    (panel, header, body)
}
