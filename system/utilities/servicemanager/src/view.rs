//! Window of the service manager: the list on the left, one service on the right.

use crate::{app, matches_search, parse_u32_or, read_field, selected_service, ServiceEntry};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::{t, tf};
use libanyui_client as ui;
use ui::Widget;

const LIST_W: u32 = 244;
const LABEL_W: i32 = 150;

pub struct View {
    pub win: ui::Window,
    pub search: ui::SearchField,
    pub new: ui::Button,
    pub name: ui::TextField,
    pub exec: ui::TextField,
    pub args: ui::TextField,
    pub timeout: ui::TextField,
    pub autostart: ui::Toggle,
    pub depends: ui::TextField,
    pub wants: ui::TextField,
    pub after: ui::TextField,
    pub power: ui::Button,
    pub restart: ui::Button,
    pub remove: ui::Button,
    pub revert: ui::Button,
    pub save: ui::Button,
    pub status: ui::Label,
    list: ui::View,
    empty: ui::Label,
    rows: Vec<Row>,
    title: ui::Label,
    state: ui::StatusIndicator,
    name_row: ui::View,
    error_title: ui::Label,
    error_card: ui::Card,
    error: ui::Label,
}

struct Row {
    name: String,
    item: ui::View,
    dot: ui::StatusIndicator,
    state: ui::Label,
}

impl View {
    pub fn fields(&self) -> [&ui::TextField; 7] {
        [
            &self.name,
            &self.exec,
            &self.args,
            &self.timeout,
            &self.depends,
            &self.wants,
            &self.after,
        ]
    }
}

/// The accent as a quiet tint, as in Settings.
fn selection() -> u32 {
    let tc = ui::theme::colors();
    let mix = |s: u32| (((tc.sidebar_bg >> s & 255) * 3 + (tc.accent >> s & 255)) / 4) << s;
    0xFF000000 | mix(16) | mix(8) | mix(0)
}

fn label(text: &str, size: u32, color: u32) -> ui::Label {
    let l = ui::Label::new(text);
    l.set_font_size(size);
    l.set_text_color(color);
    l
}

fn section(parent: &ui::View, title: &str) -> (ui::Label, ui::Card) {
    let tc = ui::theme::colors();
    let caption = label(title, 13, tc.text_secondary);
    caption.set_dock(ui::DOCK_TOP);
    caption.set_size(400, 18);
    caption.set_margin(38, 12, 24, 0);
    parent.add(&caption);
    let card = ui::Card::new();
    card.set_dock(ui::DOCK_TOP);
    card.set_size(400, 0);
    card.set_margin(24, 6, 24, 8);
    card.set_color(tc.card_bg);
    card.set_auto_size(true);
    parent.add(&card);
    (caption, card)
}

/// One line of a card. Every line but the last carries a separator.
fn line(card: &ui::Card, title: &str, last: bool) -> ui::View {
    let row = ui::View::new();
    row.set_dock(ui::DOCK_TOP);
    row.set_size(400, 45);
    row.set_margin(16, 0, 16, 0);
    if !last {
        let rule = ui::Divider::new();
        rule.set_dock(ui::DOCK_BOTTOM);
        rule.set_size(400, 1);
        row.add(&rule);
    }
    let caption = label(title, 13, ui::theme::colors().text);
    caption.set_position(0, 14);
    caption.set_size(LABEL_W as u32 - 8, 20);
    row.add(&caption);
    card.add(&row);
    row
}

fn input(card: &ui::Card, title: &str, hint: &str, last: bool) -> (ui::View, ui::TextField) {
    let row = line(card, title, last);
    let field = ui::TextField::new();
    field.set_dock(ui::DOCK_FILL);
    field.set_margin(LABEL_W, 8, 0, 8);
    field.set_font_size(13);
    field.set_placeholder(hint);
    row.add(&field);
    (row, field)
}

fn action(parent: &ui::View, title: &str, width: u32, dock: u32) -> ui::Button {
    let b = ui::Button::new(title);
    b.set_dock(dock);
    b.set_size(width, 30);
    b.set_margin(4, 13, 4, 13);
    parent.add(&b);
    b
}

