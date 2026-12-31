//! The sources on the left. Those of foreign programs appear once they have messages.
use crate::{app, refilter};
use anyos_std::{i18n, Vec};
use libanyui_client as ui;
use libsyslog::{Origin, Section, Store};
use ui::Widget;

const WIDTH: u32 = 210;

/// Name, symbol, and whether it is there without any message.
const SOURCES: [(Section, &str, &str, bool); 10] = [
    (Section::All, "All Messages", "list", true),
    (Section::Crashes, "Crashes", "alert-triangle", true),
    (Section::From(Origin::System), "System", "device-desktop", true),
    (Section::From(Origin::Services), "Services", "settings", true),
    (Section::From(Origin::Programs), "Applications", "apps", true),
    (Section::From(Origin::Kernel), "Kernel", "cpu", true),
    (Section::From(Origin::Linux), "Linux programs", "terminal", false),
    (Section::From(Origin::Windows), "Windows programs", "app-window", false),
    (Section::From(Origin::Mac), "Mac programs", "app-window", false),
    (Section::From(Origin::Android), "Android programs", "device-mobile", false),
];

pub struct Sidebar {
    tree: ui::TreeView,
    /// Rows as indices of `SOURCES`.
    rows: Vec<usize>,
}

impl Sidebar {
    pub fn new(win: &ui::Window) -> Self {
        let colors = ui::theme::colors();
        let panel = ui::View::new();
        panel.set_dock(ui::DOCK_LEFT);
        panel.set_size(WIDTH, 400);
        panel.set_color(colors.sidebar_bg);
        win.add(&panel);
        let head = ui::Label::new(i18n::t("Sources"));
        head.set_dock(ui::DOCK_TOP);
        head.set_size(WIDTH, 22);
        head.set_font_size(12);
        head.set_text_color(colors.text_secondary);
        head.set_padding(16, 3, 8, 0);
        head.set_margin(0, 10, 0, 2);
        panel.add(&head);
        let tree = ui::TreeView::new(WIDTH, 400);
        tree.set_dock(ui::DOCK_FILL);
        tree.set_color(colors.sidebar_bg);
        tree.set_text_color(colors.text);
        tree.set_row_height(32);
        // Grey as in Finder. Blue is for the chosen row of the list.
        tree.set_style(ui::STYLE_ACTIVE_BG, colors.control_bg);
        tree.set_style(ui::STYLE_ACTIVE_TEXT, colors.text);
        panel.add(&tree);
        tree.on_selection_changed(|e| {
            let a = app();
            let Some(&source) = a.sidebar.rows.get(e.index as usize) else { return };
            if a.filter.section != SOURCES[source].0 {
                a.filter.section = SOURCES[source].0;
                refilter();
            }
        });
        Sidebar { tree, rows: Vec::new() }
    }

    pub fn update(&mut self, store: &Store) {
        let rows: Vec<usize> = SOURCES.iter().enumerate()
            .filter(|(i, (section, _, _, always))| *always || self.rows.contains(i) || store.records().iter().any(|r| section.holds(r)))
            .map(|(i, _)| i).collect();
        if rows == self.rows {
            return;
        }
        self.rows = rows;
        let chosen = app().filter.section;
        let accent = ui::theme::colors().accent;
        self.tree.clear();
        for &i in &self.rows {
            let (section, name, symbol, _) = SOURCES[i];
            let node = self.tree.add_root(i18n::t(name));
            self.tree.set_node_symbol(node, symbol, accent);
            if section == chosen {
                self.tree.set_selected(node);
            }
        }
    }

    /// For the menu: the source at this place of all sources.
    pub fn choose(&self, section: Section) {
        let Some(row) = self.rows.iter().position(|&i| SOURCES[i].0 == section) else { return };
        self.tree.set_selected(row as u32);
        let a = app();
        a.filter.section = section;
        refilter();
    }
}
