#![no_std]
#![no_main]

mod icons;
mod inventory;
mod model;

use alloc::{format, rc::Rc, string::String, vec::Vec};
use anyos_std::i18n;
use core::cell::RefCell;
use inventory::Device;
use libanyui_client as ui;
use model::{Binding, Class};
use ui::Widget;

anyos_std::entry!(main);

fn de() -> bool {
    i18n::lang().starts_with("de")
}
fn t(en: &'static str, german: &'static str) -> &'static str {
    if de() {
        german
    } else {
        en
    }
}

fn place(widget: &impl Widget, x: u32, y: u32, w: u32, h: u32) {
    let c = ui::Control::from_id(widget.id());
    c.set_position(x as i32, y as i32);
    c.set_size(w, h);
}

fn label(size: u32, bold: bool) -> ui::Label {
    let l = ui::Label::new("");
    l.set_font_size(size);
    if bold {
        l.set_font(1);
    }
    l
}

struct Row {
    key: ui::Label,
    value: ui::Label,
    line: ui::View,
}

#[derive(Clone, Copy)]
enum Node {
    Group(Class),
    Item(usize),
}

struct Manager {
    win: ui::Window,
    search: ui::SearchField,
    tree: ui::TreeView,
    expand: ui::Button,
    refresh: ui::Button,
    copy: ui::Button,
    report: String,
    summary: ui::Label,
    picture: ui::ImageView,
    heading: ui::Label,
    caption: ui::Label,
    panel: ui::Card,
    rows: Vec<Row>,
    devices: Vec<Device>,
    nodes: Vec<Node>,
}

impl Manager {
    fn new() -> Self {
        let (_, _, w, h) = ui::work_area();
        let win = ui::Window::new(
            t("Device Manager", "Gerätemanager"),
            -1,
            -1,
            w.saturating_sub(28).min(872),
            h.saturating_sub(60).min(548),
        );
        win.set_min_size(720, 456);
        let search = ui::SearchField::new();
        search.set_placeholder(t(
            "Find a device or hardware ID",
            "Gerät oder Hardware-ID suchen",
        ));
        let tree = ui::TreeView::new(340, 420);
        tree.set_row_height(25);
        tree.set_indent_width(18);
        let expand = ui::Button::new("");
        let refresh = ui::Button::new(t("Refresh", "Aktualisieren"));
        let copy = ui::Button::new("");
        let summary = label(13, false);
        let picture = ui::ImageView::new(56, 56);
        let heading = label(21, true);
        let caption = label(14, false);
        let panel = ui::Card::new();
        win.add(&tree);
        win.add(&search);
        win.add(&expand);
        win.add(&refresh);
        win.add(&copy);
        win.add(&summary);
        win.add(&picture);
        win.add(&heading);
        win.add(&caption);
        win.add(&panel);
        let mut rows = Vec::new();
        for _ in 0..7 {
            let key = label(13, false);
            let value = label(13, true);
            let line = ui::View::new();
            panel.add(&line);
            panel.add(&key);
            panel.add(&value);
            rows.push(Row { key, value, line });
        }
        Self {
            win,
            search,
            tree,
            expand,
            refresh,
            copy,
            report: String::new(),
            summary,
            picture,
            heading,
            caption,
            panel,
            rows,
            devices: Vec::new(),
            nodes: Vec::new(),
        }
    }

    fn layout(&self) {
        let (w, h) = self.win.get_size();
        let (w, h) = (w.max(720), h.max(456));
        let left = (w * 40 / 100).clamp(298, 460);
        let x = left + 36;
        let right = w - x - 20;
        place(&self.search, 14, 13, left, 30);
        place(&self.tree, 14, 95, left, h - 110);
        place(&self.copy, 14, 55, left, 30);
        place(&self.summary, x, 20, right.saturating_sub(250), 22);
        place(&self.expand, w - 268, 13, 126, 30);
        place(&self.refresh, w - 132, 13, 112, 30);
        place(&self.picture, x + 4, 74, 56, 56);
        place(&self.heading, x + 78, 75, right - 78, 31);
        place(&self.caption, x + 78, 107, right - 78, 24);
        let stride = ((h - 178) / 7).clamp(38, 51);
        place(&self.panel, x, 157, right, stride * 7 + 6);
        for (i, r) in self.rows.iter().enumerate() {
            let top = 3 + i as u32 * stride;
            let y = top + (stride - 16) / 2;
            place(&r.key, 16, y, 126, 19);
            place(&r.value, 146, y, right - 158, 19);
            place(&r.line, 15, top, right - 30, 1);
        }
    }

