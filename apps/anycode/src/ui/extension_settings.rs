//! The settings of extensions as a form. Changes apply at once. What there is
//! to set comes from `extension-host/options.js`.
use alloc::{format, string::String, vec::Vec};
use anyos_std::i18n::{t, tf};
use anyos_std::json::Value;
use anyos_std::sys::uptime_ms;
use libanyui_client as ui;
use ui::Widget;

use super::notice::{fitted, wrap};
use crate::logic::{extensions, lsp};

const WIDTH: u32 = 880;
const HEIGHT: u32 = 600;
const NAV: u32 = 224;
const FOOTER: u32 = 56;
const EDGE: i32 = 24;
const FIELD: u32 = 220;
/// Room for the button that sets a setting back.
const RESET: u32 = 32;
/// Without the space for the scroll bar.
const FORM: u32 = WIDTH - NAV - 16;
const TEXT: u32 = FORM - EDGE as u32 * 2 - FIELD - RESET - 20;
const LINE: i32 = 17;
/// Settings that a search shows. More words find the others.
const MOST: usize = 60;
/// What is typed is sent after this pause.
const PAUSE: u32 = 700;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Toggle,
    Choice,
    Text,
    /// Text of several lines, also for lists with one entry a line.
    Area,
    File,
}

struct Item {
    key: String,
    title: String,
    about: String,
    kind: Kind,
    /// One entry of a list stands in each line.
    list: bool,
    on: bool,
    at: i64,
    text: String,
    choices: Vec<String>,
    notes: Vec<String>,
    changed: bool,
    project: bool,
    /// What to show below the field.
    error: String,
}

struct Group {
    title: String,
    items: Vec<Item>,
}

struct Extension {
    title: String,
    id: String,
    groups: Vec<Group>,
}

/// The controls of a setting that is shown.
struct Row {
    /// Extension, group and item.
    place: (usize, usize, usize),
    field: ui::Control,
    reset: ui::PlainButton,
    error: ui::Label,
}

struct Dialog {
    window: u32,
    nav: ui::TreeView,
    form: ui::ScrollView,
    search: ui::SearchField,
    extensions: Vec<Extension>,
    /// Extensions in the list on the left.
    offered: Vec<usize>,
    chosen: usize,
    words: String,
    rows: Vec<Row>,
    /// Names of settings with text that is not sent yet, and when it was typed.
    typed: Vec<(String, u32)>,
    timer: u32,
    loaded: bool,
}

static mut DIALOG: Option<Dialog> = None;

fn dialog() -> Option<&'static mut Dialog> {
    unsafe { (*core::ptr::addr_of_mut!(DIALOG)).as_mut() }
}

