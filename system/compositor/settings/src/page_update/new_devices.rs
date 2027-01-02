//! Shown at the first login when devices have no driver: a card on the bare
//! background that finds and installs drivers by itself. The desktop appears
//! when it closes.
use super::{
    message,
    protocol::Driver,
    queue::{self, queue, Item, Kind, State},
    row, state_label,
};
use crate::layout;
use alloc::{format, vec::Vec};
use anyos_std::{i18n::t, net, process, sys};
use libanyui_client as ui;
use ui::Widget;

const W: u32 = 560;
const HERO: u32 = 200;
/// Most rows that fit without scrolling
const ROWS: u32 = 3;
const ROW: u32 = 65;
/// Without a network the desktop does not wait longer than this.
const CONNECT_MS: u32 = 8_000;
/// Name service and routes follow the address.
const SETTLE_MS: u32 = 500;

struct View {
    /// None as a page of the introduction, which has its own button
    win: Option<ui::Window>,
    title: ui::Label,
    note: ui::Label,
    list: ui::Card,
    button: Option<ui::Button>,
}
#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Connecting,
    Searching,
    Installing,
}
struct Setup {
    stage: Stage,
    /// Start of the wait for a network
    since: u32,
    /// Time when the network was there
    online: Option<u32>,
    /// All devices without a driver, whether the catalog has one or not
    devices: Vec<Item>,
    /// Gone while the search or installation goes on
    view: Option<View>,
    /// The user closed the card, so it does not come back.
    dismissed: bool,
    /// No network for a while
    offline: bool,
}
static mut SETUP: Option<Setup> = None;
fn setup() -> Option<&'static mut Setup> {
    unsafe { (*core::ptr::addr_of_mut!(SETUP)).as_mut() }
}

fn online() -> bool {
    let mut config = [0u8; 24];
    net::get_config(&mut config) == 0 && config[..4] != [0; 4] && config[22] != 0
}
fn missing() -> Vec<sys::DriverTarget> {
    let mut all = sys::driver_update_targets();
    all.retain(|t| t.missing);
    all
}

pub fn needed() -> bool {
    !missing().is_empty()
}
/// Collect the devices and start. False if there is nothing to do.
fn start() -> bool {
    let devices: Vec<Item> = missing()
        .iter()
        .map(|t| {
            let [bus, device, function] = t.place;
            let mut item = Item::new(Kind::Driver(Driver {
                address: format!("{bus:02x}:{device:02x}.{function}"),
                id: format!("{:04X}:{:04X}", t.id[0], t.id[1]),
                class: t.class,
                old: None,
                new: None,
                choice: false,
            }));
            item.state = if t.graphics_stopped { State::Stopped } else { State::Looking };
            item
        })
        .collect();
    if process::getuid() != 0 || devices.is_empty() {
        return false;
    }
    let since = sys::uptime_ms();
    // The desktop does not say it again.
    if let Some(t) = missing().iter().find(|t| t.graphics_stopped) {
        let id = format!("{:04X}:{:04X}", t.id[0], t.id[1]);
        let _ = libconf_schema::profile("settings").write_string("graphics_notice", &id);
    }
    // For graphics there is nothing to search for.
    let search = devices.iter().any(|i| i.state != State::Stopped);
    let stage = if search { Stage::Connecting } else { Stage::Installing };
    unsafe {
        SETUP = Some(Setup { stage, since, online: None, devices, view: None, dismissed: false, offline: false })
    };
    queue::open(changed);
    if search {
        ui::set_timer_raw(200, connect, 0);
    }
    true
}
pub fn run() {
    if !start() {
        return;
    }
    // Only once, however it ends and whether there is a network or not
    let _ = libconf_schema::profile("settings").write_bool("introduced", true);
    if let Some(s) = setup() {
        s.view = Some(open((s.devices.len() as u32).min(ROWS)));
    }
    render();
    // Ends with the window.
    ui::run();
    finish();
}
/// Show the search inside the introduction. It starts with the first call.
pub fn attach(parent: &ui::View, height: u32) {
    if setup().is_none() && !start() {
        return;
    }
    if let Some(s) = setup() {
        s.dismissed = false;
        s.view = Some(fill(parent, height - HERO - 90));
    }
    render();
}
pub fn shown() -> bool {
    setup().is_some_and(|s| s.view.is_some())
}
/// Milliseconds to leave the result on the page once everything is done, longer
/// if it says more than that all is well. `None` while there is work.
pub fn settled() -> Option<u32> {
    let Some(s) = setup() else { return Some(0) };
    if s.stage != Stage::Installing || queue().is_some_and(|q| q.busy()) {
        return None;
    }
    Some(if s.devices.iter().all(|i| i.state == State::Done) { 2500 } else { 5000 })
}
/// Whether something is being searched for or installed right now
pub fn working() -> bool {
    setup().is_some_and(|s| s.stage != Stage::Connecting) && queue().is_some_and(|q| q.busy())
}
/// The introduction goes on. What runs already goes on without a page.
pub fn detach() {
    if let Some(s) = setup() {
        s.view = None;
        s.dismissed = !s.offline;
    }
}
/// Complete the work after the last window closed.
pub fn finish() {
    let Some(s) = setup() else { return };
    if s.stage == Stage::Connecting {
        // Look as soon as there is a network, and show it over the desktop.
        while !online() {
            process::sleep(3000);
        }
        process::sleep(SETTLE_MS);
        if s.dismissed {
            begin(s);
        } else {
            s.view = Some(open((s.devices.len() as u32).min(ROWS)));
            begin(s);
            ui::run();
        }
    }
    // The user went on to the desktop in the meantime.
    while queue().is_some_and(|q| q.busy()) {
        queue::advance();
        process::sleep(100);
    }
    queue::close();
}
extern "C" fn connect(timer: u32, _: u32, _: u64) {
    let Some(s) = setup() else { return };
    let now = sys::uptime_ms();
    if s.stage != Stage::Connecting {
        return ui::kill_timer(timer);
    }
    if online() {
        let there = *s.online.get_or_insert(now);
        if now.wrapping_sub(there) >= SETTLE_MS {
            ui::kill_timer(timer);
            begin(s);
        }
    } else if now.wrapping_sub(s.since) >= CONNECT_MS {
        s.offline = true;
        if s.view.as_ref().is_some_and(|v| v.win.is_some()) {
            ui::kill_timer(timer);
            close();
        } else {
            render();
        }
    }
}
fn begin(s: &mut Setup) {
    s.stage = Stage::Searching;
    if let Some(q) = queue() {
        q.check(false);
    }
}
/// Go on to the desktop. What runs already goes on without the card.
fn close() {
    if let Some(v) = setup().and_then(|s| s.view.take()) {
        if let Some(win) = v.win {
            win.destroy();
        }
    }
}