pub fn build() -> View {
    let tc = ui::theme::colors();
    let screen = ui::screen_size();
    let width = screen.0.saturating_sub(24).clamp(1, 900);
    let height = screen.1.saturating_sub(142).clamp(1, 620);
    let win = ui::Window::new(t("Service Manager"), -1, -1, width, height);
    win.set_min_size(760, 420);

    // Left: title, search and list; only the list scrolls.
    let side = ui::View::new();
    side.set_dock(ui::DOCK_LEFT);
    side.set_size(LIST_W, height);
    side.set_color(tc.sidebar_bg);

    let head = ui::View::new();
    head.set_dock(ui::DOCK_TOP);
    head.set_size(LIST_W, 94);
    head.set_color(tc.sidebar_bg);
    let title = label(t("Services"), 18, tc.text);
    title.set_position(16, 16);
    title.set_size(LIST_W - 32, 28);
    head.add(&title);
    let search = ui::SearchField::new();
    search.set_position(12, 50);
    search.set_size(LIST_W - 24, 28);
    search.set_placeholder(t("Search"));
    head.add(&search);
    side.add(&head);

    let foot = ui::View::new();
    foot.set_dock(ui::DOCK_BOTTOM);
    foot.set_size(LIST_W, 56);
    foot.set_color(tc.sidebar_bg);
    let new = ui::Button::new(t("New Service"));
    new.set_position(12, 13);
    new.set_size(LIST_W - 24, 30);
    foot.add(&new);
    side.add(&foot);

    let scroll = ui::ScrollView::new();
    scroll.set_dock(ui::DOCK_FILL);
    scroll.set_color(tc.sidebar_bg);
    let list = ui::View::new();
    list.set_dock(ui::DOCK_TOP);
    list.set_auto_size(true);
    list.set_color(tc.sidebar_bg);
    let empty = label(t("No services found."), 13, tc.text_secondary);
    empty.set_dock(ui::DOCK_TOP);
    empty.set_size(LIST_W, 24);
    empty.set_margin(16, 8, 8, 0);
    empty.set_visible(false);
    list.add(&empty);
    scroll.add(&list);
    side.add(&scroll);
    win.add(&side);

    // Right: name and state on top, the form below, its actions at the bottom.
    let header = ui::View::new();
    header.set_dock(ui::DOCK_TOP);
    header.set_size(width - LIST_W, 84);
    header.set_color(tc.window_bg);
    let buttons = ui::View::new();
    buttons.set_dock(ui::DOCK_RIGHT);
    buttons.set_size(248, 84);
    buttons.set_margin(0, 9, 20, 0);
    let power = action(&buttons, t("Start"), 112, ui::DOCK_RIGHT);
    let restart = action(&buttons, t("Restart"), 112, ui::DOCK_RIGHT);
    for button in [&power, &restart] {
        button.set_margin(4, 13, 4, 32);
    }
    header.add(&buttons);
    let names = ui::View::new();
    names.set_dock(ui::DOCK_FILL);
    let title = label("", 22, tc.text);
    title.set_font(1);
    title.set_position(26, 18);
    title.set_size(320, 32);
    names.add(&title);
    let state = ui::StatusIndicator::new("");
    state.set_position(27, 52);
    state.set_size(340, 20);
    state.set_text_color(tc.text);
    names.add(&state);
    header.add(&names);
    win.add(&header);

    let bar = ui::View::new();
    bar.set_dock(ui::DOCK_BOTTOM);
    bar.set_size(width - LIST_W, 56);
    bar.set_color(tc.window_bg);
    bar.set_padding(20, 0, 20, 0);
    let remove = action(&bar, t("Remove…"), 142, ui::DOCK_LEFT);
    remove.set_mark(ui::Mark::Delete);
    let save = action(&bar, t("Save"), 112, ui::DOCK_RIGHT);
    let revert = action(&bar, t("Discard"), 112, ui::DOCK_RIGHT);
    let status = label("", 12, tc.text_secondary);
    status.set_dock(ui::DOCK_FILL);
    status.set_margin(8, 20, 8, 16);
    if anyos_std::process::getuid() != 0 {
        status.set_text(t("Changes need the rescue account for now."));
    }
    bar.add(&status);
    win.add(&bar);

    let scroll = ui::ScrollView::new();
    scroll.set_dock(ui::DOCK_FILL);
    scroll.set_color(tc.window_bg);
    let form = ui::View::new();
    form.set_dock(ui::DOCK_TOP);
    form.set_auto_size(true);
    form.set_color(tc.window_bg);

    let (error_title, error_card) = section(&form, t("Last error"));
    let error = label("", 13, tc.text);
    error.set_mark(ui::Mark::Error);
    error.set_dock(ui::DOCK_TOP);
    error.set_size(400, 20);
    error.set_margin(16, 13, 16, 11);
    error_card.add(&error);

    let (_, card) = section(&form, t("General"));
    let (name_row, name) = input(&card, t("Name"), "httpd", false);
    let (_, exec) = input(&card, t("Executable"), "/System/bin/httpd", false);
    let (_, args) = input(&card, t("Arguments"), t("None"), false);
    let (_, timeout) = input(&card, t("Startup limit (ms)"), "5000", false);
    let row = line(&card, t("Start automatically"), true);
    let autostart = ui::Toggle::new(true);
    autostart.set_dock(ui::DOCK_RIGHT);
    autostart.set_size(40, 24);
    autostart.set_margin(8, 10, 0, 11);
    row.add(&autostart);

    let (_, card) = section(&form, t("Dependencies"));
    let (_, depends) = input(&card, t("Requires"), t("None"), false);
    let (_, wants) = input(&card, t("Uses if available"), t("None"), false);
    let (_, after) = input(&card, t("Starts after"), t("None"), true);
    let hint = label(t("Separate several services with commas."), 12, tc.text_secondary);
    hint.set_dock(ui::DOCK_TOP);
    hint.set_size(400, 18);
    hint.set_margin(38, 0, 24, 16);
    form.add(&hint);
    scroll.add(&form);
    win.add(&scroll);

    View {
        win,
        search,
        new,
        name,
        exec,
        args,
        timeout,
        autostart,
        depends,
        wants,
        after,
        power,
        restart,
        remove,
        revert,
        save,
        status,
        list,
        empty,
        rows: Vec::new(),
        title,
        state,
        name_row,
        error_title,
        error_card,
        error,
    }
}

