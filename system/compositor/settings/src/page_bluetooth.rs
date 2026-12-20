// SPDX-License-Identifier: MIT
//! Settings sees Bluetooth metadata only. The desktop agent retains all
//! pairing credentials and owns system connection prompts.
use crate::layout;
use alloc::vec::Vec;
use anyos_std::{
    i18n::t,
    sys::{self, BluetoothSaved, BluetoothStatus as State},
};
use libanyui_client as ui;
use ui::Widget;

pub struct Watch {
    timer: u32,
    parent: u32,
    content: u32,
    items: Option<Vec<BluetoothSaved>>,
    status: Option<State>,
}
impl Drop for Watch {
    fn drop(&mut self) {
        ui::kill_timer(self.timer)
    }
}
extern "C" fn refresh(_: u32, _: u32, _: u64) {
    if let Some(w) = crate::app().bluetooth_watch.as_mut() {
        w.update()
    }
}

pub fn build(parent: &ui::ScrollView, watch: &mut Option<Watch>) -> u32 {
    let panel = ui::View::new();
    panel.set_dock(ui::DOCK_TOP);
    panel.set_auto_size(true);
    panel.set_color(layout::bg());
    layout::build_page_header(
        &panel,
        "Bluetooth",
        t("Pair new devices from the Bluetooth menu in the menu bar."),
    );
    let mut w = Watch {
        timer: ui::set_timer_raw(800, refresh, 0),
        parent: panel.id(),
        content: 0,
        items: None,
        status: None,
    };
    w.update();
    *watch = Some(w);
    parent.add(&panel);
    panel.id()
}

fn send(item: &BluetoothSaved, op: u8) {
    if !item.request(op) {
        ui::MessageBox::show(
            ui::MessageBoxType::Warning,
            t("Bluetooth is busy. Please try again."),
            None,
        )
    }
}
fn button(row: &ui::View, title: &str, width: u32) -> ui::Button {
    let b = ui::Button::new(title);
    b.set_dock(ui::DOCK_RIGHT);
    b.set_size(width, 28);
    b.set_margin(8, 8, 0, 8);
    row.add(&b);
    b
}
fn add_device(parent: &ui::View, entry: &BluetoothSaved, busy: bool, ready: bool) {
    let d = &entry.device;
    let card = layout::build_auto_card(parent);
    let row = layout::build_setting_row(&card, "", true);
    let symbol = match d.kind() {
        "Keyboard" | "Keyboard and mouse" => "keyboard",
        "Mouse" => "mouse",
        "Headset" | "Headphones" => "headphones",
        "Speaker" => "volume",
        _ => "bluetooth",
    };
    if let Some(icon) = layout::symbol(symbol, 24) {
        icon.set_position(0, 10);
        row.add(&icon);
    }
    let connect = button(
        &row,
        t(if entry.phase == 0 {
            "Connect"
        } else {
            "Disconnect"
        }),
        110,
    );
    connect.set_enabled(entry.phase != 8 && (entry.phase != 0 || (!busy && ready)));
    let item = entry.clone();
    connect.on_click(move |_| send(&item, if item.phase == 0 { 1 } else { 2 }));
    let name = ui::Label::new(&d.display_name());
    name.set_dock(ui::DOCK_FILL);
    name.set_margin(36, 9, 8, 9);
    name.set_font_size(15);
    name.set_text_color(layout::text());
    row.add(&name);
    layout::build_separator(&card);
    let status = match entry.phase {
        0 => "Not connected",
        8 => "Disconnecting…",
        9 => "Connected",
        10 => "Stereo available",
        11 => "Stereo output · 48 kHz",
        _ => "Connecting…",
    };
    layout::build_info_row(&card, t(d.kind()), t(status), false);
    layout::build_info_row(
        &card,
        t("Pairing"),
        t(if entry.trusted {
            "Verified"
        } else {
            "Unverified"
        }),
        false,
    );
    let fav = layout::build_setting_row(&card, t("Show first"), false);
    let toggle = layout::add_toggle_to_row(&fav, entry.favorite);
    let item = entry.clone();
    toggle.on_checked_changed(move |e| send(&item, if e.checked { 4 } else { 5 }));
    if entry.trusted {
        let auto = layout::build_setting_row(&card, t("Connect automatically"), false);
        let toggle = layout::add_toggle_to_row(&auto, entry.automatic);
        let item = entry.clone();
        toggle.on_checked_changed(move |e| send(&item, if e.checked { 3 } else { 7 }));
    }
    layout::build_separator(&card);
    let forget = layout::build_setting_row(&card, "", false);
    let b = button(&forget, t("Forget device…"), 148);
    let item = entry.clone();
    let mut confirm = false;
    b.on_click(move |_| {
        if confirm {
            send(&item, 6)
        } else {
            confirm = true;
            b.set_text(t("Confirm removal"))
        }
    });
}

impl Watch {
    fn update(&mut self) {
        let rows = BluetoothSaved::entries();
        let state = sys::bluetooth_status();
        if self.content != 0 && self.items == rows && self.status == state {
            return;
        }
        if self.content != 0 {
            ui::Control::from_id(self.content).remove()
        }
        let v = ui::View::new();
        v.set_dock(ui::DOCK_TOP);
        v.set_auto_size(true);
        v.set_color(layout::bg());
        let connected = rows
            .as_ref()
            .is_some_and(|items| items.iter().any(|e| e.phase != 0));
        let status = match state {
            Some(State::Ready) if connected => "Connected",
            Some(State::Ready) => "Ready",
            Some(State::Inquiring | State::StartingInquiry) => "Searching…",
            Some(State::Failed | State::InquiryFailed) => "Controller error",
            Some(State::Detached) | None => "No supported adapter",
            _ => "Please wait…",
        };
        let status_card = layout::build_auto_card(&v);
        layout::build_info_row(&status_card, t("Status"), t(status), true);
        layout::section_title(&v, t("My devices"));
        match rows.as_deref() {
            Some(items) if !items.is_empty() => {
                for d in items {
                    add_device(&v, d, connected, state == Some(State::Ready))
                }
            }
            _ => {
                let card = layout::build_auto_card(&v);
                layout::build_info_row(
                    &card,
                    t("Saved devices"),
                    t(if rows.is_some() {
                        "No devices paired"
                    } else {
                        "Bluetooth service unavailable"
                    }),
                    true,
                );
            }
        }
        ui::View::from_id(self.parent).add(&v);
        self.content = v.id();
        self.items = rows;
        self.status = state;
    }
}
