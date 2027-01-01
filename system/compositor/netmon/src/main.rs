#![no_std]
#![no_main]

anyos_std::entry!(main);

use libpixel::marks;
use libtraypanel as tray;
use tray::Popup;

use anyos_std::{format, ipc, net, process, sys, ui::window, String, Vec};
use libcompositor_client::{
    TrayClient, EVT_FOCUS_LOST, EVT_KEY_DOWN, EVT_MOUSE_DOWN, EVT_MOUSE_MOVE, EVT_MOUSE_SCROLL,
    EVT_STATUS_ICON_CLICK, EVT_WINDOW_CLOSE,
};

mod locked;
mod panel;
mod status;
use libwifipanel::{self as wireless, View, Wireless};

const ICON_ID: u32 = 1;
const WIDTH: u32 = 320;
const ROWS: usize = 5;
const Y_LIST: i32 = 190;
const ROW_H: i32 = 38;
const HEIGHT: u32 = 412;
const COMPACT: u32 = 238;

use net::Adapter;

/// Most wired adapters in the list
const LANS: usize = 3;
/// Height of one of them with the gap below
const LAN_H: i32 = 72;

/// Wired adapters, and whether the radio is the way to the Internet
fn read_lans() -> (Vec<Adapter>, bool) {
    let mut all = net::adapters();
    let via_wifi = all.iter().any(|a| a.wifi && a.preferred && a.link);
    all.retain(|a| !a.wifi);
    all.truncate(LANS);
    (all, via_wifi)
}
fn up(a: &Adapter) -> bool {
    a.enabled && a.link
}

