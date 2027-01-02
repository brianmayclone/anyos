//! System Update: releases of anyOS and drivers in one list, both from
//! /System/bin/sysupdate.

pub mod new_devices;
mod activity;
mod protocol;
mod queue;

use crate::{icons, layout, model};
use alloc::{format, string::String};
use anyos_std::{i18n, i18n::t, process};
use libanyui_client as ui;
use queue::{queue, Item, Kind, Queue, State};
use ui::Widget;
use activity::{Action, action};

struct Page {
    panel: u32,
    arrows: Option<(ui::ImageView, ui::Icon, alloc::vec::Vec<u32>, usize)>,
    title: ui::Label,
    description: ui::Label,
    progress: ui::ProgressBar,
    check: ui::Button,
    install: ui::Button,
    list: ui::Card,
}
static mut PAGE: Option<Page> = None;

/// A theme or language switch can replace the widgets while the updater
/// works. The queue is independent of the current view.
pub fn build(parent: &ui::ScrollView) -> u32 {
    let panel = ui::View::new();
    panel.set_dock(ui::DOCK_TOP);
    panel.set_auto_size(true);
    panel.set_color(layout::bg());
    layout::build_page_header(
        &panel,
        t("Software Update"),
        &format!("{}  ·  anyOS {}", t("Installed"), env!("ANYOS_VERSION")),
    );

    let card = layout::build_auto_card(&panel);
    let status = ui::View::new();
    status.set_dock(ui::DOCK_TOP);
    status.set_size(480, 58);
    status.set_margin(20, 18, 20, 10);
    card.add(&status);
    let arrows = ui::Icon::system("refresh", ui::IconType::Outline, layout::accent(), 72).map(|icon| {
        let image = ui::ImageView::new(36, 36);
        image.set_pixels(&icon.pixels, 72, 72);
        image.set_dock(ui::DOCK_LEFT);
        image.set_margin(0, 8, 16, 14);
        status.add(&image);
        (image, icon, alloc::vec![0; 72 * 72], 0)
    });
    let title = ui::Label::new("");
    title.set_dock(ui::DOCK_TOP);
    title.set_size(440, 28);
    title.set_font_size(17);
    status.add(&title);
    let description = ui::Label::new("");
    description.set_dock(ui::DOCK_FILL);
    description.set_font_size(12);
    description.set_text_color(layout::text_dim());
    status.add(&description);

    let progress = ui::ProgressBar::new(0);
    progress.set_dock(ui::DOCK_TOP);
    progress.set_size(400, 8);
    progress.set_margin(20, 0, 20, 16);
    card.add(&progress);
    let separator = ui::Divider::new();
    separator.set_dock(ui::DOCK_TOP);
    separator.set_size(552, 1);
    separator.set_margin(20, 0, 20, 0);
    card.add(&separator);

    let actions = ui::View::new();
    actions.set_dock(ui::DOCK_TOP);
    actions.set_size(544, 32);
    actions.set_margin(20, 12, 20, 16);
    card.add(&actions);
    let install = ui::Button::new(t("Install all"));
    install.set_dock(ui::DOCK_RIGHT);
    install.set_size(164, 32);
    install.set_color(layout::accent());
    install.on_click(|_| {
        let Some(q) = queue() else { return };
        if !q.busy() { q.install(None) }
    });
    actions.add(&install);
    let check = ui::Button::new(t("Check for Updates"));
    check.set_dock(ui::DOCK_LEFT);
    check.set_size(184, 32);
    check.on_click(|_| {
        if let Some(q) = queue() {
            match action(q.busy(), q.has(State::Restart)) {
                Action::Busy => (),
                Action::Restart => process::reboot(),
                Action::Check => q.check(true),
            }
        }
    });
    actions.add(&check);

    let list = layout::build_auto_card(&panel);
    build_apps(&panel);
    parent.add(&panel);
    let id = panel.id();
    unsafe { PAGE = Some(Page { panel: id, arrows, title, description, progress, check, install, list }) };
    if queue().is_none() {
        queue::open(refresh);
        if let Some(q) = queue() {
            q.check(true);
        }
    }
    render();
    id
}

