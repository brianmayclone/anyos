// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! The window of the filters: rules in the side bar, the form of the chosen
//! rule in the middle, and the actions for the window at the bottom.

use anyos_std::{format, i18n::t, String};
use libanyui_client as anyui;
use anyui::{form, Widget};

use super::dialog::{join_items, field_label, op_label, Ui, FIELDS, OPS};

/// Where the controls of a line begin, next to its caption.
const CAPTION_W: i32 = 170;
const SIDE_W: u32 = 210;

/// Everything that can be pressed.
#[derive(Clone, Copy)]
pub(super) struct Buttons {
    pub new: anyui::IconButton,
    pub delete: anyui::IconButton,
    pub up: anyui::IconButton,
    pub down: anyui::IconButton,
    pub duplicate: anyui::IconButton,
    pub condition: anyui::Button,
    pub group: anyui::Button,
    pub remove: anyui::Button,
    pub apply: anyui::Button,
    pub add_action: anyui::Button,
    pub remove_action: anyui::Button,
    pub preview: anyui::Button,
    pub log: anyui::Button,
    pub cancel: anyui::Button,
    pub save: anyui::Button,
    pub run: anyui::Button,
}

fn width(text: &str) -> u32 {
    (anyui::measure_text(text, 0, 13).0 + 32).max(84)
}

/// A line of a card without a caption, for several controls side by side.
fn strip(card: &anyui::Card, height: u32) -> anyui::View {
    let row = anyui::View::new();
    row.set_dock(anyui::DOCK_TOP);
    row.set_size(400, height);
    row.set_margin(12, 0, 12, 0);
    card.add(&row);
    row
}

/// A control in such a line. The one with `DOCK_FILL` comes last.
fn place(row: &anyui::View, control: &anyui::Control, dock: u32, w: u32) {
    control.set_dock(dock);
    control.set_size(w, 28);
    control.set_margin(4, 6, 4, 6);
    row.add(control);
}

fn button(row: &anyui::View, text: &str, dock: u32) -> anyui::Button {
    let button = anyui::Button::new(text);
    place(row, &button, dock, width(text));
    button
}

/// A list that fills the width of its card.
fn list(card: &anyui::Card, control: &anyui::Control, height: u32) {
    control.set_dock(anyui::DOCK_TOP);
    control.set_size(400, height);
    control.set_margin(12, 12, 12, 4);
    card.add(control);
}

/// The accounts behind a first entry with another meaning.
fn accounts(first: &str) -> String {
    let mut items = String::from(first);
    for a in &crate::app().config.accounts {
        items.push('|');
        items.push_str(a.label());
    }
    items
}

fn choice(card: &anyui::Card, title: &str, items: &str, last: bool) -> anyui::ComboBox {
    let combo = anyui::ComboBox::new();
    combo.set_items(items);
    combo.set_selected_index(Some(0));
    combo.set_dock(anyui::DOCK_FILL);
    combo.set_margin(CAPTION_W, 8, 0, 8);
    form::line(card, title, last).add(&combo);
    combo
}