/// Opens the form. `words` choose an extension or look for settings.
pub fn show(words: &str) {
    if let Some(d) = dialog() {
        ui::Control::from_id(d.window).focus();
        look(words);
        return;
    }
    let tc = ui::theme::colors();
    let win = ui::Window::new(t("Extension Settings"), -1, -1, WIDTH, HEIGHT);
    win.set_modal(&crate::app().main_window());
    let window = win.id();

    let foot = ui::View::new();
    foot.set_dock(ui::DOCK_BOTTOM);
    foot.set_size(WIDTH, FOOTER);
    foot.set_color(tc.sidebar_bg);
    win.add(&foot);
    let button = |text: &str, x: i32, width: u32| {
        let b = ui::Button::new(text);
        b.set_position(x, 12);
        b.set_size(width, 32);
        b.set_color(tc.control_bg);
        foot.add(&b);
        b
    };
    let file = button(t("Edit as File"), 16, 150);
    file.set_tooltip(t("Opens the settings of all extensions as text"));
    let done = button(t("Close"), WIDTH as i32 - 16 - 110, 110);

    let side = ui::View::new();
    side.set_dock(ui::DOCK_LEFT);
    side.set_size(NAV, HEIGHT - FOOTER);
    // The list has this colour too.
    side.set_color(tc.card_bg);
    win.add(&side);
    let search = ui::SearchField::new();
    search.set_position(12, 14);
    search.set_size(NAV - 24, 32);
    search.set_placeholder(t("Search settings..."));
    side.add(&search);
    let nav = ui::TreeView::new(NAV - 16, HEIGHT - FOOTER - 66);
    nav.set_position(8, 58);
    nav.set_indent_width(0);
    nav.set_row_height(30);
    side.add(&nav);

    let form = ui::ScrollView::new();
    form.set_dock(ui::DOCK_FILL);
    form.set_color(tc.editor_bg);
    win.add(&form);

    search.on_text_changed(|e| {
        let words = text_of(&ui::Control::from_id(e.id));
        filter(&words);
    });
    nav.on_selection_changed(|_| {
        let Some(d) = dialog() else { return };
        let Some(&chosen) = d.offered.get(d.nav.selected() as usize) else { return };
        if chosen != d.chosen {
            flush(true);
            d.chosen = chosen;
            fill();
        }
    });
    file.on_click(|_| {
        close();
        extensions::open_settings();
    });
    done.on_click(|_| close());
    win.on_close(|_| ended());
    win.on_key_down(|e| {
        if e.keycode == ui::KEY_ESCAPE {
            close();
        }
    });
    let timer = ui::set_timer(200, || flush(false));
    unsafe {
        DIALOG = Some(Dialog {
            window,
            nav,
            form,
            search,
            extensions: Vec::new(),
            offered: Vec::new(),
            chosen: 0,
            words: String::from(words),
            rows: Vec::new(),
            typed: Vec::new(),
            timer,
            loaded: false,
        });
    }
    search.focus();
    // Without extensions there is nobody to ask.
    let host = crate::app().assist.servers.of(crate::logic::language_server::Kind::Extensions);
    note(t(if host.is_some() { "Loading..." } else { "No installed extension has settings." }));
    extensions::send(alloc::vec![("anycode/settingsList", Value::new_object())]);
}

pub fn close() {
    if let Some(d) = dialog() {
        let window = d.window;
        ended();
        ui::Window::from_id(window).destroy();
    }
}

fn ended() {
    let Some(d) = dialog() else { return };
    flush(true);
    ui::kill_timer(d.timer);
    unsafe { DIALOG = None };
    extensions::send(alloc::vec![("anycode/settingsClose", Value::new_object())]);
}

pub fn told(method: &str, params: &Value) {
    let Some(d) = dialog() else { return };
    if method == "anycode/settingsList" {
        d.extensions = list(&params["extensions"]).iter().map(extension).collect();
        d.loaded = true;
        let words = core::mem::take(&mut d.words);
        look(&words);
        return;
    }
    let fresh = item(params);
    for (e, extension) in d.extensions.iter_mut().enumerate() {
        for (g, group) in extension.groups.iter_mut().enumerate() {
            for (i, known) in group.items.iter_mut().enumerate().filter(|(_, x)| x.key == fresh.key) {
                let row = d.rows.iter().find(|r| r.place == (e, g, i));
                let typing = d.typed.iter().any(|x| x.0 == fresh.key);
                *known = item(params);
                if let Some(row) = row.filter(|_| !typing) {
                    // A text with a mistake stays, so that it can be corrected.
                    present(row, known, known.error.is_empty());
                }
            }
        }
    }
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], |a| &a[..])
}

fn text(value: &Value) -> String {
    String::from(value.as_str().unwrap_or(""))
}

fn extension(value: &Value) -> Extension {
    let group = |g: &Value| Group { title: text(&g["title"]), items: list(&g["items"]).iter().map(item).collect() };
    Extension { title: text(&value["title"]), id: text(&value["id"]), groups: list(&value["groups"]).iter().map(group).collect() }
}

fn item(value: &Value) -> Item {
    let yes = |name: &str| value[name].as_bool() == Some(true);
    let words = |name: &str| list(&value[name]).iter().map(text).collect();
    let name = value["kind"].as_str().unwrap_or("");
    Item {
        key: text(&value["key"]),
        title: text(&value["title"]),
        about: text(&value["about"]),
        kind: match name {
            "toggle" => Kind::Toggle,
            "choice" => Kind::Choice,
            "text" | "number" => Kind::Text,
            "area" | "lines" => Kind::Area,
            _ => Kind::File,
        },
        list: name == "lines",
        on: yes("on"),
        at: value["at"].as_i64().unwrap_or(-1),
        text: text(&value["text"]),
        choices: words("choices"),
        notes: words("notes"),
        changed: yes("changed"),
        project: yes("project"),
        error: wrong(value),
    }
}