/// The programs of the App Store. /System/storekeeper reads the first switch.
fn build_apps(panel: &ui::View) {
    let profile = || libconf_schema::profile("settings");
    let card = layout::build_auto_card(panel);
    let update = profile().read_bool("store/update_apps").unwrap_or(true);
    build_app_switch(&card, t("Update Android apps automatically"), update, move |on| {
        profile().write_bool("store/update_apps", on).is_ok()
    });
    // Only if an app has asked for messages.
    if let Some(on) = libaxe::messages() {
        build_app_switch(&card, t("Receive messages for Android apps through Google"), on, |on| {
            let tid = process::spawn("/System/bin/axe", if on { "axe messages on" } else { "axe messages off" });
            tid != 0 && tid != u32::MAX && process::waitpid(tid) == 0
        });
    }
}

fn build_app_switch(card: &ui::Card, text: &str, on: bool, save: impl Fn(bool) -> bool + 'static) {
    let row = ui::View::new();
    row.set_dock(ui::DOCK_TOP);
    row.set_size(552, 44);
    row.set_margin(20, 4, 20, 4);
    let label = ui::Label::new(text);
    label.set_position(0, 12);
    label.set_size(400, 20);
    row.add(&label);
    card.add(&row);
    let toggle = layout::add_toggle_to_row(&row, on);
    toggle.on_checked_changed(move |e| {
        if !save(e.checked) {
            ui::show_notification(t("Settings"), t("Could not save your preference."), None, 3500);
        }
    });
}

pub fn shutdown() {
    queue::close();
    unsafe { PAGE = None };
}
/// The page may be gone while its queue still works.
fn refresh() {
    let page = unsafe { (*core::ptr::addr_of!(PAGE)).as_ref() };
    if page.is_some_and(|p| crate::app().pages.iter().any(|e| e.panel_id == p.panel)) {
        render();
    }
}

/// The same timer also drives the separate driver dialog, which has no Page.
fn animate() {
    let Some(page) = (unsafe { (*core::ptr::addr_of_mut!(PAGE)).as_mut() }) else { return };
    let Some((image, icon, pixels, frame)) = &mut page.arrows else { return };
    let state = crate::app();
    if state.pages.get(state.active_idx).map(|entry| entry.panel_id) != Some(page.panel) {
        return;
    }
    if queue().is_some_and(|q| q.busy()) && ui::theme::animations_enabled() {
        *frame = (*frame + 1) % 16;
        activity::rotate(&icon.pixels, pixels, 72, *frame, layout::accent());
        image.set_pixels(pixels, 72, 72);
    } else if *frame != 0 {
        *frame = 0;
        image.set_pixels(&icon.pixels, 72, 72);
    }
}