fn dismiss() {
    if let Some(s) = setup() {
        s.dismissed = true;
    }
    close();
}

fn changed() {
    let Some(s) = setup() else { return };
    let Some(q) = queue() else { return };
    if s.stage == Stage::Searching && !q.busy() {
        s.stage = Stage::Installing;
        if !q.items.is_empty() {
            return q.install(None);
        }
    }
    let found = |item: &Item| {
        let Kind::Driver(own) = &item.kind else { return None };
        // The catalog lists equal devices once.
        q.items.iter().find(|i| matches!(&i.kind, Kind::Driver(d) if d.id == own.id))
    };
    for item in s.devices.iter_mut().filter(|i| i.state != State::Stopped) {
        match found(item) {
            Some(i) => {
                item.state = i.state;
                item.reason = i.reason;
                item.name = i.name.clone().or_else(|| item.name.take());
            }
            // Without a catalog nobody knows whether there is a driver.
            None if s.stage == Stage::Installing && q.error.is_some() => item.state = State::Failed,
            None if s.stage == Stage::Installing => item.state = State::Nothing,
            None => {}
        }
    }
    render();
}
fn render() {
    let Some(s) = setup() else { return };
    let (Some(q), Some(v)) = (queue(), &s.view) else { return };
    v.list.clear();
    for (n, item) in s.devices.iter().enumerate() {
        if n > 0 {
            layout::build_separator(&v.list);
        }
        let (row, texts) = row(&v.list, item, true);
        // Without a network nothing is searched for.
        let waits = s.offline && s.stage == Stage::Connecting && item.state == State::Looking;
        let shown = if waits { State::Waiting } else { item.state };
        // The ring is at the right edge, a quiet word for it to its left.
        let working = matches!(shown, State::Looking | State::Searching | State::Installing);
        if working {
            let ring = ui::Spinner::new();
            ring.set_dock(ui::DOCK_RIGHT);
            ring.set_size(20, 20);
            ring.set_margin(8, 18, 0, 18);
            ring.set_progress(None);
            row.add(&ring);
        }
        let state = state_label(shown);
        if working {
            state.set_text_color(layout::text_dim());
        }
        row.add(&state);
        row.add(&texts);
    }
    let has = |state| s.devices.iter().any(|i| i.state == state);
    let working = s.stage != Stage::Installing || q.busy();
    let (title, note) = match s.stage {
        Stage::Connecting if s.offline => (
            "No network connection",
            "anyOS looks for drivers as soon as you are connected.",
        ),
        Stage::Connecting => ("Setting up your devices", "Connecting to the network…"),
        Stage::Searching => ("Setting up your devices", "Searching for drivers for your devices…"),
        // Not every card can show the former picture again without a new start.
        _ if q.busy() && s.devices.iter().any(tests_picture) => (
            "Testing the graphics driver",
            "If the screen stays dark, anyOS restarts with the previous display.",
        ),
        _ if q.busy() => ("Setting up your devices", "anyOS found drivers and is installing them."),
        _ if has(State::Restart) => ("Almost done", "Restart your computer to finish the update."),
        _ if has(State::Done) && s.devices.iter().any(super::without_driver) => {
            ("Not every driver could be installed", "The other devices are ready.")
        }
        _ if has(State::Done) => ("Your devices are ready", "You can use them right away."),
        _ if has(State::Stored) => {
            ("The graphics driver is stored", "anyOS does not use it yet. Your screen works without it.")
        }
        _ if has(State::Reverted) => {
            ("The driver did not start", "anyOS undid the change. Your system is unchanged.")
        }
        _ if has(State::Stopped) => {
            ("Graphics acceleration did not start", "Your screen works without it.")
        }
        _ => match q.error.as_deref() {
            Some(_) => ("Drivers could not be loaded", ""),
            None => (
                "No suitable driver found",
                "You can search again in Settings under System updates.",
            ),
        },
    };
    v.title.set_text(t(title));
    match q.error.as_deref().filter(|_| note.is_empty()) {
        Some(code) => v.note.set_text(&message(code)),
        None => v.note.set_text(t(note)),
    }
    if let Some(button) = &v.button {
        button.set_text(t(if working { "Continue in background" } else { "Done" }));
    }
}