/// What is wrong with a text, for people.
fn wrong(value: &Value) -> String {
    let limit = value["limit"].to_json_string();
    let message = text(&value["message"]);
    match value["error"].as_str().unwrap_or("") {
        "" => String::new(),
        "number" => String::from(t("Enter a number")),
        "whole" => String::from(t("Enter a whole number")),
        "least" => tf("At least {}", &[&limit]),
        "most" => tf("At most {}", &[&limit]),
        "short" => tf("At least {} characters", &[&limit]),
        "long" => tf("At most {} characters", &[&limit]),
        "file" => String::from(t("The settings file has a mistake")),
        _ if !message.is_empty() => message,
        _ => String::from(t("This is not possible here")),
    }
}

// ── What is shown ──

/// Shows an extension that is asked for by its name, or searches.
fn look(words: &str) {
    let Some(d) = dialog() else { return };
    if !d.loaded {
        d.words = String::from(words);
        return;
    }
    let words = words.trim();
    let name = words.strip_prefix("@ext:").unwrap_or(words).trim();
    let (id, rest) = match (words.starts_with("@ext:"), name.split_once(' ')) {
        (true, Some((id, rest))) => (id, rest.trim()),
        _ => (name, ""),
    };
    let found = d.extensions.iter().position(|e| e.id.eq_ignore_ascii_case(id));
    if let Some(found) = found {
        d.chosen = found;
    }
    let left = if found.is_some() { rest } else { name };
    d.search.set_text(left);
    d.words.clear();
    filter(left);
}

fn fits(item: &Item, words: &str) -> bool {
    let all = format!("{} {} {}", item.key, item.title, item.about).to_lowercase();
    words.split_whitespace().all(|w| all.contains(w))
}

fn filter(words: &str) {
    let Some(d) = dialog() else { return };
    let words = words.trim().to_lowercase();
    if !d.loaded || (words == d.words && !d.offered.is_empty()) {
        return;
    }
    flush(true);
    d.words = words;
    d.offered = (0..d.extensions.len())
        .filter(|i| d.words.is_empty() || d.extensions[*i].groups.iter().flat_map(|g| &g.items).any(|x| fits(x, &d.words)))
        .collect();
    if !d.offered.contains(&d.chosen) {
        d.chosen = d.offered.first().copied().unwrap_or(0);
    }
    d.nav.clear();
    for &i in &d.offered {
        d.nav.add_root(&fitted(&d.extensions[i].title, NAV - 48, 13));
    }
    if let Some(row) = d.offered.iter().position(|i| *i == d.chosen) {
        d.nav.set_selected(row as u32);
    }
    fill();
}

/// One sentence instead of settings.
fn note(words: &str) {
    let Some(d) = dialog() else { return };
    d.form.clear();
    d.rows.clear();
    label(&d.form, words, (EDGE, 28), FORM - 48, 13, ui::theme::colors().text_secondary);
}

fn label(to: &impl Holder, words: &str, at: (i32, i32), width: u32, size: u32, color: u32) -> ui::Label {
    let label = ui::Label::new(words);
    label.set_position(at.0, at.1);
    label.set_size(width, size + 6);
    label.set_font_size(size);
    label.set_text_color(color);
    to.hold(&label);
    label
}

trait Holder {
    fn hold(&self, child: &ui::Label);
}
impl Holder for ui::ScrollView {
    fn hold(&self, child: &ui::Label) {
        self.add(child);
    }
}
impl Holder for ui::View {
    fn hold(&self, child: &ui::Label) {
        self.add(child);
    }
}