fn render() {
    let Some(p) = (unsafe { (*core::ptr::addr_of!(PAGE)).as_ref() }) else { return };
    let Some(q) = queue() else { return };
    let offers = |i: &&Item| matches!(i.state, State::Offered | State::Failed) && !i.choice();
    let offered = q.items.iter().filter(offers).count();
    let restart = action(q.busy(), q.has(State::Restart)) == Action::Restart;
    p.check.set_text(t(if restart { "Restart now" } else { "Check for Updates" }));
    p.check.set_enabled(!q.busy());
    p.check.set_color(if restart || offered == 0 { layout::accent() } else { ui::theme::colors().control_bg });
    // One main action at a time, the restart comes first.
    p.install.set_color(if restart { ui::theme::colors().control_bg } else { layout::accent() });
    p.install.set_visible(offered > 0);
    p.install.set_enabled(!q.busy());
    p.progress.set_visible(q.progress.is_some());
    p.progress.set_state(q.progress.unwrap_or(0));

    let failed = q.error.is_some() && q.items.is_empty() && !q.busy();
    p.title.set_mark(if failed { ui::Mark::Error } else { ui::Mark::None });
    let (title, note) = summary(q, offered);
    p.title.set_text(&title);
    p.description.set_text(&note);

    p.list.set_visible(!q.items.is_empty());
    p.list.clear();
    for (i, item) in q.items.iter().enumerate() {
        if i > 0 {
            layout::build_separator(&p.list);
        }
        let row = row(&p.list, item, false);
        if matches!(item.state, State::Offered | State::Failed) {
            let button = ui::Button::new(t(if item.state == State::Failed { "Try again" } else { "Install" }));
            button.set_dock(ui::DOCK_RIGHT);
            button.set_size(112, 28);
            button.set_margin(8, 14, 0, 14);
            button.set_enabled(!q.checking());
            button.on_click(move |_| {
                if let Some(q) = queue() {
                    q.install(Some(i))
                }
            });
            row.0.add(&button);
        } else {
            row.0.add(&state_label(item.state));
        }
        row.0.add(&row.1);
    }
}
fn summary(q: &Queue, offered: usize) -> (String, String) {
    let line = |a: &str, b: String| (String::from(a), b);
    if q.checking() {
        return line(
            t("Checking for updates…"),
            t("Looking for anyOS releases and drivers for your devices.").into(),
        );
    }
    if q.busy() {
        let title = match q.progress {
            Some(n) => format!("{}  ·  {} %", t("Installing updates…"), n),
            None => t("Installing updates…").into(),
        };
        if q.items.iter().any(new_devices::tests_picture) {
            return line(t("Testing the graphics driver"), t("If the screen stays dark, anyOS restarts with the previous display.").into());
        }
        return (title, t("Keep your computer turned on.").into());
    }
    if offered > 0 {
        let note = match &q.error {
            Some(code) => message(code),
            None => t("Drivers start right away. A new anyOS version needs a restart.").into(),
        };
        return (format!("{}  ·  {}", t("Updates available"), offered), note);
    }
    if q.has(State::Restart) {
        return line(t("Update installed"), t("Restart your computer to finish the update.").into());
    }
    if let Some(code) = &q.error {
        return line(t("Update unavailable"), message(code));
    }
    if q.items.iter().any(without_driver) {
        return line(t("Not every driver could be installed"), t("The list shows the result for each device.").into());
    }
    if q.items.iter().any(|i| i.choice() && i.state == State::Offered) {
        return line(
            t("A graphics driver is available"),
            t("Your screen works without it. 3D needs the driver of the maker.").into(),
        );
    }
    line(t("Your system is up to date"), t("There are no updates for anyOS and your drivers.").into())
}