fn ip(a: [u8; 4]) -> String {
    format!("{}.{}.{}.{}", a[0], a[1], a[2], a[3])
}
fn mac(a: [u8; 6]) -> String {
    format!(
        "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
        a[0], a[1], a[2], a[3], a[4], a[5]
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    None,
    Lan(usize),
    Sonar,
    Gear,
    LanToggle(usize),
    WifiToggle,
    /// The card without a driver, in Device Manager
    Driver,
    Refresh,
    Select(usize),
    Back,
    Renew,
    Remember,
    Forget,
    Join,
    Next,
    Prev,
}

struct Menu {
    lans: Vec<Adapter>,
    via_wifi: bool,
    wifi: Wireless<ROWS>,
    /// Adapter whose addresses are shown
    details: Option<usize>,
    light: bool,
    hover: Action,
    dhcp: Option<u32>,
    renewal: &'static str,
    /// Last key in the password field, the text cursor blinks from then on
    typed: u32,
    caret: bool,
}

/// Rhythm of the text cursor, as in libanyui
const BLINK_MS: u32 = 530;

impl Menu {
    /// Room that further wired adapters take in the list
    fn extra(&self) -> i32 {
        (self.lans.len().max(1) as i32 - 1) * LAN_H
    }
    fn detail(&self) -> Option<&Adapter> {
        self.lans.get(self.details?)
    }
    fn height(&self) -> u32 {
        if self.detail().is_some() {
            return COMPACT;
        }
        let extra = match self.wifi.view {
            View::List => self.extra() as u32,
            _ => 0,
        };
        extra + self.content()
    }
    fn content(&self) -> u32 {
        if !self.wifi.available {
            return COMPACT;
        }
        if !self.wifi.enabled {
            return 206;
        }
        match &self.wifi.view {
            View::List => HEIGHT,
            View::Details(ap) if self.wifi.known(ap) => 332,
            _ => 286,
        }
    }

    fn home(&mut self) {
        self.wifi.cancel();
        self.details = None;
        self.hover = Action::None;
    }

    fn hit(&self, x: i32, y: i32) -> Action {
        use Action::*;
        let w = &self.wifi;
        if !(12..308).contains(&x) {
            return None;
        }
        if let Some(lan) = self.detail() {
            return match y {
                10..=40 if x < 85 => Back,
                190..=224 if up(lan) && self.dhcp.is_none() => Renew,
                _ => Action::None,
            };
        }
        if !matches!(w.view, View::List) {
            return match y {
                10..=42 if x < 85 => Back,
                171..=207 if matches!(w.view, View::Prompt { .. }) => Remember,
                235..=271 if x < 135 => Back,
                235..=271 if x >= 144 => Join,
                281..=315 if matches!(&w.view,View::Details(ap) if w.known(ap)) => Forget,
                _ => None,
            };
        }
        if y >= 46 && y < 46 + LAN_H * self.lans.len() as i32 {
            let (row, inside) = (((y - 46) / LAN_H) as usize, (y - 46) % LAN_H <= 64);
            return match inside {
                true if x >= 246 => LanToggle(row),
                true => Lan(row),
                false => None,
            };
        }
        let y = if y > 110 { y - self.extra() } else { y };
        match y {
            10..=38 if (132..=160).contains(&x) => Sonar,
            10..=38 if (162..=190).contains(&x) => Gear,
            119..=157 if w.available && x > 246 => WifiToggle,
            159..=220 if !w.available && w.offer.is_some() => Driver,
            _ if !w.enabled || !w.available => None,
            158..=187 if x >= 220 && w.status.state == net::WifiState::Disconnected => Refresh,
            380..=407 if w.offset > 0 && x >= 234 && x < 270 => Prev,
            380..=407 if w.offset + ROWS < w.networks.len() && x >= 270 => Next,
            _ if (Y_LIST..Y_LIST + ROWS as i32 * ROW_H).contains(&y) && !w.busy() => {
                let i = w.offset + ((y - Y_LIST) / ROW_H) as usize;
                if i < w.networks.len() {
                    Select(i)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    fn activate(&mut self, a: Action, now: u32) {
        use Action::*;
        match a {
            None => return,
            Lan(row) => {
                self.details = Some(row);
                self.renewal = "";
            }
            LanToggle(row) => {
                if let Some(a) = self.lans.get(row) {
                    net::set_adapter_enabled(a.mac, !a.enabled);
                }
                (self.lans, self.via_wifi) = read_lans();
                self.renewal = "";
            }
            WifiToggle => self.wifi.toggle(now),
            Driver => {
                if let Some(([bus, slot, function], _)) = self.wifi.offer {
                    process::launch_app(
                        "/Applications/Device Manager.app",
                        &format!("devicemanager --device pci-{bus:02x}:{slot:02x}.{function}"),
                    );
                }
            }
            Refresh => self.wifi.scan(now),
            Select(index) => self.wifi.select(index),
            Back => self.home(),
            Gear => {
                process::launch_app("/Applications/Settings.app", "settings --network");
            }
            Sonar => {
                process::launch_app("/Applications/anysonar.app", "");
            }
            Renew => {
                let child = process::spawn("/System/bin/dhcp", &format!("dhcp {}", self.detail().map_or("", |a| &a.name)));
                if child > 0 && child < u32::MAX {
                    self.dhcp = Some(child);
                    self.renewal = "Renewing…";
                } else {
                    self.renewal = "Unable to start DHCP";
                }
            }
            Remember => {
                if let View::Prompt { remember, .. } = &mut self.wifi.view {
                    *remember = !*remember;
                }
            }
            Forget => {
                if let View::Details(ap) = &self.wifi.view {
                    self.wifi.forget(&ap.clone());
                }
            }
            Join => self.wifi.submit(now),
            Next | Prev => {
                let max = self.wifi.networks.len().saturating_sub(ROWS);
                self.wifi.offset = if a == Next {
                    (self.wifi.offset + ROWS).min(max)
                } else {
                    self.wifi.offset.saturating_sub(ROWS)
                };
            }
        }
        self.hover = Action::None;
    }

    fn key(&mut self, key: u32, ch: u32, now: u32) -> bool {
        if key == 0x103 || ch == 27 {
            if self.details.is_some() || !matches!(self.wifi.view, View::List) {
                self.home();
            } else {
                return true;
            }
        } else if let View::Prompt { key: password, .. } = &mut self.wifi.view {
            self.wifi.message = "";
            if key == 0x101 || ch == 8 {
                password.backspace();
            } else if key == 0x100 || ch == 13 {
                self.wifi.submit(now);
            } else if let Some(ch) = char::from_u32(ch) {
                password.push(ch);
            }
        }
        false
    }

    fn refresh(&mut self, client: &TrayClient, open: bool, now: u32) -> bool {
        let (lans, via_wifi) = read_lans();
        let light = window::get_theme() == 1;
        let mut dirty = self.wifi.poll(now, open);
        for lan in &lans {
            let before = self.lans.iter().find(|a| a.mac == lan.mac);
            if before.is_some_and(|a| up(a) != up(lan)) {
                if up(lan) {
                    client.show_notification(anyos_std::i18n::t("Ethernet connected"), &ip(lan.ip), None, 2600);
                } else {
                    client.show_notification(
                        anyos_std::i18n::t("Ethernet disconnected"),
                        anyos_std::i18n::t("Link is down"),
                        None,
                        2600,
                    );
                }
            }
        }
        if let Some(tid) = self.dhcp {
            let code = process::try_waitpid(tid);
            if code != process::STILL_RUNNING {
                self.dhcp = None;
                self.renewal = if code == 0 {
                    "Lease updated"
                } else {
                    "No lease received"
                };
                dirty = true;
            }
        }
        dirty |= self.lans != lans || self.via_wifi != via_wifi || self.light != light;
        self.light = light;
        self.lans = lans;
        self.via_wifi = via_wifi;
        dirty
    }
}

fn open(client: &TrayClient, menu: &Menu) -> Option<Popup> {
    Popup::open(client, WIDTH, menu.height())
}

fn main() {
    process::sleep(500);
    if !libfont_client::init() {
        return;
    }
    anyos_std::i18n::init();
    let Some(client) = TrayClient::init() else {
        return;
    };
    let (lans, via_wifi) = read_lans();
    let mut menu = Menu {
        lans,
        via_wifi,
        wifi: Wireless::new(),
        details: None,
        light: window::get_theme() == 1,
        hover: Action::None,
        dhcp: None,
        renewal: "",
        typed: 0,
        caret: true,
    };
    let mut popup: Option<Popup> = None;
    let reply = window::tray_reply_channel();
    let trigger = ipc::evt_chan_create("netmon.show");
    let listener = ipc::evt_chan_subscribe(trigger, 0);
    let mut last = sys::uptime_ms();
    let mut old_icon = None;
    menu.wifi.scan(last);
    let mut notice = locked::Notice::new(last);
    let language = anyos_std::i18n::Changes::subscribe();
    loop {
        language.apply();
        let now = sys::uptime_ms();
        notice.poll(now);
        let mut dirty = false;
        let mut close = false;
        let mut show = ipc::evt_chan_poll(trigger, listener, &mut [0; 5]);
        while let Some(event) = client.poll_event() {
            if event.event_type == EVT_STATUS_ICON_CLICK && event.arg1 == ICON_ID {
                if popup.is_some() {
                    close = true;
                } else {
                    show = true;
                }
                continue;
            }
            let Some(win) = popup.as_ref().filter(|w| !close && w.id == event.window_id) else {
                continue;
            };
            let hit = menu.hit(win.logical(event.arg1), win.logical(event.arg2));
            match event.event_type {
                EVT_MOUSE_MOVE => {
                    dirty |= hit != menu.hover;
                    menu.hover = hit;
                }
                EVT_MOUSE_DOWN => {
                    menu.typed = now;
                    menu.activate(hit, now);
                    dirty = true;
                }
                EVT_KEY_DOWN => {
                    menu.typed = now;
                    close = menu.key(event.arg1, event.arg2, now);
                    dirty = true;
                }
                EVT_MOUSE_SCROLL if menu.details.is_none() && matches!(menu.wifi.view, View::List) => {
                    let w = &mut menu.wifi;
                    w.offset = if event.arg1 as i32 > 0 {
                        w.offset.saturating_sub(1)
                    } else {
                        (w.offset + 1).min(w.networks.len().saturating_sub(ROWS))
                    };
                    dirty = true;
                }
                EVT_FOCUS_LOST | EVT_WINDOW_CLOSE => close = true,
                _ => {}
            }
        }
        if close {
            menu.home();
            if let Some(win) = popup.take() {
                client.destroy_window(&win);
            }
        }
        let interval = if menu.wifi.busy()
            || menu.wifi.status.state == net::WifiState::Scanning
            || menu.dhcp.is_some()
        {
            125
        } else if popup.is_some() {
            800
        } else {
            2000
        };
        if show || now.wrapping_sub(last) >= interval {
            last = now;
            dirty |= menu.refresh(&client, show || popup.is_some(), now);
        }
        if popup
            .as_ref()
            .is_some_and(|win| win.height != menu.height())
        {
            client.destroy_window(&popup.take().unwrap());
            show = true;
        }
        if show && popup.is_none() {
            if menu.wifi.networks.is_empty()
                && menu.details.is_none()
                && matches!(menu.wifi.view, View::List)
            {
                menu.wifi.scan(now);
            }
            menu.wifi.reorder();
            popup = open(&client, &menu);
            dirty = true;
        }
        dirty |= popup.as_mut().is_some_and(|win| win.rescale(&client));
        let typing = popup.is_some() && matches!(menu.wifi.view, View::Prompt { .. });
        let caret = !typing || now.wrapping_sub(menu.typed) / BLINK_MS % 2 == 0;
        dirty |= caret != menu.caret;
        menu.caret = caret;
        if dirty {
            if let Some(win) = &popup {
                panel::draw(win, &menu);
                client.present(win);
            }
        }
        // A scan or disconnect can update the cached status in an event
        // handler before poll() sees it. Compare the actual link every turn.
        let icon = panel::icon_state(&menu);
        if old_icon != Some(icon) {
            let mut pixels = [0; 48 * 48];
            tray::Surface::icon(&mut pixels)
                .shape(8, 8, 8, icon.1 | 0xff00_0000, |x, y| status::inside(icon.0, x, y));
            if client.try_set_icon(ICON_ID, &pixels) {
                old_icon = Some(icon);
            }
        }
        // Tray input wakes this process immediately. The timeout services
        // device changes, deferred jobs and the legacy wifimon launcher.
        if reply != 0 && reply != u32::MAX {
            let blink = if typing { BLINK_MS - now.wrapping_sub(menu.typed) % BLINK_MS } else { 400 };
            ipc::evt_chan_wait(reply, client.subscription_id(), interval.min(400).min(blink));
        } else {
            process::sleep(50);
        }
    }
}