fn fill() {
    let Some(d) = dialog() else { return };
    let tc = ui::theme::colors();
    if d.offered.is_empty() {
        let none = if d.words.is_empty() { "No installed extension has settings." } else { "Nothing found" };
        return note(t(none));
    }
    d.form.clear();
    d.rows.clear();
    d.form.set_scroll_offsets(0, 0);
    let Some(extension) = d.extensions.get_mut(d.chosen) else { return };
    // The fields show what is set again, not the text with the mistake.
    extension.groups.iter_mut().flat_map(|g| &mut g.items).for_each(|i| i.error.clear());
    let extension = &d.extensions[d.chosen];
    let mut top = 20;
    label(&d.form, &fitted(&extension.title, FORM - 48, 18), (EDGE, top), FORM - 48, 18, tc.text);
    top += 38;
    let many = extension.groups.len() > 1;
    let mut left = MOST;
    for (g, group) in extension.groups.iter().enumerate() {
        let shown = group.items.iter().enumerate().filter(|(_, x)| d.words.is_empty() || fits(x, &d.words));
        let mut named = !many || group.title.is_empty() || group.title == extension.title;
        for (i, item) in shown {
            if !d.words.is_empty() {
                if left == 0 {
                    break;
                }
                left -= 1;
            }
            if !core::mem::replace(&mut named, true) {
                label(&d.form, &fitted(&group.title, FORM - 48, 14), (EDGE, top + 8), FORM - 48, 14, tc.accent);
                top += 36;
            }
            let (row, height) = row(&d.form, item, (d.chosen, g, i), top);
            present(&row, item, true);
            d.rows.push(row);
            top += height;
        }
    }
    // Space below the last one.
    let end = ui::View::new();
    end.set_position(0, top);
    end.set_size(FORM, 16);
    end.set_color(tc.editor_bg);
    d.form.add(&end);
}

fn row(form: &ui::ScrollView, item: &Item, place: (usize, usize, usize), top: i32) -> (Row, i32) {
    let tc = ui::theme::colors();
    let area = ui::View::new();
    area.set_color(tc.editor_bg);
    area.set_position(0, top);
    let title = label(&area, &fitted(&item.title, TEXT, 13), (EDGE, 8), TEXT, 13, tc.text);
    title.set_tooltip(&item.key);
    let mut about = item.about.clone();
    if item.list {
        about = format!("{about}\n{}", t("One entry per line."));
    }
    if item.project {
        about = format!("{about}\n{}", t("This project uses its own value."));
    }
    let lines = wrap(&about, TEXT, 12, 5);
    for (i, line) in lines.iter().enumerate() {
        let part = label(&area, line, (EDGE, 28 + i as i32 * LINE), TEXT, 12, tc.text_secondary);
        part.set_tooltip(&item.about);
    }

    let x = EDGE + TEXT as i32 + 20;
    let key = item.key.clone();
    let (field, tall) = match item.kind {
        Kind::Toggle => {
            let toggle = ui::Toggle::new(item.on);
            toggle.set_position(x + FIELD as i32 - 36, 6);
            toggle.set_size(36, 26);
            area.add(&toggle);
            toggle.on_checked_changed(move |e| {
                if known(&key).is_some_and(|i| i.on != e.checked) {
                    set(&key, "on", e.checked.into());
                }
            });
            (ui::Control::from_id(toggle.id()), 26)
        }
        Kind::Choice => {
            let names: Vec<String> = item.choices.iter().map(|c| fitted(&c.replace('|', "/"), FIELD - 44, 13)).collect();
            let choice = ui::DropDown::new(&names.join("|"));
            choice.set_position(x, 6);
            choice.set_size(FIELD, 28);
            area.add(&choice);
            choice.on_selection_changed(move |e| {
                if known(&key).is_some_and(|i| i.at != e.index as i64) {
                    set(&key, "at", (e.index as i64).into());
                }
            });
            (ui::Control::from_id(choice.id()), 28)
        }
        Kind::Text => {
            let field = ui::TextField::new();
            field.set_position(x, 6);
            field.set_size(FIELD, 28);
            field.set_color(tc.control_bg);
            field.set_text_color(tc.text);
            area.add(&field);
            let sent = key.clone();
            field.on_text_changed(move |_| typed(&key));
            field.on_submit(move |_| {
                typed(&sent);
                flush(true);
            });
            (ui::Control::from_id(field.id()), 28)
        }
        Kind::Area => {
            let field = ui::TextArea::new();
            field.set_position(x, 6);
            field.set_size(FIELD, 70);
            field.set_color(tc.control_bg);
            field.set_text_color(tc.text);
            area.add(&field);
            field.on_text_changed(move |_| typed(&key));
            (ui::Control::from_id(field.id()), 70)
        }
        Kind::File => {
            let button = ui::Button::new(t("Edit as File"));
            button.set_position(x + FIELD as i32 - 130, 6);
            button.set_size(130, 28);
            button.set_color(tc.control_bg);
            area.add(&button);
            button.on_click(move |_| set(&key, "edit", true.into()));
            (ui::Control::from_id(button.id()), 28)
        }
    };
    let reset = ui::PlainButton::new("");
    reset.set_position(x + FIELD as i32 + 6, 7);
    reset.set_size(26, 26);
    reset.set_system_icon("arrow-back-up", ui::IconType::Outline, tc.text_secondary, 16);
    reset.set_tooltip(t("Set back to the default"));
    area.add(&reset);
    let key = item.key.clone();
    reset.on_click(move |_| {
        if let Some(d) = dialog() {
            d.typed.retain(|x| x.0 != key);
        }
        set(&key, "reset", true.into());
    });
    let error = label(&area, "", (x, 6 + tall + 4), FIELD, 11, tc.text_secondary);
    error.set_mark(ui::Mark::Warning);
    // Room for a complaint below fields for text.
    let complaint = if matches!(item.kind, Kind::Text | Kind::Area) { 18 } else { 0 };
    let height = (28 + lines.len() as i32 * LINE).max(6 + tall + complaint) + 14;
    area.set_size(FORM, height as u32);
    form.add(&area);
    (Row { place, field, reset, error }, height)
}

