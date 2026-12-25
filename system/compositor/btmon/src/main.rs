#![no_std]
#![no_main]

//! Explicit Classic discovery and encrypted per-user pairing.

anyos_std::entry!(main);

#[path = "../../shared/src/marks.rs"]
#[allow(dead_code)]
mod marks;
#[path = "../../shared/src/tray.rs"]
mod tray;
use tray::Popup;

mod bonds;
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
const HEIGHT: u32 = 280;
// Borderless, fixed size, above normal windows, shadow, no title drag,
// click-through outside the rounded panel.
const FLAGS: u32 = 0x01 | 0x02 | 0x04 | 0x40 | 0x100 | 0x800;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Pair([u8; 6]),
    Switch(bool),
    Answer(BluetoothPairing, bool),
    Search,
    Stop,
    Previous,
    Next,
    Settings,
}

struct Monitor {
    pairing: Option<BluetoothPairing>,
    bonds: bonds::List,
    selected: Option<BluetoothDevice>,
    switch_to: Option<BluetoothDevice>,
    candidate: Option<BluetoothDevice>,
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
            bonds: bonds::List::new(sys::uptime_ms()),
            selected: None,
            switch_to: None,
            candidate: None,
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

    fn prompt(&self) -> Option<BluetoothPairing> {
        self.pairing.filter(|p| !matches!(p.phase(), 6 | 9 | 11))
    }
    fn known(&self) -> usize {
        self.devices
            .iter()
            .take_while(|d| {
                self.bonds.get(d.address).is_some()
                    || self.pairing.is_some_and(|p| p.address() == d.address)
            })
            .count()
    }
    fn split(&self) -> Option<usize> {
        let known = self.known();
        (known > 0 && known < self.devices.len()).then_some(known)
    }
    fn row_y(&self, i: usize) -> u32 {
        90 + 34 * i as u32
            + if self.split().is_some_and(|n| i >= n) {
                30
            } else {
                0
            }
    }
    fn height(&self) -> u32 {
        if self.candidate.is_some() {
            return HEIGHT;
        }
        if self.prompt().is_some() || self.devices.is_empty() || self.status != Some(State::Ready) {
            return HEIGHT
                + if self.split().is_some() && self.prompt().is_none() {
                    30
                } else {
                    0
                };
        }
        self.row_y(self.devices.len()) + 54
    }
    fn hit(&self, x: u32, y: u32) -> Option<Action> {
        if (12..308).contains(&x) && (self.height() - 44..self.height() - 8).contains(&y) {
            return Some(Action::Settings);
        }
        if self.candidate.is_some() {
            return match (x, y) {
                (16..150, 184..218) => Some(Action::Switch(false)),
                (166..304, 184..218) => Some(Action::Switch(true)),
                _ => None,
            };
        }
        if let Some(p) = self.prompt() {
            return match (x, y) {
                (16..150, 184..218) if matches!(p.phase(), 2 | 3 | 10) => {
                    Some(Action::Answer(p, false))
                }
                (93..227, 184..218) if !matches!(p.phase(), 2 | 3 | 8 | 10) => {
                    Some(Action::Answer(p, false))
                }
                (166..304, 184..218) if matches!(p.phase(), 2 | 3 | 10) => {
                    Some(Action::Answer(p, true))
                }
                _ => None,
            };
        }
        if self.status == Some(State::Ready) && (16..304).contains(&x) {
            for (i, d) in self.devices.iter().enumerate() {
                if y.wrapping_sub(self.row_y(i)) < 34 {
                    return Some(Action::Pair(d.address));
                }
            }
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
        let Some((found, devices)) = sys::bluetooth_devices(0) else {
            let changed = !self.error;
            self.error = true;
            return changed;
        };
        let mut all = self.bonds.devices();
        for d in devices.into_iter().chain(
            (4..found)
                .step_by(4)
                .filter_map(sys::bluetooth_devices)
                .flat_map(|(_, page)| page),
        ) {
            if self.bonds.get(d.address).is_none() {
                all.push(d)
            }
        }
        if let Some(active) = self.pairing {
            if let Some(i) = all.iter().position(|d| d.address == active.address()) {
                all[..=i].rotate_right(1);
            } else if let Some(d) = self.selected.clone() {
                all.insert(0, d);
            }
        }
        let total = all.len();
        let devices = all.into_iter().skip(self.first).take(4).collect::<Vec<_>>();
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
            Action::Settings => {
                process::launch_app(
                    "/Applications/Settings.app",
                    "settings --bluetooth",
                );
            }
            Action::Switch(false) => self.candidate = None,
            Action::Switch(true) | Action::Pair(_) => {
                let addr = if let Action::Pair(addr) = action {
                    addr
                } else if let Some(d) = self.candidate.as_ref() {
                    d.address
                } else {
                    return;
                };
                if let Some(p) = self.pairing {
                    if addr != p.address() && !matches!(action, Action::Switch(true)) {
                        self.candidate = self.devices.iter().find(|d| d.address == addr).cloned();
                        return;
                    }
                    if self.prompt().is_some() {
                        return;
                    }
                    if !p.answer(false) {
                        self.error = true;
                        return;
                    }
                    if self.bonds.get(p.address()).is_some_and(|e| e.automatic) {
                        self.bonds.edit(2, p.address());
                    }
                    self.switch_to = self.candidate.take().filter(|d| d.address != p.address());
                    self.first = 0;
                    return;
                }
                if self.bonds.get(addr).is_some() {
                    self.error = !self.bonds.edit(1, addr)
                } else {
                    self.error = !BluetoothPairing::begin(addr)
                }
                if !self.error {
                    self.selected = self.devices.iter().find(|d| d.address == addr).cloned()
                }
            }
            Action::Answer(p, yes) => {
                if !yes && self.bonds.get(p.address()).is_some_and(|e| e.automatic) {
                    self.bonds.edit(2, p.address());
                }
                self.error = !p.answer(yes)
            }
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
    anyos_std::i18n::init();
    let Some(client) = TrayClient::init() else {
        return;
    };
    let reply = anyos_std::ui::window::tray_reply_channel();
    let mut model = Monitor::new();
    client.set_icon(ICON, &panel::icon(&model));
    let mut popup: Option<Popup> = None;
    let mut last_update = 0;
    let language = anyos_std::i18n::Changes::subscribe();
    loop {
        language.apply();
        let mut dirty = false;
        while let Some(event) = client.poll_event() {
            if event.event_type == EVT_STATUS_ICON_CLICK && event.arg1 == ICON {
                if let Some(win) = popup.take() {
                    client.destroy_window(&win);
                } else {
                    model.pressed = None;
                    model.hover = None;
                    model.first = 0;
                    model.candidate = None;
                    model.rows();
                    popup = Popup::open(&client, WIDTH, model.height(), FLAGS);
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
            let idle =
                popup.is_none() && model.status == Some(State::Ready) && model.pairing.is_none();
            if model.bonds.tick(now, idle) {
                model.bonds.publish(model.pairing);
                dirty = true;
            }
            if let Some((action, address)) = sys::BluetoothSaved::take_request() {
                if let Some(p) = model
                    .pairing
                    .filter(|p| p.address() == address && matches!(action, 2 | 6))
                {
                    p.answer(false);
                }
                model.error = !model.bonds.edit(action, address);
                model.bonds.publish(model.pairing);
                dirty = true;
            }
            let pairing = BluetoothPairing::current();
            if model.pairing != pairing {
                model.pressed = None;
                model.hover = None;
                model.error =
                    pairing.is_none() && model.pairing.is_some_and(|p| matches!(p.phase(), 1..=5));
                if let Some(p) = pairing {
                    if model
                        .selected
                        .as_ref()
                        .is_none_or(|d| d.address != p.address())
                    {
                        model.selected = model.bonds.get(p.address()).map(|b| b.device.clone());
                    }
                    if matches!(p.phase(), 9 | 10)
                        && model.pairing.is_none_or(|prev| {
                            !matches!(prev.phase(), 9..=12) || prev.phase() == 12
                        })
                    {
                        if let Some(ref d) = model.selected {
                            model.bonds.remember(d);
                        }
                    }
                } else {
                    model.selected = None
                }
                model.first = 0;
                model.candidate = None;
                model.pairing = pairing;
                model.bonds.publish(pairing);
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
            if matches!(model.status, Some(State::Detached | State::Failed) | None) {
                model.switch_to = None;
            }
            if model.status == Some(State::Ready) && model.pairing.is_none() {
                if let Some(next) = model.switch_to.take() {
                    model.activate(Action::Pair(next.address));
                    if !model.error {
                        model.selected = Some(next)
                    }
                    dirty = true
                }
            }
            if popup.is_some() || !model.available() {
                dirty |= model.rows();
            }
        }
        if dirty
            && popup
                .as_ref()
                .is_some_and(|win| win.height != model.height())
        {
            model.hover = None;
            model.pressed = None;
            if let Some(win) = popup.take() {
                client.destroy_window(&win)
            }
            popup = Popup::open(&client, WIDTH, model.height(), FLAGS);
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
