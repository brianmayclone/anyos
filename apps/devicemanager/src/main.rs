#![no_std]
#![no_main]

mod inventory;
mod sensors;
mod online;
mod install;
mod package;
mod stayed;
mod wireless;
mod graphics;

use alloc::{format, rc::Rc, string::String, vec::Vec};
use anyos_std::i18n;
use core::cell::RefCell;
use inventory::Device;
use libanyui_client as ui;
use libdevices::{display, drivers, icons, model, windows};
use model::{Binding, Class};
use ui::Widget;

anyos_std::entry!(main);

fn t(en: &'static str, german: &'static str) -> &'static str {
    i18n::either(en, german)
}
fn class_name(class: Class) -> &'static str {
    i18n::either(class.label(false), class.label(true))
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
    line: ui::Divider,
}

#[derive(Clone, Copy)]
enum Node {
    Group(Class),
    Item(usize),
}

struct Manager {
    read_only: bool,
    win: ui::Window,
    search: ui::SearchField,
    tree: ui::TreeView,
    expand: ui::IconButton,
    refresh: ui::IconButton,
    copy: ui::IconButton,
    online: ui::IconButton,
    job: Option<online::Job>,
    /// What the thread of `install` is at
    searching: Option<&'static str>,
    driver: ui::IconButton,
    eject: ui::IconButton,
    retry: ui::IconButton,
    wireless: ui::IconButton,
    graphics: ui::IconButton,
    graphics_state: graphics::Status,
    graphics_always: Result<Option<anyos_std::graphics_trial::Always>, i32>,
    report: String,
    summary: ui::Label,
    picture: ui::ImageView,
    heading: ui::Label,
    caption: ui::Label,
    scroll: ui::ScrollView,
    panel: ui::Card,
    rows: Vec<Row>,
    devices: Vec<Device>,
    nodes: Vec<Node>,
    sensors: sensors::FollowUp,
}

/// Fits a screen of 1024x768 at 150 %.
const MIN_W: u32 = 620;
const MIN_H: u32 = 370;

impl Manager {
    fn new(read_only: bool) -> Self {
        let (_, _, w, h) = ui::work_area();
        // A low window scrolls. Room for that bar keeps it from scrolling sideways too.
        let bar = if h < MIN_H + 28 { 12 } else { 0 };
        let win = ui::Window::new(
            if read_only {
                t("Device Manager (read-only)", "Gerätemanager (schreibgeschützt)")
            } else {
                t("Device Manager", "Gerätemanager")
            },
            -1,
            -1,
            w.saturating_sub(28).clamp(MIN_W + bar, 872),
            h.saturating_sub(60).clamp(MIN_H, 548),
        );
        win.set_min_size(MIN_W, MIN_H);
        let search = ui::SearchField::new();
        search.set_placeholder(t(
            "Find a device or hardware ID",
            "Gerät oder Hardware-ID suchen",
        ));
        let tree = ui::TreeView::new(340, 420);
        tree.set_row_height(30);
        tree.set_indent_width(18);
        let action = |hint: &str| {
            let btn = ui::IconButton::new("");
            btn.set_size(32, 30);
            btn.set_flat_style(true);
            btn.set_tooltip(hint);
            btn
        };
        let expand = action("");
        let refresh = action(t("Refresh devices", "Geräte aktualisieren"));
        let copy = action(t("Copy driver issues", "Treiberprobleme kopieren"));
        let online = action(t(
            "Search online for drivers",
            "Online nach Treibern suchen",
        ));
        win.add(&online);
        let driver = action("");
        let eject = action(t("Safely remove drive", "Laufwerk sicher entfernen"));
        win.add(&driver);
        win.add(&eject);
        let retry = action(t("Try the driver again", "Treiber erneut versuchen"));
        win.add(&retry);
        let wireless = action("");
        win.add(&wireless);
        let graphics = action("");
        win.add(&graphics);
        let summary = label(13, false);
        let picture = ui::ImageView::new(56, 56);
        let heading = label(21, true);
        let caption = label(14, false);
        let scroll = ui::ScrollView::new();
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
        scroll.add(&panel);
        win.add(&scroll);
        Self {
            read_only,
            win,
            search,
            tree,
            expand,
            refresh,
            copy,
            online,
            job: None,
            searching: None,
            driver,
            eject,
            retry,
            wireless,
            graphics,
            graphics_state: Ok(None),
            graphics_always: Ok(None),
            report: String::new(),
            summary,
            picture,
            heading,
            caption,
            scroll,
            panel,
            rows: Vec::new(),
            devices: Vec::new(),
            nodes: Vec::new(),
            sensors: sensors::FollowUp::default(),
        }
    }

