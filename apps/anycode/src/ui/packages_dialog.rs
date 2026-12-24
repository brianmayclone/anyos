//! The packages of the open project. Without a search it lists what the
//! project uses, with one it lists what the registry has.
use alloc::{format, string::String, vec::Vec};
use anyos_std::i18n::{t, tf};
use libanyui_client as ui;
use ui::Widget;

use super::notice::fitted;
use crate::logic::manifest::Source;
use crate::logic::packages::{self, Answer, Package, Question};
use crate::logic::registry::{self, Found, Registry};
use crate::{app, util::path};

const WIDTH: u32 = 680;
const HEIGHT: u32 = 540;
const EDGE: i32 = 24;
const INNER: u32 = WIDTH - 2 * EDGE as u32;
const LIST: i32 = 66;
const LIST_HEIGHT: u32 = 384;
const ROW: u32 = 58;
/// Milliseconds after the last key until a search starts.
const PAUSE: u32 = 500;
const TICK: u32 = 100;

struct Dialog {
    window: u32,
    registry: Registry,
    list: ui::ScrollView,
    status: ui::Label,
    /// Its width with and without the button that is not always there.
    room: [u32; 2],
    section: ui::DropDown,
    /// Only for projects with several members.
    member: Option<ui::DropDown>,
    install: Option<ui::Button>,
    update: ui::Button,
    files: Vec<String>,
    used: Vec<Package>,
    newest: Vec<(String, String)>,
    query: String,
    wait: u32,
    searching: bool,
    found: Vec<Found>,
    waiting: Vec<Question>,
    timer: u32,
}

static mut DIALOG: Option<Dialog> = None;
fn dialog() -> Option<&'static mut Dialog> {
    unsafe { (*core::ptr::addr_of_mut!(DIALOG)).as_mut() }
}

