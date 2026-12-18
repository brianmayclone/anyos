// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Folder sidebar construction.

use libanyui_client as anyui;

pub(crate) fn build(background: u32, text: u32) -> (anyui::TreeView, anyui::ContextMenu) {
    let tree = anyui::TreeView::new(200, 600);
    tree.set_color(background);
    tree.set_text_color(text);
    tree.set_row_height(22);
    let menu = anyui::ContextMenu::new("Refresh Folder|Check Mail|-|Compose|-|Add Account|Remove Account|-|New Folder...|Delete Folder|Move Folder Up|Move Folder Down");
    tree.set_context_menu(&menu);
    (tree, menu)
}

/// Modern sidebar: accent "New Message" pill and folder tree.
pub(crate) fn build_panel(
    colors: &anyui::theme::ThemeColors,
    tr: fn(&str) -> &str,
    on_new: fn(),
) -> (anyui::View, anyui::TreeView, anyui::ContextMenu) {
    use libanyui_client::Widget;
    let panel = anyui::View::new();
    panel.set_color(colors.sidebar_bg);

    let head = anyui::View::new();
    head.set_dock(anyui::DOCK_TOP);
    head.set_size(220, 56);
    head.set_color(colors.sidebar_bg);
    panel.add(&head);
    super::style::pill(&head, 12, 14, 196, 34, tr("New Message"), colors.accent, 0xffffffff, move |_| on_new());

    let tree = anyui::TreeView::new(220, 500);
    tree.set_dock(anyui::DOCK_FILL);
    tree.set_color(colors.sidebar_bg);
    tree.set_text_color(colors.text);
    tree.set_row_height(30);
    let menu = anyui::ContextMenu::new("Refresh Folder|Check Mail|-|Compose|-|Add Account|Remove Account|-|New Folder...|Delete Folder|Move Folder Up|Move Folder Down");
    tree.set_context_menu(&menu);
    panel.add(&tree);
    (panel, tree, menu)
}