    fn details(&self) {
        // Keep the details pane in sync when a user folds the selected device away.
        let selected = self.tree.selected() as usize;
        if let Some(Node::Item(_)) = self.nodes.get(selected) {
            if let Some(group) = self.nodes[..selected]
                .iter()
                .rposition(|n| matches!(n, Node::Group(_)))
            {
                if !self.tree.is_expanded(group as u32) {
                    self.tree.set_selected(group as u32);
                }
            }
        }
        let tc = ui::theme::colors();
        self.caption.set_text_color(tc.text_secondary);
        self.summary.set_text_color(tc.text_secondary);
        let mut fields: Vec<(&str, String)> = Vec::new();
        let mut state = Binding::Detected;
        let mut class = None;
        match self.nodes.get(self.tree.selected() as usize) {
            Some(Node::Item(idx)) => {
                let d = &self.devices[*idx];
                class = Some(d.class);
                state = d.binding;
                self.heading.set_text(&d.name);
                self.caption.set_text(d.class.label(de()));
                let status = match state {
                    Binding::Bound => t("Driver bound", "Treiber zugeordnet"),
                    Binding::Detected => t("Detected", "Erkannt"),
                    Binding::Missing => t("No driver bound", "Kein Treiber zugeordnet"),
                    Binding::Failed => t(
                        "Driver initialization failed",
                        "Treiberstart fehlgeschlagen",
                    ),
                };
                fields.push((t("Status", "Status"), status.into()));
                fields.extend(d.properties.iter().cloned());
            }
            Some(Node::Group(group)) => {
                class = Some(*group);
                self.heading.set_text(group.label(de()));
                self.caption.set_text(t("Device class", "Geräteklasse"));
                let count = |state: Option<Binding>| {
                    self.devices
                        .iter()
                        .filter(|d| d.class == *group && state.is_none_or(|s| s == d.binding))
                        .count()
                };
                fields.push((t("Devices", "Geräte"), format!("{}", count(None))));
                fields.push((
                    t("Driver bound", "Mit Treiber"),
                    format!("{}", count(Some(Binding::Bound))),
                ));
                fields.push((
                    t("No driver", "Ohne Treiber"),
                    format!("{}", count(Some(Binding::Missing))),
                ));
                fields.push((
                    t("Failed", "Fehler"),
                    format!("{}", count(Some(Binding::Failed))),
                ));
                fields.push((
                    t("Detected", "Erkannt"),
                    format!("{}", count(Some(Binding::Detected))),
                ));
            }
            None => {
                self.heading
                    .set_text(t("No devices found", "Keine Geräte gefunden"));
                self.caption.set_text(t(
                    "Try another search or refresh.",
                    "Suche ändern oder aktualisieren.",
                ));
            }
        }
        self.picture.set_visible(class.is_some());
        if let Some(kind) = class {
            let size = ui::dpi::scale_size(56, ui::theme::get_scale_factor());
            self.picture
                .set_pixels(&icons::pixels(kind, state, size), size, size);
        }
        let h = ((self.win.get_size().1.max(456) - 178) / 7).clamp(38, 51);
        let (w, _) = self.panel.get_size();
        self.panel.set_visible(!fields.is_empty());
        if !fields.is_empty() {
            self.panel.set_size(w, h * fields.len() as u32 + 6);
        }
        for (i, row) in self.rows.iter().enumerate() {
            row.key.set_visible(i < fields.len());
            row.value.set_visible(i < fields.len());
            row.line.set_visible(i > 0 && i < fields.len());
            if let Some((name, value)) = fields.get(i) {
                row.line.set_color(tc.separator);
                row.key.set_text_color(tc.text_secondary);
                row.key.set_text(name);
                row.value.set_text(value);
                row.value.set_text_color(if i != 0 {
                    tc.text
                } else {
                    match state {
                        Binding::Bound => tc.success,
                        Binding::Missing => tc.warning,
                        Binding::Failed => tc.destructive,
                        _ => tc.text,
                    }
                });
            }
        }
    }

    fn expanded(&self) -> bool {
        self.nodes
            .iter()
            .enumerate()
            .all(|(i, node)| !matches!(node, Node::Group(_)) || self.tree.is_expanded(i as u32))
    }

    fn update_button(&self) {
        self.expand.set_enabled(!self.nodes.is_empty());
        self.expand.set_text(if self.expanded() {
            t("Collapse all", "Alle zuklappen")
        } else {
            t("Expand all", "Alle aufklappen")
        });
    }