fn state_text(service: &ServiceEntry) -> &str {
    match service.state.as_str() {
        "ready" | "running" => t("Running"),
        "starting" => t("Starting…"),
        "stopped" => t("Stopped"),
        "failed" | "error" => t("Failed"),
        other => t(other),
    }
}

/// Grey, green, amber and red of the status light.
fn light(service: &ServiceEntry) -> u32 {
    match service.state.as_str() {
        "ready" | "running" => 1,
        "starting" => 2,
        "failed" | "error" => 3,
        _ => 0,
    }
}

pub fn rebuild_list() {
    for row in app().view.rows.drain(..) {
        row.item.remove();
    }
    show_list();
}

pub fn show_list() {
    let a = app();
    let tc = ui::theme::colors();
    let visible: Vec<&ServiceEntry> = a.services.iter().filter(|s| matches_search(s)).collect();
    let v = &mut a.view;
    // Rows stay in place while only states change, so nothing flickers.
    if v.rows.len() != visible.len() || v.rows.iter().zip(&visible).any(|(r, s)| r.name != s.name) {
        for row in v.rows.drain(..) {
            row.item.remove();
        }
        for service in &visible {
            let item = ui::View::new();
            item.set_dock(ui::DOCK_TOP);
            item.set_size(LIST_W, 46);
            // The scroll bar takes the rest of the right margin.
            item.set_margin(12, 1, 0, 1);
            item.set_style(ui::STYLE_RADIUS, 8);
            let dot = ui::StatusIndicator::new("");
            dot.set_position(LIST_W as i32 - 52, 13);
            dot.set_size(17, 20);
            item.add(&dot);
            let title = label(&service.name, 13, tc.text);
            title.set_position(12, 7);
            title.set_size(LIST_W - 70, 18);
            item.add(&title);
            let state = label("", 11, tc.text_secondary);
            state.set_position(12, 25);
            state.set_size(LIST_W - 70, 16);
            item.add(&state);
            let hit = ui::Label::new("");
            hit.set_position(0, 0);
            hit.set_size(LIST_W - 24, 46);
            let name = service.name.clone();
            hit.on_click(move |_| {
                if app().selected != name {
                    crate::select(&name);
                }
            });
            item.add(&hit);
            v.list.add(&item);
            v.rows.push(Row {
                name: service.name.clone(),
                item,
                dot,
                state,
            });
        }
    }
    for (row, service) in v.rows.iter().zip(&visible) {
        // Only a service that needs attention has a symbol in the list.
        let light = light(service);
        row.dot.set_state(light);
        row.dot.set_visible(light >= 2);
        row.state.set_text(state_text(service));
        row.item.set_color(if service.name == a.selected {
            selection()
        } else {
            0
        });
    }
    v.empty.set_visible(visible.is_empty());
}

