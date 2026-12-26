//! The tree of callers or types in the side bar.
use alloc::{format, string::String, vec::Vec};
use core::cell::Cell;

use anyos_std::i18n::t;
use libanyui_client as ui;
use ui::Widget;

use crate::logic::{
    lsp::relatives::Direction,
    relation_tree::State,
    relations::{self, Relations},
    suggest,
};

/// The two directions of each kind, in the order of the switch.
const OF_CALLS: [Direction; 2] = [Direction::Callers, Direction::Calls];
const OF_TYPES: [Direction; 2] = [Direction::Derived, Direction::Bases];
/// A click that opened or closed an entry is reported twice within this time.
const SAME_CLICK: u32 = 150;

pub struct RelationsPanel {
    pub panel: ui::View,
    title: ui::Label,
    calls: ui::SegmentedControl,
    types: ui::SegmentedControl,
    status: ui::Label,
    tree: ui::TreeView,
    /// The entry of each row. Rows with a remark have none.
    rows: Vec<Option<usize>>,
    toggled: Cell<u32>,
    /// The entry opened last, and how often.
    turn: Cell<(usize, usize)>,
}

impl RelationsPanel {
    pub fn new() -> Self {
        let tc = ui::theme::colors();
        let panel = ui::View::new();
        panel.set_dock(ui::DOCK_FILL);
        panel.set_color(tc.sidebar_bg);
        let title = super::title(t("Callers"));
        panel.add(&title);
        let switch = |names: [&str; 2]| {
            let switch = ui::SegmentedControl::new(&names.join("|"));
            switch.set_dock(ui::DOCK_TOP);
            switch.set_size(200, 28);
            switch.set_margin(10, 2, 10, 6);
            panel.add(&switch);
            switch
        };
        let calls = switch([t("Called By"), t("Calls")]);
        let types = switch([t("Derived"), t("Base Types")]);
        let status = ui::Label::new("");
        status.set_dock(ui::DOCK_TOP);
        status.set_size(200, 20);
        status.set_margin(14, 2, 8, 4);
        status.set_font_size(12);
        status.set_text_color(tc.text_secondary);
        panel.add(&status);
        let tree = ui::TreeView::new(200, 300);
        tree.set_dock(ui::DOCK_FILL);
        tree.set_color(tc.sidebar_bg);
        tree.set_indent_width(14);
        tree.set_row_height(24);
        panel.add(&tree);
        Self { panel, title, calls, types, status, tree, rows: Vec::new(), toggled: Cell::new(0), turn: Cell::new((usize::MAX, 0)) }
    }

    pub fn wire(&self) {
        self.calls.on_active_changed(|e| relations::look(OF_CALLS[e.index.min(1) as usize]));
        self.types.on_active_changed(|e| relations::look(OF_TYPES[e.index.min(1) as usize]));
        self.tree.on_selection_changed(|_| {
            crate::app().relations_panel.follow();
        });
        self.tree.on_node_clicked(|_| {
            let panel = &crate::app().relations_panel;
            let now = anyos_std::sys::uptime_ms();
            if !panel.follow() && now.wrapping_sub(panel.toggled.get()) > SAME_CLICK {
                panel.open();
            }
        });
        self.tree.on_enter(|_| crate::app().relations_panel.open());
    }

    fn open(&self) {
        let Some(Some(node)) = self.rows.get(self.tree.selected() as usize).copied() else { return };
        let (last, turn) = self.turn.get();
        let turn = if last == node { turn + 1 } else { 0 };
        self.turn.set((node, turn));
        relations::open(node, turn);
    }

    /// Takes over what the user opened or closed.
    fn follow(&self) -> bool {
        let nodes = &mut crate::app().relations.tree.nodes;
        let mut any = false;
        for (row, node) in self.rows.iter().enumerate() {
            let Some(node) = node.and_then(|n| nodes.get_mut(n)) else { continue };
            let open = self.tree.is_expanded(row as u32);
            if node.open != open {
                node.open = open;
                any = true;
            }
        }
        if any {
            self.toggled.set(anyos_std::sys::uptime_ms());
            relations::ask_on();
        }
        any
    }

    pub fn show(&mut self, relations: &Relations, status: &str) {
        let tc = ui::theme::colors();
        let of_types = relations.direction.of_types();
        self.title.set_text(if of_types { t("Type Hierarchy") } else { t("Callers") });
        self.calls.set_visible(!of_types && relations.both);
        self.types.set_visible(of_types);
        let (switch, order) = if of_types { (&self.types, OF_TYPES) } else { (&self.calls, OF_CALLS) };
        switch.set_state(u32::from(order[1] == relations.direction));
        self.status.set_text(status);
        self.status.set_visible(!status.is_empty());

        let selected = self.rows.get(self.tree.selected() as usize).copied().flatten();
        let scroll = self.tree.scroll();
        self.tree.clear();
        self.rows.clear();
        let tree = &relations.tree;
        if tree.nodes.is_empty() {
            self.turn.set((usize::MAX, 0));
        }
        let mut place = alloc::vec![0u32; tree.nodes.len()];
        let mut icons: Vec<(&str, Option<ui::Icon>)> = Vec::new();
        for index in tree.rows() {
            let node = &tree.nodes[index];
            let text = label(node);
            let row = match node.parent {
                Some(parent) => self.tree.add_child(place[parent], &text),
                None => self.tree.add_root(&text),
            };
            place[index] = row;
            self.rows.push(Some(index));
            let (icon, tint) = suggest::symbol_icon(node.relative.kind);
            if !icons.iter().any(|i| i.0 == icon) {
                icons.push((icon, ui::Icon::system(icon, ui::IconType::Outline, tint, 16)));
            }
            if let Some(icon) = icons.iter().find(|i| i.0 == icon).and_then(|i| i.1.as_ref()) {
                self.tree.set_node_icon(row, &icon.pixels, icon.width, icon.height);
            }
            if node.again {
                self.tree.set_node_text_color(row, tc.text_secondary);
            }
            let remark = match node.state {
                State::Known if status.is_empty() && node.parent.is_none() && tree.below(Some(index)).next().is_none() => Some(nothing(relations.direction)),
                State::Known => None,
                _ => Some(t("Searching…")),
            };
            if let Some(remark) = remark {
                let row = self.tree.add_child(row, remark);
                self.tree.set_node_text_color(row, tc.text_secondary);
                self.rows.push(None);
            }
            self.tree.set_expanded(row, node.open);
            if selected == Some(index) {
                self.tree.set_selected(row);
            }
        }
        self.tree.set_scroll(scroll);
    }
}

fn nothing(direction: Direction) -> &'static str {
    match direction {
        Direction::Callers => t("Not called in this project"),
        Direction::Calls => t("Calls nothing"),
        Direction::Derived => t("No derived types"),
        Direction::Bases => t("No base types"),
    }
}

/// The name and where it is, such as "main   main.c:12".
fn label(node: &crate::logic::relation_tree::Node) -> String {
    let relative = &node.relative;
    // The server of Java adds what a function returns.
    let mut text = String::from(relative.name.split(" : ").next().unwrap_or(""));
    if node.again {
        text.push_str(" \u{21BA}");
    }
    if relative.path.starts_with("jdt:") {
        return text;
    }
    let line = relative.calls.first().unwrap_or(&relative.at).line + 1;
    text.push_str(&format!("   {}:{line}", crate::util::path::basename(&relative.path)));
    if relative.calls.len() > 1 {
        text.push_str(&format!(" ({})", relative.calls.len()));
    }
    text
}