pub fn show() {
    if let Some(d) = dialog() {
        ui::Control::from_id(d.window).focus();
        return;
    }
    let Some(project) = app().current_project.as_ref() else { return };
    let registry = packages::registry(project);
    let files = packages::files(project);
    if files.is_empty() {
        app().status.set_analysis_status(t("This project has no packages."));
        return;
    }
    let tc = ui::theme::colors();
    let win = ui::Window::new(t("Manage Packages"), -1, -1, WIDTH, HEIGHT);
    win.set_modal(&app().main_window());
    let id = win.id();
    let content = ui::View::new();
    content.set_dock(ui::DOCK_FILL);
    content.set_color(tc.editor_bg);
    win.add(&content);

    let several = files.len() > 1;
    let choice = |items: &str, x: i32, width: u32, tip: &str| {
        let list = ui::DropDown::new(items);
        list.set_position(x, 20);
        list.set_size(width, 30);
        list.set_tooltip(tip);
        content.add(&list);
        list
    };
    let right = WIDTH as i32 - EDGE;
    let names = packages::uses(registry).map(t).join("|");
    let section = choice(&names, right - 140, 140, t("What new packages are for"));
    let member = several.then(|| {
        let names: Vec<&str> = files.iter().map(|f| path::basename(path::parent(f))).collect();
        choice(&names.join("|"), right - 140 - 10 - 150, 150, t("Where new packages are added"))
    });
    let search = ui::SearchField::new();
    search.set_position(EDGE, 20);
    search.set_size(INNER - 150 - if several { 160 } else { 0 }, 30);
    search.set_placeholder(&tf("Search {}", &[&registry.title()]));
    content.add(&search);

    let list = ui::ScrollView::new();
    list.set_position(EDGE, LIST);
    list.set_size(INNER, LIST_HEIGHT);
    list.set_color(tc.editor_bg);
    content.add(&list);
    let status = ui::Label::new("");
    let foot = HEIGHT as i32 - 52;
    status.set_font_size(13);
    status.set_text_color(tc.text_secondary);
    content.add(&status);

    let mut x = right;
    let mut button = |label: &str, color: u32| {
        let width = (ui::measure_text(label, 0, 13).0 + 36).max(110);
        let button = ui::Button::new(label);
        x -= width as i32;
        button.set_position(x, foot);
        button.set_size(width, 32);
        button.set_color(color);
        content.add(&button);
        x -= 10;
        button
    };
    let install = (registry == Registry::Npm).then(|| button(t("Install"), tc.accent));
    let close = button(t("Close"), tc.control_bg);
    let update = button(t("Update All"), tc.control_bg);
    let update_width = (ui::measure_text(t("Update All"), 0, 13).0 + 36).max(110) + 10;
    update.set_visible(false);
    status.set_position(EDGE, foot + 7);
    let room = (x - EDGE).max(60) as u32;
    let wide = room + update_width;

    if let Some(install) = &install {
        install.set_tooltip(t("Downloads the packages with npm"));
        install.on_click(move |_| {
            ui::Window::from_id(id).destroy();
            closed();
            crate::logic::commands::restore_node_packages();
        });
    }
    update.on_click(|_| update_all());
    close.on_click(move |_| {
        ui::Window::from_id(id).destroy();
        closed();
    });
    search.on_text_changed(|e| {
        let Some(d) = dialog() else { return };
        let words = String::from(e.text().trim());
        if words == d.query {
            return;
        }
        d.query = words;
        d.found.clear();
        d.searching = !d.query.is_empty();
        d.wait = if d.searching { PAUSE } else { 0 };
        fill();
    });
    search.on_submit(|_| {
        if let Some(d) = dialog().filter(|d| d.wait > 0) {
            d.wait = TICK;
        }
    });
    win.on_close(|_| closed());
    win.on_key_down(move |e| {
        if e.keycode == ui::KEY_ESCAPE {
            ui::Window::from_id(id).destroy();
            closed();
        }
    });
    let timer = ui::set_timer(TICK, tick);
    unsafe {
        DIALOG = Some(Dialog {
            window: id,
            registry,
            list,
            status,
            room: [room, wide],
            section,
            member,
            install,
            update,
            files,
            used: Vec::new(),
            newest: Vec::new(),
            query: String::new(),
            wait: 0,
            searching: false,
            found: Vec::new(),
            waiting: Vec::new(),
            timer,
        })
    };
    reload();
    let d = dialog().unwrap();
    let mut names: Vec<String> = d.used.iter().filter(|p| p.source == Source::Registry && registry::valid(&p.package)).map(|p| p.package.clone()).collect();
    names.sort();
    names.dedup();
    if !names.is_empty() {
        d.waiting.push(Question::Newest(registry, names));
    }
    search.focus();
}

fn closed() {
    if let Some(d) = unsafe { (*core::ptr::addr_of_mut!(DIALOG)).take() } {
        ui::kill_timer(d.timer);
    }
}

fn say(text: &str, failed: bool) {
    let Some(d) = dialog() else { return };
    let tc = ui::theme::colors();
    let updates = d.query.is_empty() && d.used.iter().filter(|p| newer(d, p).is_some()).count() > 1;
    d.status.set_size(d.room[!updates as usize], 20);
    d.status.set_text(text);
    d.status.set_tooltip(text);
    d.status.set_text_color(if failed { tc.destructive } else { tc.text_secondary });
}

fn tick() {
    let Some(d) = dialog() else { return };
    if d.wait > 0 {
        d.wait = d.wait.saturating_sub(TICK);
        if d.wait == 0 {
            d.waiting.retain(|q| !matches!(q, Question::Search(..)));
            d.waiting.push(Question::Search(d.registry, d.query.clone()));
        }
    }
    let waiting = core::mem::take(&mut d.waiting);
    d.waiting = waiting.into_iter().filter_map(|q| packages::ask(q).err()).collect();
    match packages::answer() {
        // The answer to an earlier search is of no use.
        Some(Answer::Found(words, found)) if words == d.query => {
            d.searching = false;
            let reached = found.is_some();
            d.found = found.unwrap_or_default();
            fill();
            if !reached {
                say(&tf("{} cannot be reached.", &[&d.registry.title()]), true);
            }
        }
        Some(Answer::Newest(newest)) => {
            d.newest = newest;
            if d.query.is_empty() {
                fill();
            }
        }
        _ => {}
    }
}

