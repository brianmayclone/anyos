//! Shown after login when devices have no driver: a card on the bare
//! background that finds and installs drivers by itself. The desktop appears
//! when it closes.
use super::{
    message,
    protocol::Driver,
    queue::{self, queue, Item, Kind, State},
    row, state_label,
};
use crate::layout;
use alloc::{format, string::String, vec::Vec};
use anyos_std::{fs, i18n::t, net, process, sys};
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
    win: ui::Window,
    title: ui::Label,
    note: ui::Label,
    list: ui::Card,
    button: ui::Button,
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
    let mut all = sys::driver_targets();
    all.retain(|t| t.missing);
    all
}

pub fn run() {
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
            }));
            item.state = State::Looking;
            item
        })
        .collect();
    if process::getuid() != 0 || devices.is_empty() {
        return;
    }
    let since = sys::uptime_ms();
    let view = Some(open((devices.len() as u32).min(ROWS)));
    unsafe {
        SETUP = Some(Setup { stage: Stage::Connecting, since, online: None, devices, view, dismissed: false })
    };
    queue::open(changed);
    render();
    ui::set_timer_raw(200, connect, 0);
    // Ends with the window.
    ui::run();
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
    if queue().is_some_and(|q| q.error.as_deref() != Some("network")) {
        remember();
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
        ui::kill_timer(timer);
        close();
    }
}
fn begin(s: &mut Setup) {
    s.stage = Stage::Searching;
    if let Some(q) = queue() {
        q.check(false);
    }
}
/// Do not search for these devices at every login. System Update still does.
/// The compositor reads it.
fn remember() {
    let mut text = String::new();
    for t in missing() {
        let version = env!("ANYOS_VERSION");
        text.push_str(&format!("{version} {:04X}:{:04X}\n", t.id[0], t.id[1]));
    }
    let _ = fs::write_bytes("/System/Drivers/nt.searched", text.as_bytes());
}
/// Go on to the desktop. What runs already goes on without the card.
fn close() {
    if let Some(v) = setup().and_then(|s| s.view.take()) {
        v.win.destroy();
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
    for item in &mut s.devices {
        match found(item) {
            Some(i) => {
                item.state = i.state;
                item.name = i.name.clone();
            }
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
        // The ring is at the right edge, a quiet word for it to its left.
        let working = matches!(item.state, State::Looking | State::Searching | State::Installing);
        if working {
            let ring = ui::Spinner::new();
            ring.set_dock(ui::DOCK_RIGHT);
            ring.set_size(20, 20);
            ring.set_margin(8, 18, 0, 18);
            ring.set_progress(None);
            row.add(&ring);
        }
        let state = state_label(item.state);
        if working {
            state.set_text_color(layout::text_dim());
        }
        row.add(&state);
        row.add(&texts);
    }
    let has = |state| s.devices.iter().any(|i| i.state == state);
    let working = s.stage != Stage::Installing || q.busy();
    let (title, note) = match s.stage {
        Stage::Connecting => ("Setting up your devices", "Connecting to the network…"),
        Stage::Searching => ("Setting up your devices", "Searching for drivers for your devices…"),
        _ if q.busy() => ("Setting up your devices", "anyOS found drivers and is installing them."),
        _ if has(State::Restart) => ("Almost done", "Restart your computer to finish the update."),
        _ if has(State::Done) => ("Your devices are ready", "You can use them right away."),
        _ if has(State::Reverted) => {
            ("The driver did not start", "anyOS undid the change. Your system is unchanged.")
        }
        _ => match q.error.as_deref() {
            Some(code) => ("Drivers could not be loaded", message(code)),
            None => (
                "No suitable driver found",
                "You can search again in Settings under System updates.",
            ),
        },
    };
    v.title.set_text(t(title));
    v.note.set_text(t(note));
    v.button.set_text(t(if working { "Continue in background" } else { "Done" }));
}

fn open(rows: u32) -> View {
    let body = rows * ROW + 24;
    let height = HERO + 96 + body + 66;
    let tc = ui::theme::colors();
    let flags = ui::WIN_FLAG_BORDERLESS
        | ui::WIN_FLAG_NOT_RESIZABLE
        | ui::WIN_FLAG_SKIP_TASKBAR
        | ui::WIN_FLAG_SHADOW;
    let win = ui::Window::new_with_flags(t("New devices"), -1, -1, W, height, flags);
    let hero = ui::ImageView::new(W, HERO);
    hero.set_position(0, 0);
    // Generated at twice the size, see `assets/icons/scenes`.
    if let Some(picture) = ui::Icon::from_bytes(include_bytes!("new_devices.png")) {
        picture.apply_to(&hero);
    }
    hero.set_scale_mode(ui::SCALE_STRETCH);
    win.add(&hero);
    let text = |y: u32, h: u32, size: u32, color: u32| {
        let label = ui::Label::new("");
        label.set_position(24, y as i32);
        label.set_size(W - 48, h);
        label.set_font_size(size);
        label.set_text_align(ui::TEXT_ALIGN_CENTER);
        label.set_text_color(color);
        win.add(&label);
        label
    };
    let title = text(HERO + 20, 34, 24, tc.text);
    title.set_font(1);
    let note = text(HERO + 58, 22, 14, tc.text_secondary);
    let scroll = ui::ScrollView::new();
    scroll.set_position(0, (HERO + 90) as i32);
    scroll.set_size(W, body);
    win.add(&scroll);
    let panel = ui::View::new();
    panel.set_dock(ui::DOCK_TOP);
    panel.set_auto_size(true);
    scroll.add(&panel);
    let list = layout::build_auto_card(&panel);
    let button = ui::Button::new("");
    button.set_position((W as i32 - 220) / 2, height as i32 - 52);
    button.set_size(220, 34);
    button.set_color(tc.accent);
    button.on_click(|_| dismiss());
    win.add(&button);
    win.on_close(|_| dismiss());
    View { win, title, note, list, button }
}
