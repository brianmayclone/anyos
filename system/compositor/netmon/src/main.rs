#![no_std]
#![no_main]

anyos_std::entry!(main);

#[path = "../../shared/src/tray.rs"]
mod tray;
use tray::Popup;

use anyos_std::{format, ipc, net, process, sys, ui::window, String};
use libcompositor_client::{
    TrayClient, EVT_FOCUS_LOST, EVT_KEY_DOWN, EVT_MOUSE_DOWN, EVT_MOUSE_MOVE, EVT_MOUSE_SCROLL,
    EVT_STATUS_ICON_CLICK, EVT_WINDOW_CLOSE,
};

mod panel;
mod status;
mod wireless;
use wireless::{View, Wireless};

#[cfg(not(netmon_test_radio))]
use anyos_std::net as radio;
#[cfg(netmon_test_radio)]
#[path = "../../../../tests/wifi/panel_radio.rs"]
mod radio;

const ICON_ID: u32 = 1;
const WIDTH: u32 = 320;
const ROWS: usize = 5;
const Y_LIST: i32 = 190;
const ROW_H: i32 = 38;
const HEIGHT: u32 = 412;
const COMPACT: u32 = 238;
const FLAGS: u32 = 0x947;

#[derive(PartialEq)]
struct NetInfo {
    ip: [u8; 4],
    mask: [u8; 4],
    gw: [u8; 4],
    dns: [u8; 4],
    mac: [u8; 6],
    link_up: bool,
    via_wifi: bool,
    nic_enabled: bool,
    nic_available: bool,
}

fn read_net_info() -> NetInfo {
    let mut buf = [0u8; 24];
    anyos_std::net::get_config(&mut buf);
    // Config describes the selected interface. Never present the radio's
    // address or its enable switch as an Ethernet adapter.
    let via_wifi = buf[23] != 0;
    let nic_available = !via_wifi && net::is_nic_available();
    let nic_enabled = nic_available && net::is_nic_enabled();
    NetInfo {
        ip: [buf[0], buf[1], buf[2], buf[3]],
        mask: [buf[4], buf[5], buf[6], buf[7]],
        gw: [buf[8], buf[9], buf[10], buf[11]],
        dns: [buf[12], buf[13], buf[14], buf[15]],
        mac: [buf[16], buf[17], buf[18], buf[19], buf[20], buf[21]],
        link_up: buf[22] != 0,
        via_wifi,
        nic_enabled,
        nic_available,
    }
}

impl NetInfo {
    fn up(&self) -> bool {
        self.nic_available && self.nic_enabled && self.link_up
    }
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
    Lan,
    Sonar,
    Gear,
    LanToggle,
    WifiToggle,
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
    lan: NetInfo,
    wifi: Wireless,
    details: bool,
    light: bool,
    hover: Action,
    dhcp: Option<u32>,
    renewal: &'static str,
}

impl Menu {
    fn height(&self) -> u32 {
        if self.details || !self.wifi.available {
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
        self.details = false;
        self.hover = Action::None;
    }

    fn hit(&self, x: i32, y: i32) -> Action {
        use Action::*;
        let w = &self.wifi;
        if !(12..308).contains(&x) {
            return None;
        }
        if self.details {
            return match y {
                10..=40 if x < 85 => Back,
                190..=224 if self.lan.up() && self.dhcp.is_none() => Renew,
                _ => None,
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
        match y {
            10..=38 if (132..=160).contains(&x) => Sonar,
            10..=38 if (162..=190).contains(&x) => Gear,
            46..=110 if self.lan.nic_available && x >= 246 => LanToggle,
            46..=110 if self.lan.nic_available => Lan,
            119..=157 if w.available && x > 246 => WifiToggle,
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
            Lan => self.details = true,
            LanToggle => {
                if self.lan.nic_enabled {
                    net::disable_nic();
                } else {
                    net::enable_nic();
                }
                self.lan = read_net_info();
                self.renewal = "";
            }
            WifiToggle => self.wifi.toggle(now),
            Refresh => self.wifi.scan(now),
            Select(index) => self.wifi.select(index),
            Back => self.home(),
            Gear => {
                process::launch_app_quiet_args("/Applications/Settings.app", "settings --network");
            }
            Sonar => {
                process::launch_app_quiet("/Applications/anysonar.app");
            }
            Renew => {
                let child = process::spawn("/System/bin/dhcp", "");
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
            if self.details || !matches!(self.wifi.view, View::List) {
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
        let lan = read_net_info();
        let light = window::get_theme() == 1;
        let mut dirty = self.wifi.poll(now, open);
        if !lan.via_wifi && !self.lan.via_wifi && lan.up() != self.lan.up() {
            if lan.up() {
                client.show_notification("Ethernet connected", &ip(lan.ip), None, 2600);
            } else {
                client.show_notification("Ethernet disconnected", "Link is down", None, 2600);
            }
        }
        if let Some(tid) = self.dhcp {
            let code = process::try_waitpid(tid);
            if code != process::STILL_RUNNING {
                self.dhcp = None;
                self.renewal = if code == 0 && lan.ip != [0; 4] {
                    "Lease updated"
                } else {
                    "No lease received"
                };
                dirty = true;
            }
        }
        dirty |= self.lan != lan || self.light != light;
        self.light = light;
        self.lan = lan;
        dirty
    }
}

fn open(client: &TrayClient, menu: &Menu) -> Option<Popup> {
    Popup::open(client, WIDTH, menu.height(), FLAGS)
}

fn main() {
    process::sleep(500);
    if !libfont_client::init() {
        return;
    }
    let Some(client) = TrayClient::init() else {
        return;
    };
    let mut menu = Menu {
        lan: read_net_info(),
        wifi: Wireless::new(),
        details: false,
        light: window::get_theme() == 1,
        hover: Action::None,
        dhcp: None,
        renewal: "",
    };
    let mut popup: Option<Popup> = None;
    let reply = window::tray_reply_channel();
    let trigger = ipc::evt_chan_create("netmon.show");
    let listener = ipc::evt_chan_subscribe(trigger, 0);
    let mut last = sys::uptime_ms();
    let mut old_icon = None;
    menu.wifi.scan(last);
    loop {
        let now = sys::uptime_ms();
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
                    menu.activate(hit, now);
                    dirty = true;
                }
                EVT_KEY_DOWN => {
                    close = menu.key(event.arg1, event.arg2, now);
                    dirty = true;
                }
                EVT_MOUSE_SCROLL if !menu.details && matches!(menu.wifi.view, View::List) => {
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
                && !menu.details
                && matches!(menu.wifi.view, View::List)
            {
                menu.wifi.scan(now);
            }
            popup = open(&client, &menu);
            dirty = true;
        }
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
            let pixels = status::render(icon.0, icon.1);
            if client.try_set_icon(ICON_ID, &pixels) {
                old_icon = Some(icon);
            }
        }
        // Tray input wakes this process immediately. The timeout services
        // device changes, deferred jobs and the legacy wifimon launcher.
        if reply != 0 && reply != u32::MAX {
            ipc::evt_chan_wait(reply, client.subscription_id(), interval.min(400));
        } else {
            process::sleep(50);
        }
    }
}
