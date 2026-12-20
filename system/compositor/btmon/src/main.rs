#![no_std]
#![no_main]

//! Explicit Classic discovery and session-only controller pairing.

anyos_std::entry!(main);

#[path = "../../shared/src/tray.rs"]
mod tray;
use tray::Popup;

mod panel;
use anyos_std::{
    process,
    sys::{self, BluetoothDevice, BluetoothPairing, BluetoothStatus as State},
    Vec,
};
use libcompositor_client::{
    TrayClient, EVT_FOCUS_LOST, EVT_KEY_DOWN, EVT_MOUSE_DOWN, EVT_MOUSE_MOVE, EVT_MOUSE_SCROLL,
    EVT_MOUSE_UP, EVT_STATUS_ICON_CLICK, EVT_WINDOW_CLOSE,
};

const ICON: u32 = 0x4254;
const WIDTH: u32 = 320;
const HEIGHT: u32 = 240;
// Borderless, fixed size, above normal windows, shadow, no title drag,
// click-through outside the rounded panel.
const FLAGS: u32 = 0x01 | 0x02 | 0x04 | 0x40 | 0x100 | 0x800;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Pair([u8; 6]),
    Answer(BluetoothPairing, bool),
    Search,
    Stop,
    Previous,
    Next,
}

struct Monitor {
    pairing: Option<BluetoothPairing>,
    status: Option<State>,
    light: bool,
    first: usize,
    total: usize,
    devices: Vec<BluetoothDevice>,
    searched: bool,
    error: bool,
    hover: Option<Action>,
    pressed: Option<Action>,
}

impl Monitor {
    fn new() -> Self {
        Self {
            pairing: BluetoothPairing::current(),
            status: sys::bluetooth_status(),
            light: anyos_std::ui::window::get_theme() != 0,
            first: 0,
            total: 0,
            devices: Vec::new(),
            searched: false,
            error: false,
            hover: None,
            pressed: None,
        }
    }

    fn available(&self) -> bool {
        matches!(
            self.status,
            Some(
                State::Ready
                    | State::Inquiring
                    | State::StartingInquiry
                    | State::Cancelling
                    | State::InquiryFailed
            )
        )
    }

    fn action(&self) -> Option<Action> {
        if self.pairing.is_some() {
            return None;
        }
        match self.status {
            Some(State::Ready | State::InquiryFailed) => Some(Action::Search),
            Some(State::Inquiring) => Some(Action::Stop),
            _ => None,
        }
    }

    fn hit(&self, x: u32, y: u32) -> Option<Action> {
        if let Some(p) = self.pairing {
            return match (x, y) {
                (16..150, 184..218) if p.phase() != 8 => Some(Action::Answer(p, false)),
                (166..304, 184..218) if matches!(p.phase(), 2 | 3 | 10) => Some(Action::Answer(p, true)),
                _ => None,
            };
        }
        if self.status == Some(State::Ready) && (16..304).contains(&x) && (90..226).contains(&y) {
            return self
                .devices
                .get(((y - 90) / 34) as usize)
                .map(|d| Action::Pair(d.address));
        }
        if (218..304).contains(&x) && (18..48).contains(&y) {
            return self.action();
        }
        if (60..90).contains(&y) {
            if self.first > 0 && (248..276).contains(&x) {
                return Some(Action::Previous);
            }
            if self.first + 4 < self.total && (276..304).contains(&x) {
                return Some(Action::Next);
            }
        }
        None
    }

    fn rows(&mut self) -> bool {
        if !self.available() {
            self.first = 0;
            self.total = 0;
            self.devices.clear();
            self.searched = false;
            self.error = false;
            return false;
        }
        let Some((total, devices)) = sys::bluetooth_devices(self.first) else {
            let changed = !self.error;
            self.error = true;
            return changed;
        };
        if self.first > 0 && self.first >= total {
            self.first = 0;
            return self.rows();
        }
        if self.total == total && self.devices == devices {
            return false;
        }
        self.total = total;
        self.devices = devices;
        true
    }