    fn populate(&mut self, refresh: bool) {
        let selected = self
            .nodes
            .get(self.tree.selected() as usize)
            .map(|node| match node {
                Node::Group(group) => group.label(false).into(),
                Node::Item(i) => self.devices[*i].key.clone(),
            });
        let previous: Vec<(Class, bool)> = self
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(i, node)| match node {
                Node::Group(group) => Some((*group, self.tree.is_expanded(i as u32))),
                _ => None,
            })
            .collect();
        if refresh {
            self.devices = inventory::scan();
            // The search field filters the tree only.
            self.report = model::driver_report(
                self.devices.iter().filter_map(|d| d.hardware.map(|h| (d.binding, h))),
            );
            self.copy.set_enabled(!self.report.is_empty());
        }
        self.copy.set_text(t("Copy all driver issues", "Alle Treiberprobleme kopieren"));
        let mut buf = [0; 240];
        let n = self.search.get_text(&mut buf) as usize;
        let query = String::from_utf8_lossy(&buf[..n.min(buf.len())])
            .trim()
            .to_lowercase();
        self.nodes.clear();
        self.tree.clear();
        let size = ui::dpi::scale_size(16, ui::theme::get_scale_factor());
        let mut current = None;
        let mut parent = 0;
        let mut icon = Vec::new();
        let mut pick = None;
        let mut count = 0;
        let mut issues = 0;
        for (i, d) in self.devices.iter().enumerate() {
            let class = d.class.label(de());
            if !query.is_empty()
                && !d.name.to_lowercase().contains(&query)
                && !class.to_lowercase().contains(&query)
                && !d
                    .properties
                    .iter()
                    .any(|(_, v)| v.to_lowercase().contains(&query))
            {
                continue;
            }
            if current != Some(d.class) {
                current = Some(d.class);
                parent = self.tree.add_root(class);
                self.nodes.push(Node::Group(d.class));
                icon = icons::pixels(d.class, Binding::Detected, size);
                self.tree.set_node_icon(parent, &icon, size, size);
                self.tree.set_node_style(parent, 1);
                if selected.as_deref() == Some(d.class.label(false)) {
                    pick = Some(parent);
                }
            }
            let name = if let Some(address) = d.key.strip_prefix("pci-") {
                if self
                    .devices
                    .iter()
                    .any(|other| other.key != d.key && other.name == d.name)
                {
                    format!("{} · {address}", d.name)
                } else {
                    d.name.clone()
                }
            } else {
                d.name.clone()
            };
            let node = self.tree.add_child(parent, &name);
            self.nodes.push(Node::Item(i));
            count += 1;
            if d.binding.problem() {
                issues += 1;
                self.tree
                    .set_node_icon(node, &icons::pixels(d.class, d.binding, size), size, size);
            } else {
                self.tree.set_node_icon(node, &icon, size, size);
            }
            if selected.as_deref() == Some(d.key.as_str()) {
                pick = Some(node);
            }
            let expand = !query.is_empty()
                || previous.iter().find(|(group, _)| *group == d.class).map_or(
                    parent == 0
                        || self
                            .devices
                            .iter()
                            .any(|other| other.class == d.class && other.binding.problem()),
                    |(_, v)| *v,
                );
            self.tree.set_expanded(parent, expand);
        }
        let mut summary = format!(
            "{} {}",
            count,
            if count == 1 {
                t("device", "Gerät")
            } else {
                t("devices", "Geräte")
            }
        );
        if issues > 0 {
            summary.push_str(&format!(
                " · {} {}",
                issues,
                if issues == 1 {
                    t("issue", "Hinweis")
                } else {
                    t("issues", "Hinweise")
                }
            ));
        }
        self.summary.set_text(&summary);
        if count > 0 {
            self.tree.set_selected(pick.unwrap_or(1));
        }
        self.update_button();
        self.details();
    }
}

fn main() {
    if !ui::init() || !libsvg_client::init() {
        return;
    }
    i18n::init();
    let mut m = Manager::new();
    m.layout();
    m.populate(true);
    let (win, search, tree, refresh, expand) = (m.win, m.search, m.tree, m.refresh, m.expand);
    let copy = m.copy;
    let state = Rc::new(RefCell::new(m));
    let s = state.clone();
    win.on_resize(move |_| {
        let m = s.borrow();
        m.layout();
        m.details();
    });
    let s = state.clone();
    win.on_theme_changed(move |_| s.borrow().details());
    let s = state.clone();
    search.on_text_changed(move |_| s.borrow_mut().populate(false));
    let s = state.clone();
    copy.on_click(move |_| {
        let m = s.borrow();
        if !m.report.is_empty() {
            ui::clipboard_set(&m.report);
            copy.set_text(t("Report copied", "Bericht kopiert"));
        }
    });
    let s = state.clone();
    refresh.on_click(move |_| s.borrow_mut().populate(true));
    let s = state.clone();
    tree.on_selection_changed(move |_| {
        let m = s.borrow();
        m.details();
        m.update_button();
    });
    expand.on_click(move |_| {
        let m = state.borrow();
        let open = !m.expanded();
        for (i, node) in m.nodes.iter().enumerate() {
            if matches!(node, Node::Group(_)) {
                tree.set_expanded(i as u32, open);
            }
        }
        m.update_button();
        m.details();
    });
    win.on_close(|_| ui::quit());
    ui::run();
}