/// Reads the project files again.
fn reload() {
    let (Some(d), Some(project)) = (dialog(), app().current_project.as_ref()) else { return };
    d.used = packages::list(project);
    fill();
}

/// The version to change to, if there is a newer one.
fn newer(d: &Dialog, package: &Package) -> Option<String> {
    if package.source != Source::Registry {
        return None;
    }
    let newest = &d.newest.iter().find(|(name, _)| *name == package.package)?.1;
    registry::outdated(d.registry, &package.version, newest).then(|| newest.clone())
}

fn done(result: Result<(), &'static str>, text: String) {
    match result {
        Ok(()) => {
            reload();
            let npm = dialog().is_some_and(|d| d.registry == Registry::Npm);
            say(&if npm { format!("{text} {}", t("Install downloads it.")) } else { text }, false);
        }
        Err(error) => say(t(error), true),
    }
}

fn update_all() {
    let Some(d) = dialog() else { return };
    let mut result = Ok(());
    let mut count = 0;
    for package in d.used.clone() {
        let Some(new) = newer(d, &package) else { continue };
        result = packages::set_version(d.registry, &package, &registry::renewed(&package.version, &new));
        if result.is_err() {
            break;
        }
        count += 1;
    }
    if count > 0 {
        reload();
    }
    match result {
        Ok(()) => say(&tf("{} packages updated.", &[&count]), false),
        Err(error) => say(t(error), true),
    }
}

fn fill() {
    let Some(d) = dialog() else { return };
    d.list.clear();
    let updates = d.used.iter().filter(|p| newer(d, p).is_some()).count();
    d.update.set_visible(d.query.is_empty() && updates > 1);
    if let Some(install) = &d.install {
        install.set_enabled(!d.used.is_empty());
    }
    if d.query.is_empty() {
        for package in &d.used {
            used_row(d, package);
        }
        match (d.used.len(), updates) {
            (0, _) => {
                empty(d, t("This project uses no packages yet. Search for one above."));
                say("", false);
            }
            (_, 0) => say("", false),
            (_, 1) => say(t("1 package has a new version."), false),
            (_, n) => say(&tf("{} packages have a new version.", &[&n]), false),
        }
        return;
    }
    for found in &d.found {
        found_row(d, found);
    }
    if d.found.is_empty() {
        empty(d, t(if d.searching { "Searching..." } else { "Nothing found" }));
    }
    say("", false);
}

fn empty(d: &Dialog, text: &str) {
    let label = ui::Label::new(text);
    label.set_position(0, LIST_HEIGHT as i32 / 2 - 14);
    label.set_size(INNER, 20);
    label.set_text_align(ui::TEXT_ALIGN_CENTER);
    label.set_text_color(ui::theme::colors().text_secondary);
    d.list.add(&label);
}