/// Its search ended without a driver that runs.
fn without_driver(item: &Item) -> bool {
    matches!(item.state, State::Nothing | State::Reverted | State::Stopped | State::Failed)
}
/// PCI has no class for the radios that sit on USB.
fn kind(class: [u8; 3]) -> model::Class {
    if class[0] == 0xe0 { model::usb(class) } else { model::pci(class) }
}
/// What a single device is. The names of the classes stand for all of a kind.
fn one(class: model::Class) -> &'static str {
    use model::Class::*;
    t(match class {
        Graphics => "Graphics card",
        Network => "Network adapter",
        Bluetooth => "Bluetooth adapter",
        Audio => "Audio device",
        Camera => "Camera",
        Printer => "Printer",
        Input => "Input device",
        _ => return i18n::either(class.label(false), class.label(true)),
    })
}
/// Icon, name and details of an item. The texts come last because they fill
/// what the caller leaves.
/// The words of a device name without the number that vendors put behind it
fn plain(name: &str) -> &str {
    match name.rsplit_once(" - ") {
        Some((words, id)) if id.len() == 4 && id.bytes().all(|b| b.is_ascii_hexdigit()) => words,
        _ => name,
    }
}
/// `simple` leaves out identifiers and versions.
fn row(list: &ui::Card, item: &Item, simple: bool) -> (ui::View, ui::View) {
    let row = ui::View::new();
    row.set_dock(ui::DOCK_TOP);
    row.set_size(552, 56);
    row.set_margin(20, 4, 20, 4);
    list.add(&row);
    let (icon, title, details) = match &item.kind {
        Kind::System(plan) => (
            layout::symbol("refresh", 32),
            format!("anyOS {}", plan.version),
            format!("{}: {}  ·  {}", t("Files to update"), plan.files, bytes(plan.download)),
        ),
        Kind::Driver(d) => {
            let class = one(kind(d.class));
            let details = match (&d.old, &d.new) {
                _ if item.reason.is_some() => t(item.reason.unwrap_or("")).into(),
                _ if simple => item.name.as_ref().map_or(String::new(), |_| class.into()),
                (Some(old), Some(new)) => format!("{}  ·  {old} → {new}", t("Driver update")),
                (_, Some(new)) if d.choice => format!("{}  ·  {new}", t("Runs without 3D, driver of the maker available")),
                (_, Some(new)) => format!("{}  ·  {new}", t("Driver for a device without one")),
                _ if item.name.is_some() => format!("{class}  ·  {}", d.id),
                _ => d.id.clone(),
            };
            let image = ui::ImageView::new(32, 32);
            let pixels = match d.class {
                // A socket for a cable says the wrong thing about Wi-Fi.
                [2, 0x80, _] | [0x0d, 0x20 | 0x21 | 0x80, _] => icons::wireless(model::Binding::Detected, 32),
                class => icons::pixels(kind(class), model::Binding::Detected, 32),
            };
            image.set_pixels(&pixels, 32, 32);
            let name = item.name.as_deref().map(|n| if simple { plain(n) } else { n }.into());
            let name = name.unwrap_or_else(|| class.into());
            (Some(image), name, details)
        }
    };
    if let Some(image) = icon {
        image.set_dock(ui::DOCK_LEFT);
        image.set_margin(0, 12, 14, 12);
        row.add(&image);
    }
    let texts = ui::View::new();
    texts.set_dock(ui::DOCK_FILL);
    let name = ui::Label::new(&title);
    name.set_dock(ui::DOCK_TOP);
    name.set_size(300, 22);
    name.set_margin(0, if details.is_empty() { 17 } else { 8 }, 0, 0);
    name.set_font_size(14);
    name.set_text_color(layout::text());
    texts.add(&name);
    let info = ui::Label::new(&details);
    info.set_dock(ui::DOCK_TOP);
    info.set_size(300, 18);
    info.set_font_size(12);
    info.set_text_color(layout::text_dim());
    texts.add(&info);
    (row, texts)
}
fn state_label(state: State) -> ui::Label {
    use ui::Mark;
    let (text, mark) = match state {
        State::Offered | State::Waiting => ("Waiting…", Mark::None),
        State::Looking => ("Searching…", Mark::None),
        State::Searching => ("Downloading…", Mark::None),
        State::Installing => ("Installing…", Mark::None),
        State::Done => ("Installed", Mark::Success),
        State::Stored => ("Stored, not in use", Mark::None),
        State::Restart => ("Restart required", Mark::Warning),
        State::Nothing => ("No suitable driver", Mark::None),
        State::Stopped => ("Not started", Mark::None),
        State::Reverted => ("Did not start, undone", Mark::Warning),
        State::Failed => ("Failed", Mark::Error),
    };
    let text = t(text);
    let label = ui::Label::new(text);
    label.set_dock(ui::DOCK_RIGHT);
    label.set_size(ui::measure_text(text, 0, 13).0 + 8 + mark.width(13), 20);
    label.set_margin(8, 18, 0, 18);
    label.set_font_size(13);
    label.set_text_align(ui::TEXT_ALIGN_RIGHT);
    label.set_text_color(if mark == Mark::None { layout::text_dim() } else { layout::text() });
    label.set_mark(mark);
    label
}

fn message(code: &str) -> String {
    if let Some(missing) = code.strip_prefix("storage ").and_then(|n| n.parse::<u64>().ok()) {
        // Never less than what is needed: `bytes` rounds by up to 5 %.
        let enough = bytes(missing.saturating_add(missing / 16));
        return t("{} more free space is needed. Delete something and try again.").replace("{}", &enough);
    }
    String::from(t(match code {
        "network" => "Check your internet connection and try again.",
        "admin" => "Nothing was installed. An administrator has to agree.",
        "signature" => "The update signature could not be verified.",
        "manifest" => "The release information is invalid.",
        "storage" => "Check free space and write permissions.",
        "unsupported" => "This system does not support this update.",
        "boot" => "The start partition is damaged or holds files of another system. anyOS was not changed.",
        "busy" => "Another update is already running.",
        "install" => "Installation failed. Check for updates again.",
        "unavailable" => "The system updater could not be started.",
        _ => "The updater did not return a valid result.",
    }))
}

fn bytes(n: u64) -> String {
    if n < 1024 {
        return format!("{} B", n);
    }
    let mut unit = 1024u64;
    let mut suffix = "KiB";
    for next in ["MiB", "GiB", "TiB", "PiB", "EiB"] {
        if n / unit < 1024 {
            break;
        }
        unit *= 1024;
        suffix = next;
    }
    let tenths = (n as u128 * 10 + unit as u128 / 2) / unit as u128;
    format!("{} {}", anyos_std::i18n::decimal(tenths as u64), suffix)
}
