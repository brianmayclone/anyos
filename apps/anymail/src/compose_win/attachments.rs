// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! A horizontally scrollable strip of attachment names and remove buttons.
use super::*;

pub(super) fn refresh(ui: Ui, state: &Shared) {
    let st = state.borrow();
    let panel = ui.attach_panel;
    panel.clear();
    panel.set_visible(!st.attachments.is_empty());
    let colors = tc();
    let mut x = 16;
    for (index, file) in st.attachments.iter().enumerate() {
        let caption = format!("{}  ·  {}", file.filename, anyos_std::i18n::size(file.data.len() as u64));
        let width = (anyui::measure_text(&caption, 0, 13).0 + 12).clamp(112, 260);
        let tile = anyui::View::new();
        tile.set_position(x, 6);
        tile.set_size(width + 48, 32);
        tile.set_color(colors.control_bg);
        let name = anyui::Label::new(&caption);
        name.set_font_size(13);
        name.set_position(10, 4);
        name.set_size(width + 4, 24);
        name.set_tooltip(&caption);
        tile.add(&name);
        let remove = anyui::IconButton::new("");
        remove.set_position(width as i32 + 16, 2);
        remove.set_size(28, 28);
        remove.set_flat_style(true);
        remove.set_system_icon("x", IconType::Outline, colors.text_secondary, 14);
        remove.set_tooltip(t("Remove"));
        let state = state.clone();
        remove.on_click(move |_| {
            let mut st = state.borrow_mut();
            if index >= st.attachments.len() { return; }
            st.attachments.remove(index);
            st.dirty = true;
            drop(st);
            refresh(ui, &state);
        });
        tile.add(&remove);
        panel.add(&tile);
        x += width as i32 + 56;
    }
}