pub(super) fn build(win: &anyui::Window) -> (Ui, Buttons) {
    let tc = crate::tc();

    // The window as a whole
    let foot = form::footer(win);
    let action = |text: &str, dock| form::action(&foot, text, width(text), dock);
    let run = action(t("Save and run now"), anyui::DOCK_RIGHT);
    form::primary(&run);
    let save = action(t("Save"), anyui::DOCK_RIGHT);
    let cancel = action(t("Cancel"), anyui::DOCK_RIGHT);
    let preview = action(t("Preview"), anyui::DOCK_LEFT);
    let log = action(t("Log"), anyui::DOCK_LEFT);
    let msg = anyui::Label::new("");
    msg.set_dock(anyui::DOCK_BOTTOM);
    msg.set_size(400, 20);
    msg.set_margin(24, 4, 24, 0);
    msg.set_font_size(12);
    msg.set_text_color(tc.text);
    win.add(&msg);

    // The rules
    let side = anyui::View::new();
    side.set_dock(anyui::DOCK_LEFT);
    side.set_size(SIDE_W, 400);
    side.set_color(tc.sidebar_bg);
    win.add(&side);
    let title = anyui::Label::new(t("Rules"));
    title.set_dock(anyui::DOCK_TOP);
    title.set_size(SIDE_W, 20);
    title.set_margin(16, 14, 8, 6);
    title.set_font_size(12);
    title.set_text_color(tc.text_secondary);
    side.add(&title);
    let tools = anyui::Toolbar::new();
    tools.set_dock(anyui::DOCK_BOTTOM);
    tools.set_size(SIDE_W, 44);
    tools.set_padding(8, 7, 8, 7);
    tools.set_color(tc.sidebar_bg);
    side.add(&tools);
    let new = tools.add_tool("plus", t("New rule"));
    let delete = tools.add_tool("trash", t("Delete"));
    let duplicate = tools.add_tool("copy", t("Duplicate"));
    let up = tools.add_tool("arrow-up", t("Up"));
    let down = tools.add_tool("arrow-down", t("Down"));
    let rules = anyui::ListBox::new("");
    rules.set_dock(anyui::DOCK_FILL);
    rules.set_margin(8, 0, 8, 4);
    side.add(&rules);

    // The chosen rule
    let page = form::page(win);
    let (_, card) = form::section(&page, t("General"));
    let name = form::field(&card, t("Name"), "", false);
    let account = choice(&card, t("Account"), &accounts(t("All accounts")), false);
    let folder = form::field(&card, t("Folder"), t("INBOX (list, * = all folders)"), false);
    let enabled = form::toggle(&card, t("Enabled"), false, false);
    let stop = form::toggle(&card, t("Stop after match"), false, false);
    let after = form::toggle(&card, t("Run only if the previous rule ran successfully"), false, true);

    let (_, card) = form::section(&page, t("Conditions"));
    let tree = anyui::TreeView::new(400, 130);
    list(&card, &tree, 130);
    let row = strip(&card, 40);
    let condition = button(&row, t("Add condition"), anyui::DOCK_LEFT);
    let group = button(&row, t("Add group"), anyui::DOCK_LEFT);
    let remove = button(&row, t("Remove"), anyui::DOCK_LEFT);
    let row = strip(&card, 40);
    let combo = |items: &str, w: u32| {
        let combo = anyui::ComboBox::new();
        combo.set_items(items);
        place(&row, &combo, anyui::DOCK_LEFT, w);
        combo
    };
    let logic = combo(&format!("{}|{}", t("AND"), t("OR")), 140);
    let field = combo(&join_items(&FIELDS, field_label), 140);
    let op = combo(&join_items(&OPS, op_label), 150);
    let arg = anyui::TextField::new();
    arg.set_placeholder(t("Header name"));
    arg.set_visible(false);
    place(&row, &arg, anyui::DOCK_LEFT, 110);
    let value = anyui::TextField::new();
    value.set_placeholder(t("Value (list: a, b, c)"));
    place(&row, &value, anyui::DOCK_FILL, 100);
    let row = strip(&card, 44);
    let apply = button(&row, t("Apply"), anyui::DOCK_RIGHT);
    let not = anyui::Checkbox::new(t("NOT"));
    place(&row, &not, anyui::DOCK_LEFT, 120);
    for line in t("Wildcards: * and ?   Regex: case-insensitive   List: comma separated, e.g. a@x.de, *@y.de, z.com").split("   ") {
        form::note(&page, line).set_margin(38, 0, 24, 0);
    }
    form::note(&page, t("Number fields: greater/less than or equals. Yes/no fields: operator 'is', value yes or no."));

    let (_, card) = form::section(&page, t("Actions"));
    let actions = anyui::ListBox::new("");
    list(&card, &actions, 84);
    let row = strip(&card, 40);
    let add_action = button(&row, t("Add action"), anyui::DOCK_RIGHT);
    let act_kind = anyui::ComboBox::new();
    let kinds = ["Move to", "Mark as read", "Star", "Move to Trash", "Tag", "Redirect to", "Copy to"];
    act_kind.set_items(&join_items(&kinds, t));
    act_kind.set_selected_index(Some(0));
    place(&row, &act_kind, anyui::DOCK_LEFT, 170);
    let act_folder = anyui::TextField::new();
    act_folder.set_placeholder(t("Folder / colour / address"));
    place(&row, &act_folder, anyui::DOCK_FILL, 100);
    let row = strip(&card, 40);
    let remove_action = button(&row, t("Remove action"), anyui::DOCK_LEFT);
    let act_account = choice(&card, t("Target account"), &accounts(t("Same account as the message")), false);
    let create = form::toggle(&card, t("Create missing target folders (otherwise the filter fails)"), false, true);

    // One click adds a condition or an action; favourites first, then most used.
    let (_, card) = form::section(&page, t("Quick conditions (click = add)"));
    let q_conds = anyui::ListBox::new("");
    list(&card, &q_conds, 180);
    let (_, card) = form::section(&page, t("Quick actions (click = add)"));
    let q_acts = anyui::ListBox::new("");
    list(&card, &q_acts, 120);
    let q_edit = form::toggle(&card, t("Edit favourites (click = toggle star)"), false, true);
    form::note(&page, t("Starred entries come first, then the most used ones."));

    (
        Ui {
            list: rules, name, folder, account, enabled, stop, create, after, tree, logic, field, op, value, arg, not,
            actions, act_kind, act_folder, act_account, msg, q_conds, q_acts, q_edit,
        },
        Buttons {
            new, delete, up, down, duplicate, condition, group, remove, apply, add_action, remove_action,
            preview, log, cancel, save, run,
        },
    )
}