/// A graphics driver is being installed and starts right after that.
pub(super) fn tests_picture(item: &Item) -> bool {
    item.state == State::Installing && matches!(&item.kind, Kind::Driver(d) if d.class[0] == 3 && libdevices::about::starts_at_once(&d.id))
}

fn open(rows: u32) -> View {
    let body = rows * ROW + 24;
    let height = HERO + 96 + body + 66;
    let flags = ui::WIN_FLAG_BORDERLESS
        | ui::WIN_FLAG_NOT_RESIZABLE
        | ui::WIN_FLAG_SKIP_TASKBAR
        | ui::WIN_FLAG_SHADOW;
    let win = ui::Window::new_with_flags(t("New devices"), -1, -1, W, height, flags);
    let page = ui::View::new();
    page.set_position(0, 0);
    page.set_size(W, height - 66);
    win.add(&page);
    let mut view = fill(&page, body);
    let button = ui::Button::new("");
    button.set_position((W as i32 - 220) / 2, height as i32 - 52);
    button.set_size(220, 34);
    button.set_color(ui::theme::colors().accent);
    button.on_click(|_| dismiss());
    win.add(&button);
    win.on_close(|_| dismiss());
    win.on_key_down(|e| {
        if e.keycode == ui::KEY_ENTER || e.keycode == ui::KEY_ESCAPE {
            dismiss();
        }
    });
    (view.win, view.button) = (Some(win), Some(button));
    view
}
/// Picture, texts and list. `body` is the height of the list.
fn fill(page: &ui::View, body: u32) -> View {
    let tc = ui::theme::colors();
    let hero = ui::ImageView::new(W, HERO);
    hero.set_position(0, 0);
    // Generated at twice the size, see `assets/icons/scenes`.
    if let Some(picture) = ui::Icon::from_bytes(include_bytes!("new_devices.png")) {
        picture.apply_to(&hero);
    }
    hero.set_scale_mode(ui::SCALE_STRETCH);
    page.add(&hero);
    let text = |y: u32, h: u32, size: u32, color: u32| {
        let label = ui::Label::new("");
        label.set_position(24, y as i32);
        label.set_size(W - 48, h);
        label.set_font_size(size);
        label.set_text_align(ui::TEXT_ALIGN_CENTER);
        label.set_text_color(color);
        page.add(&label);
        label
    };
    let title = text(HERO + 20, 34, 24, tc.text);
    title.set_font(1);
    let note = text(HERO + 58, 22, 14, tc.text_secondary);
    let scroll = ui::ScrollView::new();
    scroll.set_position(0, (HERO + 90) as i32);
    scroll.set_size(W, body);
    page.add(&scroll);
    let panel = ui::View::new();
    panel.set_dock(ui::DOCK_TOP);
    panel.set_auto_size(true);
    scroll.add(&panel);
    let list = layout::build_auto_card(&panel);
    View { win: None, title, note, list, button: None }
}
