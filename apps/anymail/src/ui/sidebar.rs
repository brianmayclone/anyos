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

/// Mailbox navigation and account management.
pub(crate) fn build_panel(
    colors: &anyui::theme::ThemeColors,
    tr: fn(&str) -> &str,
    on_add: fn(),
) -> (anyui::View, anyui::TreeView, anyui::ContextMenu) {
    use libanyui_client::Widget;
    let panel = anyui::View::new();
    panel.set_color(colors.sidebar_bg);

    let head = anyui::View::new();
    head.set_dock(anyui::DOCK_TOP);
    head.set_size(220, 56);
    head.set_color(colors.sidebar_bg);
    panel.add(&head);
    let title = anyui::Label::new(tr("Mailboxes"));
    title.set_position(15, 15);
    title.set_size(116, 25);
    title.set_text_color(colors.text_secondary);
    title.set_font(1);
    title.set_font_size(14);
    head.add(&title);
    let add = anyui::IconButton::new("");
    add.set_dock(anyui::DOCK_RIGHT);
    add.set_margin(0, 12, 4, 12);
    add.set_size(30, 30);
    add.set_flat_style(true);
    add.set_system_icon("plus", anyui::IconType::Outline, colors.text_secondary, 18);
    add.set_tooltip(tr("Add Account"));
    add.on_click(move |_| on_add());
    head.add(&add);

    let tree = anyui::TreeView::new(220, 500);
    tree.set_dock(anyui::DOCK_FILL);
    tree.set_color(colors.sidebar_bg);
    tree.set_text_color(colors.text);
    tree.set_row_height(34);
    let menu = anyui::ContextMenu::new("Refresh Folder|Check Mail|-|Compose|-|Add Account|Remove Account|-|New Folder...|Delete Folder|Move Folder Up|Move Folder Down");
    tree.set_context_menu(&menu);
    panel.add(&tree);
    (panel, tree, menu)
}