/// A row with two lines of text and room for buttons on the right.
fn row(d: &Dialog, name: &str, version: &str, about: &str, color: u32, buttons: u32) -> ui::View {
    let tc = ui::theme::colors();
    let row = ui::View::new();
    row.set_dock(ui::DOCK_TOP);
    row.set_size(INNER, ROW);
    row.set_color(tc.editor_bg);
    if let Some(icon) = ui::Icon::system("package", ui::IconType::Outline, tc.text_secondary, 24) {
        let image = icon.into_image_view(24, 24);
        image.set_position(4, 17);
        row.add(&image);
    }
    let room = INNER - 44 - buttons - 14;
    let line = |text: &str, x: i32, y: i32, size: u16, room: u32, color: u32| {
        let shown = fitted(text, room, size);
        let label = ui::Label::new(&shown);
        label.set_position(x, y);
        label.set_size(room, 18);
        label.set_font_size(size as u32);
        label.set_text_color(color);
        if shown != text {
            label.set_tooltip(text);
        }
        row.add(&label);
        ui::measure_text(&shown, 0, size).0
    };
    let side = ui::measure_text(version, 0, 12).0 + 4;
    let used = line(name, 44, 9, 14, room.saturating_sub(side + 10), tc.text);
    line(version, 44 + used as i32 + 10, 11, 12, side, tc.text_secondary);
    line(about, 44, 31, 12, room, color);
    d.list.add(&row);
    row
}

fn used_row(d: &Dialog, package: &Package) {
    let tc = ui::theme::colors();
    let newer = newer(d, package);
    let mut about = match package.source {
        Source::Registry => String::new(),
        Source::Folder => String::from(t("From a folder")),
        Source::Git => String::from(t("From a Git repository")),
        Source::Workspace if package.name.starts_with("@anyos/") => String::from(t("Comes with anyOS")),
        Source::Workspace => String::from(t("Version of the workspace")),
    };
    let mut more = |text: &str| {
        if !about.is_empty() {
            about.push_str(" · ");
        }
        about.push_str(text);
    };
    more(t(packages::uses(d.registry)[package.section]));
    if d.files.len() > 1 {
        more(path::basename(path::parent(&package.file)));
    }
    if let Some(new) = &newer {
        more(&tf("Version {} is available", &[new]));
    }
    let version = if package.source == Source::Registry { package.version.as_str() } else { "" };
    let color = if newer.is_some() { tc.accent } else { tc.text_secondary };
    let row = row(d, &package.name, version, &about, color, 84);
    let button = |right: i32, icon: &str, tip: &str| {
        let button = ui::PlainButton::new("");
        button.set_position(INNER as i32 - right, 14);
        button.set_size(30, 30);
        button.set_system_icon(icon, ui::IconType::Outline, tc.text_secondary, 18);
        button.set_tooltip(tip);
        row.add(&button);
        button
    };
    let registry = d.registry;
    if let Some(new) = newer {
        let package = package.clone();
        button(80, "refresh", &tf("Update to {}", &[&new])).on_click(move |_| {
            let result = packages::set_version(registry, &package, &registry::renewed(&package.version, &new));
            done(result, tf("{} updated.", &[&package.name]));
        });
    }
    let package = package.clone();
    button(44, "trash", &tf("Remove {}", &[&package.name])).on_click(move |_| {
        match packages::remove(registry, &package) {
            Ok(()) => {
                reload();
                say(&tf("{} removed.", &[&package.name]), false);
            }
            Err(error) => say(t(error), true),
        }
    });
}

fn found_row(d: &Dialog, found: &Found) {
    let tc = ui::theme::colors();
    let row = row(d, &found.name, &found.version, &found.about, tc.text_secondary, 110);
    let button = ui::Button::new(t("Add"));
    button.set_size(96, 28);
    button.set_position(INNER as i32 - 110, 15);
    button.set_font_size(12);
    button.set_tooltip(&tf("Downloads: {}", &[&found.downloads]));
    if d.used.iter().any(|p| p.package == found.name) {
        button.set_text(t("Added"));
        button.set_enabled(false);
    }
    row.add(&button);
    let (name, version) = (found.name.clone(), found.version.clone());
    button.on_click(move |_| {
        let Some(d) = dialog() else { return };
        let member = d.member.as_ref().map_or(0, |m| m.selected_index() as usize);
        let Some(file) = d.files.get(member) else { return };
        let section = (d.section.selected_index() as usize).min(2);
        let result = packages::add(d.registry, file, section, &name, &version);
        done(result, tf("{} added.", &[&name]));
    });
}
