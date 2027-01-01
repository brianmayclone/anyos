// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The column on the left: small pictures of the pages, or the headings of the text.

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::t;
use libanyui_client as ui;
use libdocument::edit::Place;
use libdocument::layout::Address;
use libpages::{Heading, Reaction};
use ui::Widget;

use crate::inspector::parts::{paint, Role};
use crate::{app, HOST};

const WIDTH: u32 = 176;
const MARGIN: i32 = 10;

pub struct Side {
    panel: ui::View,
    head: ui::View,
    tabs: ui::SegmentedControl,
    tree: ui::TreeView,
    none: ui::Label,
    shown: bool,
    /// The headings and the number of the paragraph of each.
    list: Vec<(usize, Heading)>,
    /// Which of them are open.
    open: Vec<bool>,
    /// The version of the text that the list is from.
    version: Option<u64>,
}

impl Side {
    pub fn new(win: &ui::Window, thumbs: &ui::ScrollView) -> Self {
        let panel = ui::View::new();
        panel.set_dock(ui::DOCK_LEFT);
        panel.set_size(WIDTH, 300);
        paint(&panel, Role::Ground);
        let head = ui::View::new();
        head.set_dock(ui::DOCK_TOP);
        head.set_size(WIDTH, 48);
        paint(&head, Role::Ground);
        let tabs = ui::SegmentedControl::new(&alloc::format!("{}|{}", t("Pages"), t("Headings")));
        tabs.set_position(MARGIN, 10);
        tabs.set_size(WIDTH - 2 * MARGIN as u32, 28);
        tabs.on_active_changed(|_| {
            let side = &app().side;
            side.show(side.shown);
        });
        head.add(&tabs);
        panel.add(&head);

        let none = ui::Label::new(t("Paragraphs with a heading style appear here."));
        none.set_dock(ui::DOCK_TOP);
        none.set_size(WIDTH, 80);
        none.set_margin(MARGIN + 4, 6, MARGIN, 0);
        none.set_font_size(12);
        none.set_visible(false);
        paint(&none, Role::Quiet);
        panel.add(&none);

        let tree = ui::TreeView::new(WIDTH, 300);
        tree.set_dock(ui::DOCK_FILL);
        tree.set_indent_width(12);
        tree.set_row_height(26);
        tree.set_visible(false);
        paint(&tree, Role::Ground);
        tree.on_selection_changed(|e| app().side.chosen(e.index as usize));
        tree.on_node_clicked(|_| app().focus());
        tree.on_enter(|_| app().focus());
        panel.add(&tree);
        thumbs.set_dock(ui::DOCK_FILL);
        panel.add(thumbs);
        win.add(&panel);
        Self { panel, head, tabs, tree, none, shown: true, list: Vec::new(), open: Vec::new(), version: None }
    }

    pub fn is_shown(&self) -> bool {
        self.shown
    }

    /// PDF files have only the pages.
    fn has_headings(&self) -> bool {
        app().pdf.is_none() && self.tabs.get_state() == 1
    }

    fn show(&self, on: bool) {
        let headings = self.has_headings();
        self.panel.set_visible(on);
        self.tree.set_visible(headings && !self.list.is_empty());
        self.none.set_visible(headings && self.list.is_empty());
        app().view.thumbs.show(on && !headings);
    }

    pub fn set(&mut self, on: bool) {
        self.shown = on;
        self.show(on);
    }

    /// Another document is in the window.
    pub fn opened(&mut self) {
        self.version = None;
        self.head.set_visible(app().pdf.is_none());
        self.show(self.shown);
    }

    /// The commands for PDF files show and hide only the pages.
    pub fn follow_pages(&mut self) {
        let on = app().view.thumbs.is_visible();
        if self.shown != on {
            self.shown = on;
            self.panel.set_visible(on);
        }
    }

    /// Brings the headings in line with the text. `rests`: nobody is writing now.
    pub fn refresh(&mut self, rests: bool) {
        if !self.shown || !self.has_headings() {
            return;
        }
        let text = &app().text;
        let version = Some(text.editor.version());
        if self.version != version && (rests || self.version.is_none()) {
            self.version = version;
            self.fill(text.headings());
            self.show(true);
        }
        // The heading above the caret.
        let caret = &text.editor.selection().caret.address;
        let now = match caret.path.first() {
            Some(block) if caret.story == 0 => self.list.iter().rposition(|h| h.0 <= *block as usize),
            _ => None,
        };
        let now = now.map_or(u32::MAX, |n| n as u32);
        if self.tree.selected() != now {
            self.tree.set_selected(now);
        }
    }

    fn fill(&mut self, list: Vec<(usize, Heading)>) {
        let old = core::mem::replace(&mut self.list, list);
        let same = |a: &Heading, b: &Heading| a.level == b.level && a.text == b.text;
        if old.len() == self.list.len() && old.iter().zip(&self.list).all(|(a, b)| same(&a.1, &b.1)) {
            return;
        }
        // What the user has closed stays closed, also behind a change.
        let mut closed: Vec<&Heading> = old.iter().zip(&self.open).filter(|o| !o.1).map(|o| &o.0 .1).collect();
        let scroll = self.tree.scroll();
        self.tree.clear();
        self.open.clear();
        let mut above: Vec<(u8, u32)> = Vec::new();
        for (_, heading) in &self.list {
            above.retain(|a| a.0 < heading.level);
            let name: String = heading.text.chars().map(|c| if c.is_whitespace() || c.is_control() { ' ' } else { c }).collect();
            let node = match above.last() {
                Some((_, parent)) => self.tree.add_child(*parent, name.trim()),
                None => self.tree.add_root(name.trim()),
            };
            above.push((heading.level, node));
            let known = closed.iter().position(|c| same(c, heading));
            if let Some(known) = known {
                closed.remove(known);
            }
            self.open.push(known.is_none());
        }
        for (node, open) in self.open.iter().enumerate() {
            self.tree.set_expanded(node as u32, *open);
        }
        self.tree.set_scroll(scroll);
    }

    /// A row was chosen, or its children were shown or hidden.
    fn chosen(&mut self, index: usize) {
        let mut turned = false;
        for (node, open) in self.open.iter_mut().enumerate() {
            let now = self.tree.is_expanded(node as u32);
            turned |= core::mem::replace(open, now) != now;
        }
        let Some((block, _)) = self.list.get(index).filter(|_| !turned) else { return };
        let text = &mut app().text;
        // The list can be older than the text.
        let address = Address::body(*block);
        if text.editor.paragraph(&address).is_none() {
            return;
        }
        text.chosen = None;
        text.editor.pause();
        text.editor.place(Place::new(address, 0), false);
        let done: Reaction = text.moved();
        HOST.react(done);
    }
}