    fn ensure_rows(&mut self) {
        // A class has five summary rows plus a possible pending test. A device also has its binding status.
        let count = self
            .devices
            .iter()
            .map(|d| d.properties.len() + 3)
            .max()
            .unwrap_or(0)
            .max(6);
        while self.rows.len() < count {
            let key = label(13, false);
            let value = label(13, true);
            let line = ui::Divider::new();
            self.panel.add(&line);
            self.panel.add(&key);
            self.panel.add(&value);
            self.rows.push(Row { key, value, line });
        }
    }

    fn layout(&self) {
        let (w, h) = self.win.get_size();
        let (w, h) = (w.max(MIN_W), h.max(MIN_H));
        let left = (w / 3).clamp(224, 420);
        let x = left + 36;
        let right = w - x - 20;
        place(&self.search, 14, 14, left - 40, 32);
        place(&self.expand, left - 20, 15, 32, 30);
        place(&self.tree, 14, 60, left, h - 76);
        place(&self.summary, x, 20, right - 90, 22);
        place(&self.wireless, w - 132, 15, 32, 30);
        place(&self.graphics, w - 132, 15, 32, 30);
        place(&self.copy, w - 93, 15, 32, 30);
        place(&self.refresh, w - 54, 15, 32, 30);
        place(&self.picture, x + 2, 72, 56, 56);
        place(&self.heading, x + 74, 73, right - 114, 31);
        place(&self.caption, x + 74, 105, right - 114, 24);
        place(&self.online, w - 93, 85, 32, 30);
        place(&self.driver, w - 54, 85, 32, 30);
        place(&self.eject, w - 54, 85, 32, 30);
        place(&self.retry, w - 93, 85, 32, 30);
        place(&self.scroll, x, 146, right, h - 162);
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
        self.refresh
            .set_system_icon("refresh", ui::IconType::Outline, tc.text, 19);
        self.copy
            .set_system_icon("copy", ui::IconType::Outline, tc.text, 19);
        self.eject
            .set_system_icon("player-eject", ui::IconType::Outline, tc.text, 19);
        self.eject.set_visible(false);
        self.retry.set_system_icon("rotate-clockwise", ui::IconType::Outline, tc.text, 19);
        self.driver.set_visible(false);
        self.driver.set_enabled(self.job.is_none() && self.searching.is_none());
        let (mut show_online, mut show_retry) = (false, false);
        self.online
            .set_system_icon("world", ui::IconType::Outline, tc.text, 19);
        self.caption.set_text_color(tc.text_secondary);
        self.summary.set_text_color(tc.text_secondary);
        let mut fields: Vec<(&str, String)> = Vec::new();
        let mut state = Binding::Detected;
        let (mut class, mut radio) = (None, false);
        let mut trial = None;
        match self.nodes.get(self.tree.selected() as usize) {
            Some(Node::Item(idx)) => {
                let d = &self.devices[*idx];
                self.eject.set_visible(!self.read_only && d.eject.is_some());
                let target = d.hardware.filter(|hw| !self.read_only && hw.target().is_some());
                if let Some(hw) = target {
                    let stayed = stayed::Stayed::of(hw);
                    show_retry = stayed.as_ref().is_some_and(stayed::Stayed::blocked);
                    let remove = stayed.is_some() || install::installed(hw, d.board.as_ref());
                    if !remove && install::possible(hw) {
                        show_online = true;
                        self.online.set_enabled(self.job.is_none());
                    }
                    if remove || install::possible(hw) {
                        self.driver.set_visible(true);
                        self.driver.set_system_icon(
                            if remove { "trash" } else { "download" },
                            ui::IconType::Outline,
                            if remove { tc.destructive } else { tc.text },
                            19,
                        );
                        self.driver.set_tooltip(if remove {
                            t(
                                "Uninstall added driver",
                                "Nachträglich installierten Treiber entfernen",
                            )
                        } else {
                            t(
                                "Install driver from folder",
                                "Treiber aus Ordner installieren",
                            )
                        });
                    }
                }
                (class, radio) = (Some(d.class), d.wireless);
                state = d.binding;
                self.heading.set_text(&d.name);
                if let Some(model::Hardware::Pci {
                    location: [bus, slot, function],
                    ..
                }) = d.hardware
                {
                    self.caption.set_text(&format!(
                        "{} · {:02x}:{:02x}.{}",
                        class_name(d.class),
                        bus,
                        slot,
                        function
                    ));
                } else {
                    self.caption.set_text(class_name(d.class));
                }
                let plain = d.hardware.is_some_and(|h| matches!(h, model::Hardware::Pci { location, .. } if display::plain(location)));
                let status = match state {
                    Binding::Bound if plain => t(
                        "Runs without 3D, search online for the driver of the maker",
                        "Läuft ohne 3D, Herstellertreiber online suchen",
                    ),
                    Binding::Bound => t("Driver bound", "Treiber zugeordnet"),
                    Binding::Detected => t("Detected", "Erkannt"),
                    Binding::Missing => t("No driver bound", "Kein Treiber zugeordnet"),
                    Binding::Failed => t(
                        "Driver initialization failed",
                        "Treiberstart fehlgeschlagen",
                    ),
                };
                fields.push((t("Status", "Status"), status.into()));
                if let Some(driver) = d.hardware.and_then(stayed::Stayed::of) {
                    fields.push((t("Added driver", "Zusatztreiber"), driver.about()));
                }
                trial = wireless::choice(self);
                if let Some(choice) = trial {
                    fields.push(wireless::describe(self.wireless, choice));
                    // A test that did not start cannot become the lasting choice.
                    let idle = choice.mode == anyos_std::wifi_trial::State::Selected && d.idle.is_some();
                    self.wireless.set_enabled(choice.lasts() || !idle);
                    if choice.mode == anyos_std::wifi_trial::State::Selected {
                        wireless::not_started(d, &mut fields);
                    }
                }
                fields.extend(d.properties.iter().cloned());
            }
            Some(Node::Group(group)) => {
                class = Some(*group);
                self.heading.set_text(class_name(*group));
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
        let graphics = graphics::describe(self);
        let has_trial = trial.is_some() || graphics.is_some();
        if let Some(field) = graphics {
            // Keep the selection visible below the device status or class count.
            fields.insert(1, field);
            if let Some(field) = package::maker(self) {
                fields.insert(2, field);
            }
        }
        let (right, viewport_h) = self.scroll.get_size();
        self.online.set_visible(show_online);
        self.retry.set_visible(show_retry);
        self.wireless.set_visible(trial.is_some());
        self.summary.set_size(right - if has_trial { 129 } else { 90 }, 22);
        let width = right - if show_online || show_retry { 153 } else { 114 };
        self.heading.set_size(width, 31);
        self.caption.set_size(width, 24);
        if let Some(job) = &self.job {
            self.summary.set_text(job.status());
        } else if let Some(text) = self.searching {
            self.summary.set_text(text);
        }
        self.picture.set_visible(class.is_some());
        if let Some(kind) = class {
            let size = ui::dpi::scale_size(56, ui::theme::get_scale_factor());
            let drawn = if radio { icons::wireless(state, size) } else { icons::pixels(kind, state, size) };
            self.picture.set_pixels(&drawn, size, size);
        }
        let count = fields.len() as u32;
        let stride = (viewport_h.saturating_sub(6) / count.max(1)).clamp(24, 52);
        let content_h = stride * count + 6;
        let panel_w = right.saturating_sub(if content_h > viewport_h { 16 } else { 0 });
        self.scroll.set_visible(count > 0);
        self.panel.set_size(panel_w, content_h);
        for (i, row) in self.rows.iter().enumerate() {
            row.key.set_visible(i < fields.len());
            row.value.set_visible(i < fields.len());
            row.line.set_visible(i > 0 && i < fields.len());
            if let Some((name, value)) = fields.get(i) {
                let top = 3 + i as u32 * stride;
                let y = top + (stride - 19) / 2;
                place(&row.key, 12, y, 122, 19);
                place(&row.value, 138, y, panel_w.saturating_sub(149), 19);
                place(&row.line, 12, top, panel_w.saturating_sub(24), 1);
                row.key.set_text_color(tc.text_secondary);
                row.key.set_text(name);
                row.value.set_text(value);
                row.value.set_text_color(tc.text);
                row.value.set_mark(match state {
                    Binding::Bound if i == 0 => ui::Mark::Success,
                    Binding::Missing if i == 0 => ui::Mark::Warning,
                    Binding::Failed if i == 0 => ui::Mark::Error,
                    _ => ui::Mark::None,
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
        self.expand.set_system_icon(
            if self.expanded() {
                "chevrons-up"
            } else {
                "chevrons-down"
            },
            ui::IconType::Outline,
            ui::theme::colors().text,
            18,
        );
        self.expand.set_tooltip(if self.expanded() {
            t("Collapse all", "Alle zuklappen")
        } else {
            t("Expand all", "Alle aufklappen")
        });
    }

    /// Select a device in the list.
    fn show(&mut self, key: &str) {
        let of = |node: &Node| matches!(node, Node::Item(i) if self.devices[*i].key == key);
        let Some(at) = self.nodes.iter().position(of) else { return };
        let group = self.nodes[..at].iter().rposition(|n| matches!(n, Node::Group(_)));
        self.tree.set_expanded(group.unwrap_or(0) as u32, true);
        self.tree.set_selected(at as u32);
        self.update_button();
        self.details();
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
            self.sensors.schedule(&self.devices);
            if !self.read_only {
                self.graphics_state = anyos_std::graphics_trial::status();
                self.graphics_always = anyos_std::graphics_trial::always();
            }
            self.ensure_rows();
            // The search field filters the tree only.
            self.report = model::driver_report(
                self.devices
                    .iter()
                    .filter_map(|d| d.hardware.map(|h| (d.binding, h))),
            );
            self.copy.set_enabled(!self.report.is_empty());
        }
        if self.sensors.merge(&mut self.devices) {
            self.devices.sort_by_key(|d| d.class);
        }
        self.copy
            .set_tooltip(t("Copy all driver issues", "Alle Treiberprobleme kopieren"));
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
            let class = class_name(d.class);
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
            if d.binding.problem() || d.wireless {
                issues += u32::from(d.binding.problem());
                self.tree
                    .set_node_icon(node, &d.picture(d.binding, size), size, size);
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
        self.scroll.set_scroll_offsets(0, 0);
        self.update_button();
        self.details();
    }
}

fn main() {
    if !ui::init() {
        return;
    }
    i18n::init();
    let mut args = [0u8; anyos_std::process::ARGS_MAX];
    let line = anyos_std::process::args(&mut args).trim();
    // The setup-only manifest also covers launches without command-line flags.
    let read_only = anyos_std::fs::stat("/install/update.manifest", &mut [0; 7]) == 0
        || line.split_ascii_whitespace().any(|arg| arg == "--read-only");
    let mut m = Manager::new(read_only);
    m.layout();

    let (win, search, tree, refresh, expand) = (m.win, m.search, m.tree, m.refresh, m.expand);
    let (copy, driver, eject) = (m.copy, m.driver, m.eject);
    let state = Rc::new(RefCell::new(m));
    state.borrow_mut().sensors.bind(&state);
    state.borrow_mut().populate(true);
    if !read_only {
        online::connect(&state);
        wireless::connect(&state);
        graphics::connect(&state);
        let s = state.clone();
        driver.on_click(move |_| {
            if !stayed::remove(&s) {
                install::start(&s);
            }
        });
        let (s, retry) = (state.clone(), state.borrow().retry);
        retry.on_click(move |_| stayed::retry(&s));
        install::connect(&state);
        let mut words = line.split_ascii_whitespace().skip_while(|word| *word != "--device");
        if let Some(key) = words.nth(1) {
            state.borrow_mut().show(key);
        }
        let file = line.trim_matches('"');
        if file.starts_with('/') && file.to_ascii_lowercase().ends_with(".inf") {
            install::open(&state, file);
        }
        let s = state.clone();
        eject.on_click(move |_| remove_disk(&s));
    }
    let s = state.clone();
    win.on_resize(move |_| {
        let m = s.borrow();
        m.layout();
        m.details();
    });
    let s = state.clone();
    win.on_theme_changed(move |_| {
        let m = s.borrow();
        m.details();
        m.update_button();
    });
    let s = state.clone();
    search.on_text_changed(move |_| s.borrow_mut().populate(false));
    let s = state.clone();
    copy.on_click(move |_| {
        let m = s.borrow();
        if !m.report.is_empty() {
            ui::clipboard_set(&m.report);
            copy.set_tooltip(t("Report copied", "Bericht kopiert"));
        }
    });
    let s = state.clone();
    refresh.on_click(move |_| s.borrow_mut().populate(true));
    let s = state.clone();
    tree.on_selection_changed(move |_| {
        let m = s.borrow();
        m.scroll.set_scroll_offsets(0, 0);
        m.details();
        m.update_button();
    });
    let s = state.clone();
    expand.on_click(move |_| {
        let m = s.borrow();
        let open = !m.expanded();
        for (i, node) in m.nodes.iter().enumerate() {
            if matches!(node, Node::Group(_)) {
                tree.set_expanded(i as u32, open);
            }
        }
        m.update_button();
        m.details();
    });
    let s = state.clone();
    win.on_close(move |_| {
        s.borrow_mut().sensors.close();
        ui::quit();
    });
    ui::run();
    state.borrow_mut().sensors.close();
}

fn message(text: &str) {
    ui::MessageBox::show(ui::MessageBoxType::Warning, text, None);
}

/// A question with a cancel button. Returns the window, the note below the
/// name, and the button that goes ahead.
fn question(
    owner: &ui::Window,
    title: &str,
    name: &str,
    note: &str,
    action: &str,
    height: u32,
) -> (ui::Window, ui::Label, ui::Button) {
    let win = ui::Window::new(title, -1, -1, 520, height);
    win.set_modal(owner);
    let device = label(16, true);
    device.set_text(name);
    place(&device, 20, 18, 480, 28);
    win.add(&device);
    let info = label(13, false);
    info.set_text(note);
    info.set_text_color(ui::theme::colors().text_secondary);
    let note_height = if note.contains('\n') { 44 } else { 24 };
    place(&info, 20, 52, 480, note_height);
    win.add(&info);
    let cancel = ui::Button::new(t("Cancel", "Abbrechen"));
    let ok = ui::Button::new(action);
    place(&cancel, 248, height - 54, 116, 32);
    place(&ok, 374, height - 54, 126, 32);
    win.add(&cancel);
    win.add(&ok);
    cancel.on_click(move |_| win.destroy());
    (win, info, ok)
}

fn remove_disk(state: &Rc<RefCell<Manager>>) {
    let (owner, key, name, id) = {
        let m = state.borrow();
        let Some(Node::Item(idx)) = m.nodes.get(m.tree.selected() as usize) else {
            return;
        };
        let d = &m.devices[*idx];
        let Some(id) = d.eject else { return };
        (m.win, d.key.clone(), d.name.clone(), id)
    };
    let (win, _, ok) = question(
        &owner,
        t("Safely remove drive", "Laufwerk sicher entfernen"),
        &name,
        t(
            "All volumes on this drive will be unmounted.",
            "Alle Volumes auf diesem Laufwerk werden ausgehängt.",
        ),
        t("Eject", "Auswerfen"),
        158,
    );
    let state = state.clone();
    ok.on_click(move |_| {
        ok.set_enabled(false);
        let same = inventory::scan()
            .iter()
            .any(|d| d.key == key && d.name == name && d.eject == Some(id));
        let failed = if !same {
            Some(t(
                "Device changed. Refresh and retry.",
                "Gerät geändert. Bitte aktualisieren.",
            ))
        } else if anyos_std::sys::disk_eject(id as u32) != 0 {
            Some(t(
                "Could not eject. Check open files.",
                "Auswerfen fehlgeschlagen. Offene Dateien prüfen.",
            ))
        } else {
            None
        };
        win.destroy();
        state.borrow_mut().populate(true);
        if let Some(text) = failed {
            message(text);
        }
    });
}