    fn activate(&mut self, action: Action) {
        match action {
            Action::Pair(addr) => self.error = !BluetoothPairing::begin(addr),
            Action::Answer(p, yes) => self.error = !p.answer(yes),
            Action::Search | Action::Stop => {
                self.error = !sys::bluetooth_inquiry(action == Action::Stop);
                if !self.error {
                    self.searched = true;
                    self.first = 0;
                }
            }
            Action::Previous => self.first = self.first.saturating_sub(4),
            Action::Next if self.first + 4 < self.total => self.first += 4,
            _ => {}
        }
        self.rows();
    }
}

fn main() {
    if !libfont_client::init() {
        return;
    }
    let Some(client) = TrayClient::init() else {
        return;
    };
    let reply = anyos_std::ui::window::tray_reply_channel();
    let mut model = Monitor::new();
    client.set_icon(ICON, &panel::icon(&model));
    let mut popup: Option<Popup> = None;
    let mut last_update = 0;
    loop {
        let mut dirty = false;
        while let Some(event) = client.poll_event() {
            if event.event_type == EVT_STATUS_ICON_CLICK && event.arg1 == ICON {
                if let Some(win) = popup.take() {
                    client.destroy_window(&win);
                } else {
                    model.pressed = None;
                    model.hover = None;
                    model.first = 0;
                    popup = Popup::open(&client, WIDTH, HEIGHT, FLAGS);
                    dirty = true;
                }
                continue;
            }
            let Some(win) = popup.as_ref().filter(|w| w.id == event.window_id) else {
                continue;
            };
            let hit = model.hit(
                win.logical(event.arg1) as u32,
                win.logical(event.arg2) as u32,
            );
            match event.event_type {
                EVT_MOUSE_MOVE if model.hover != hit => model.hover = hit,
                EVT_MOUSE_DOWN => model.pressed = hit,
                EVT_MOUSE_UP => {
                    if let Some(action) = model.pressed.take().filter(|a| Some(*a) == hit) {
                        model.activate(action);
                    }
                }
                EVT_MOUSE_SCROLL if model.total > 4 => {
                    model.activate(if (event.arg1 as i32) > 0 {
                        Action::Previous
                    } else {
                        Action::Next
                    });
                }
                EVT_KEY_DOWN if event.arg1 == 0x100 => {
                    if let Some(action) = model.action() {
                        model.activate(action);
                    }
                }
                EVT_WINDOW_CLOSE | EVT_FOCUS_LOST => {
                    if let Some(win) = popup.take() {
                        client.destroy_window(&win);
                    }
                }
                EVT_KEY_DOWN if event.arg1 == 0x103 => {
                    if let Some(win) = popup.take() {
                        client.destroy_window(&win);
                    }
                }
                _ => continue,
            }
            dirty = true;
        }

        let now = sys::uptime_ms();
        let poll_ms = if popup.is_some() { 250 } else { 1000 };
        if dirty || now.wrapping_sub(last_update) >= poll_ms {
            last_update = now;
            let pairing = BluetoothPairing::current();
            if model.pairing != pairing {
                model.pressed = None;
                model.hover = None;
                model.error =
                    pairing.is_none() && model.pairing.is_some_and(|p| matches!(p.phase(), 1..=5));
                model.pairing = pairing;
                dirty = true;
            }
            let status = sys::bluetooth_status();
            let light = anyos_std::ui::window::get_theme() != 0;
            if model.status != status || model.light != light {
                model.status = status;
                model.light = light;
                model.error = false;
                client.set_icon(ICON, &panel::icon(&model));
                dirty = true;
            }
            if popup.is_some() || !model.available() {
                dirty |= model.rows();
            }
        }
        if let Some(win) = popup.as_ref().filter(|_| dirty) {
            panel::draw(win, &model);
            client.present(win);
        }
        let timeout = if popup.is_some() { 250 } else { 1000 };
        if reply != 0 {
            anyos_std::ipc::evt_chan_wait(reply, client.subscription_id(), timeout);
        } else {
            process::sleep(80);
        }
    }
}