/// Brings the controls of a setting up to date.
fn present(row: &Row, item: &Item, value: bool) {
    row.reset.set_visible(item.changed);
    row.error.set_text(&fitted(&item.error, FIELD - ui::Mark::Warning.width(11), 11));
    row.error.set_tooltip(&item.error);
    if !value {
        return;
    }
    match item.kind {
        Kind::Toggle => row.field.set_state(item.on as u32),
        Kind::Choice => {
            row.field.set_state(if item.at < 0 { u32::MAX } else { item.at as u32 });
            row.field.set_tooltip(item.notes.get(item.at.max(0) as usize).map_or("", |n| n));
        }
        Kind::Text | Kind::Area if text_of(&row.field) != item.text => row.field.set_text(&item.text),
        _ => {}
    }
}

// ── What the user changes ──

fn known(key: &str) -> Option<&'static mut Item> {
    let d = dialog()?;
    d.extensions.iter_mut().flat_map(|e| &mut e.groups).flat_map(|g| &mut g.items).find(|i| i.key == key)
}

fn set(key: &str, name: &str, value: Value) {
    extensions::send(alloc::vec![("anycode/settingSet", lsp::object(&[("key", key.into()), (name, value)]))]);
}

fn typed(key: &str) {
    let Some(d) = dialog() else { return };
    d.typed.retain(|x| x.0 != key);
    d.typed.push((String::from(key), uptime_ms()));
}

/// Sends what was typed, at the latest when the user goes on.
fn flush(all: bool) {
    let Some(d) = dialog() else { return };
    let now = uptime_ms();
    let due: Vec<String> =
        d.typed.iter().filter(|x| all || now.wrapping_sub(x.1) >= PAUSE).map(|x| x.0.clone()).collect();
    d.typed.retain(|x| !due.contains(&x.0));
    for key in due {
        let shown = d.rows.iter().find(|r| {
            let (e, g, i) = r.place;
            d.extensions.get(e).and_then(|e| e.groups.get(g)).and_then(|g| g.items.get(i)).is_some_and(|i| i.key == key)
        });
        let Some(row) = shown else { continue };
        let words = text_of(&row.field);
        if known(&key).is_some_and(|i| i.text != words || !i.error.is_empty()) {
            set(&key, "text", words.as_str().into());
        }
    }
}

fn text_of(control: &ui::Control) -> String {
    // Long texts are rare here, so the size grows only when it is needed.
    let mut size = 1024;
    loop {
        let mut buf = alloc::vec![0u8; size];
        let n = (control.get_text(&mut buf) as usize).min(buf.len());
        if n + 1 < buf.len() || buf.len() >= 1 << 18 {
            let good = core::str::from_utf8(&buf[..n]);
            return String::from(good.unwrap_or_else(|e| core::str::from_utf8(&buf[..e.valid_up_to()]).unwrap_or("")));
        }
        size *= 4;
    }
}