/// Fills the form from the selected service, or clears it for a new one.
pub fn show_service() {
    let v = &app().view;
    app().confirm_remove = false;
    let service = selected_service();
    let text = |f: fn(&ServiceEntry) -> &str| service.map_or("", f);
    v.name.set_text(text(|s| &s.name));
    v.exec.set_text(text(|s| &s.exec));
    v.args.set_text(text(|s| &s.args));
    v.depends.set_text(text(|s| &s.depends));
    v.wants.set_text(text(|s| &s.wants));
    v.after.set_text(text(|s| &s.after));
    v.timeout
        .set_text(&format!("{}", service.map_or(5000, |s| s.startup_timeout_ms)));
    v.autostart
        .set_state(service.map_or(1, |s| s.enabled as u32));
    v.name_row.set_visible(service.is_none());
    show_state();
}

/// Updates everything that is not input.
pub fn show_state() {
    let v = &app().view;
    let service = selected_service();
    v.title
        .set_text(service.map_or(t("New Service"), |s| s.name.as_str()));
    v.state.set_state(service.map_or(0, light));
    let mut state = String::from(service.map_or(t("Not saved yet"), state_text));
    if service.is_some_and(|s| s.enabled) {
        state = tf("{} · starts automatically", &[&state]);
    }
    v.state.set_text(&state);
    let error = service.map_or("", |s| s.error.as_str());
    v.error.set_text(error);
    v.error_title.set_visible(!error.is_empty());
    v.error_card.set_visible(!error.is_empty());
    show_actions();
}

/// True if the form differs from the stored service.
pub fn edited() -> bool {
    let v = &app().view;
    let Some(s) = selected_service() else {
        return app().selected.is_empty()
            && [&v.name, &v.exec, &v.args, &v.depends, &v.wants, &v.after]
                .iter()
                .any(|f| !read_field(f).is_empty());
    };
    [
        (&v.exec, &s.exec),
        (&v.args, &s.args),
        (&v.depends, &s.depends),
        (&v.wants, &s.wants),
        (&v.after, &s.after),
    ]
    .iter()
    .any(|(field, value)| read_field(field) != value.trim())
        || parse_u32_or(&read_field(&v.timeout), 5000) != s.startup_timeout_ms
        || (v.autostart.get_state() != 0) != s.enabled
}

fn style(button: &ui::Button, enabled: bool, color: Option<u32>) {
    let tc = ui::theme::colors();
    button.set_enabled(enabled);
    let color = color.filter(|_| enabled);
    button.set_color(color.unwrap_or(tc.control_bg));
    button.set_text_color(if color.is_some() {
        0xFFFFFFFF
    } else if enabled {
        tc.text
    } else {
        tc.text_disabled
    });
}

pub fn show_actions() {
    let a = app();
    let tc = ui::theme::colors();
    let v = &a.view;
    let service = selected_service();
    let alive = service.is_some_and(ServiceEntry::alive);
    let changed = edited();
    v.power.set_visible(service.is_some());
    v.power.set_text(if alive { t("Stop") } else { t("Start") });
    // Only root can change services so far.
    let root = anyos_std::process::getuid() == 0;
    style(&v.power, root, (!alive).then_some(tc.accent));
    v.restart.set_visible(alive);
    style(&v.restart, root, None);
    v.remove.set_visible(service.is_some());
    v.remove.set_text(if a.confirm_remove {
        t("Really remove?")
    } else {
        t("Remove…")
    });
    if a.confirm_remove {
        style(&v.remove, true, Some(tc.destructive));
    } else {
        style(&v.remove, root, None);
    }
    v.revert.set_visible(changed || service.is_none());
    style(&v.save, root && changed, Some(tc.accent));
}
