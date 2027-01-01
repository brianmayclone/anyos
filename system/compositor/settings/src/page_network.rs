//! Settings page: Network — connection status and per-NIC configuration.
//!
//! Reads live network state via `net::get_config()` and interface configs via
//! `net::get_interfaces()`.  Shows only kernel-detected NICs.  The "Configure..."
//! button opens a dedicated dialog for DHCP/static selection and IP entry.

use alloc::vec::Vec;
use anyos_std::i18n;
use anyos_std::net;
use libanyui_client as ui;
use ui::Widget;

use crate::{layout, types::BuiltinId};
mod wireless;

/// What the page shows
struct State {
    adapters: Vec<net::Adapter>,
    /// There is a wireless card, with or without a driver
    detected: bool,
    wireless: Option<Wireless>,
}

#[derive(PartialEq)]
struct Wireless {
    label: &'static str,
    /// Name of the joined network
    joined: Option<Vec<u8>>,
    networks: Vec<wireless::Network>,
}

impl State {
    fn read() -> Self {
        let adapters = net::adapters();
        let wireless = net::wifi_available().then(Wireless::read);
        let detected =
            wireless.is_some() || adapters.iter().any(|a| a.wifi) || net::wifi_detected();
        State { adapters, detected, wireless }
    }
}

impl Wireless {
    fn read() -> Self {
        use net::WifiState::*;
        let status = net::wifi_status();
        let label = match status.state {
            Connected if status.connected => "Connected",
            Scanning => "Scanning…",
            Associating | Authenticating => "Joining…",
            _ => "Disconnected",
        };
        let networks = net::wifi_scan_results(128).into_iter().map(|b| wireless::Network {
            name: b.ssid[..b.ssid_len].to_vec(),
            // "Open" alone is what a button does with a file.
            mode: match b.security.label() {
                "Open" => "Open network",
                label => label,
            },
            signal: b.rssi,
            active: status.connected && b.bssid == status.bssid,
        });
        Wireless {
            label,
            joined: status.connected.then(|| status.ssid[..status.ssid_len].to_vec()),
            networks: wireless::group(networks.collect()),
        }
    }
}

/// Keeps the open page up to date.
pub struct Watch {
    timer: u32,
    wireless: Part,
    adapters: Part,
    state: State,
}

/// A part of the page that is built again on its own. The place stays, so the
/// page keeps its order and its scroll position.
struct Part {
    place: u32,
    content: u32,
}

impl Part {
    fn new(panel: &ui::View, fill: impl FnOnce(&ui::View)) -> Self {
        let place = section();
        panel.add(&place);
        let mut part = Part { place: place.id(), content: 0 };
        part.build(fill);
        part
    }

    fn build(&mut self, fill: impl FnOnce(&ui::View)) {
        if self.content != 0 {
            ui::Control::from_id(self.content).remove();
        }
        let content = section();
        fill(&content);
        ui::View::from_id(self.place).add(&content);
        self.content = content.id();
    }
}

fn section() -> ui::View {
    let view = ui::View::new();
    view.set_dock(ui::DOCK_TOP);
    view.set_auto_size(true);
    view.set_color(layout::bg());
    view
}

impl Drop for Watch {
    fn drop(&mut self) {
        ui::kill_timer(self.timer);
    }
}

extern "C" fn refresh(_: u32, _: u32, _: u64) {
    if let Some(watch) = crate::app().network_watch.as_mut() {
        let state = State::read();
        let old = &watch.state;
        if (state.detected, &state.wireless) != (old.detected, &old.wireless) {
            watch.wireless.build(|view| wireless_part(view, &state));
        }
        // Apart from the signal strength, which changes all the time: a button
        // that is built again loses the keyboard.
        if (state.detected, &state.adapters) != (old.detected, &old.adapters) {
            watch.adapters.build(|view| adapters_part(view, &state));
        }
        watch.state = state;
    }
}

fn wireless_card(panel: &ui::View, state: Option<&Wireless>) {
    let card = layout::build_auto_card(panel);
    let Some(state) = state else {
        layout::build_info_row(&card, i18n::t("Wi-Fi"), i18n::t("Not available"), true);
        return;
    };
    let mark = |on| if on { ui::Mark::Success } else { ui::Mark::None };
    let label = i18n::t(state.label);
    layout::build_info_row_marked(&card, i18n::t("Wi-Fi"), label, mark(state.label == "Connected"), true);
    let measure = |s: &str| ui::measure_text(s, 0, 13).0;
    if let Some(name) = &state.joined {
        layout::build_separator(&card);
        let name = wireless::title(name, measure);
        let name = if name.is_empty() { i18n::t("Hidden network") } else { &name };
        layout::build_info_row(&card, i18n::t("Network"), name, false);
    }
    if state.networks.is_empty() {
        return;
    }
    let networks = layout::build_auto_card(panel);
    let count = alloc::format!("{}", state.networks.len());
    layout::build_info_row(&networks, i18n::t("Available networks"), &count, true);
    for row in &state.networks {
        layout::build_separator(&networks);
        let mut detail = alloc::string::String::from(i18n::t(row.mode));
        if row.signal != i8::MIN {
            detail.push_str(&alloc::format!("  ·  {} dBm", row.signal));
        }
        let name = wireless::title(&row.name, measure);
        layout::build_info_row_marked(&networks, &name, &detail, mark(row.active), false);
    }
}

// ── Build ───────────────────────────────────────────────────────────────────

/// Build the Network settings panel. Returns the panel View ID.
pub fn build(parent: &ui::ScrollView, watch: &mut Option<Watch>) -> u32 {
    let panel = section();
    layout::build_page_header(
        &panel,
        i18n::t("Network"),
        i18n::t("Connection status and interface configuration"),
    );

    let state = State::read();
    let wireless = Part::new(&panel, |view| wireless_part(view, &state));
    let adapters = Part::new(&panel, |view| adapters_part(view, &state));
    let timer = ui::set_timer_raw(1000, refresh, 0);
    *watch = Some(Watch { timer, wireless, adapters, state });

    parent.add(&panel);
    panel.id()
}

fn wireless_part(view: &ui::View, state: &State) {
    if state.detected {
        wireless_card(view, state.wireless.as_ref());
    }
}

fn adapters_part(view: &ui::View, state: &State) {
    let mut table = [0u8; 1024];
    let entries = net::get_interfaces(&mut table) as usize;
    for a in &state.adapters {
        adapter_card(view, a, find_entry(&table, entries, &a.name));
    }
    if state.adapters.is_empty() && !state.detected {
        let card = layout::build_auto_card(view);
        let text = i18n::t("No network adapter detected");
        layout::build_info_row(&card, i18n::t("Interfaces"), text, true);
    }
}

const ENTRY: usize = net::INTERFACE_ENTRY;

/// Settings of an interface. `eth0` stands for the first wired entry.
fn find_entry(table: &[u8; 1024], count: usize, name: &str) -> [u8; ENTRY] {
    let place = net::interface_place(table, count, name);
    place.map_or([0; ENTRY], |n| table[n * ENTRY..][..ENTRY].try_into().unwrap())
}

/// Addresses of one adapter and its settings
fn adapter_card(panel: &ui::View, a: &net::Adapter, entry: [u8; ENTRY]) {
    let card = layout::build_auto_card(panel);
    let title = if a.wifi { "Wi-Fi" } else { "Ethernet" };
    let (status, mark) = match (a.enabled, a.link) {
        (false, _) => (i18n::t("Off"), ui::Mark::None),
        (_, true) => (i18n::t("Connected"), ui::Mark::Success),
        _ => (i18n::t("Disconnected"), ui::Mark::None),
    };
    let heading = anyos_std::format!("{title} · {}", a.name);
    layout::build_info_row_marked(&card, &heading, status, mark, true);
    let ip = |v: &[u8; 4]| match v {
        [0, 0, 0, 0] => anyos_std::String::from("—"),
        [a, b, c, d] => anyos_std::format!("{a}.{b}.{c}.{d}"),
    };
    let mut mac = [0u8; 20];
    let driver = a.driver.strip_prefix("Windows: ").unwrap_or(&a.driver);
    for (key, value) in [
        (i18n::t("Adapter"), driver.into()),
        (i18n::t("IP Address"), ip(&a.ip)),
        (i18n::t("Subnet Mask"), ip(&a.mask)),
        (i18n::t("Gateway"), ip(&a.gateway)),
        (i18n::t("DNS Server"), ip(&a.dns)),
        (i18n::t("MAC Address"), anyos_std::String::from(fmt_mac(&mut mac, &a.mac))),
    ] {
        layout::build_separator(&card);
        layout::build_info_row(&card, key, &value, false);
    }
    if a.wifi {
        return;
    }
    layout::build_separator(&card);
    let row = layout::build_setting_row(&card, i18n::t("Method"), false);
    let method = ui::Label::new(if a.fixed { i18n::t("Static") } else { "DHCP" });
    method.set_position(196, 12);
    method.set_size(140, 20);
    method.set_text_color(layout::text_dim());
    method.set_font_size(13);
    row.add(&method);
    let button = ui::Button::new(i18n::t("Configure..."));
    button.set_dock(ui::DOCK_RIGHT);
    button.set_margin(8, 8, 0, 8);
    button.set_size(110, 28);
    let (name, fixed) = (a.name.clone(), a.fixed);
    button.on_click(move |_| open_configure_dialog(&name, fixed.into(), &entry));
    row.add(&button);
}

// ── Configure dialog ────────────────────────────────────────────────────────

/// Open a dedicated configuration dialog for the given interface.
fn open_configure_dialog(
    iface_name: &str,
    current_method: u8,
    iface_buf: &[u8; ENTRY],
) {
    let title = i18n::t("Configure Network Interface");
    let win = ui::Window::new(title, -1, -1, 420, 340);
    let win_id = win.id();

    let root = ui::View::new();
    root.set_dock(ui::DOCK_FILL);
    root.set_color(layout::bg());

    // ── Interface name ──────────────────────────────────────────
    let name_lbl = ui::Label::new(iface_name);
    name_lbl.set_dock(ui::DOCK_TOP);
    name_lbl.set_size(380, 28);
    name_lbl.set_font_size(16);
    name_lbl.set_text_color(layout::text());
    name_lbl.set_margin(20, 16, 20, 0);
    root.add(&name_lbl);

    // ── Method dropdown ─────────────────────────────────────────
    let method_row = ui::View::new();
    method_row.set_dock(ui::DOCK_TOP);
    method_row.set_size(380, 36);
    method_row.set_margin(20, 12, 20, 0);

    let method_lbl = ui::Label::new(i18n::t("Method"));
    method_lbl.set_position(0, 8);
    method_lbl.set_size(100, 20);
    method_lbl.set_text_color(layout::text());
    method_lbl.set_font_size(13);
    method_row.add(&method_lbl);

    let dd_items = anyos_std::format!("DHCP|{}", i18n::t("Static"));
    let dd = ui::DropDown::new(&dd_items);
    dd.set_position(110, 4);
    dd.set_size(260, 28);
    dd.set_selected_index(current_method as u32);
    method_row.add(&dd);
    root.add(&method_row);

    // ── IP fields ───────────────────────────────────────────────
    let addr_ip = &iface_buf[18..22];
    let addr_mask = &iface_buf[22..26];
    let addr_gw = &iface_buf[26..30];
    let addr_dns = &iface_buf[30..34];

    let is_static = current_method == 1;

    let tf_ip = build_dialog_ip_row(&root, i18n::t("Address"), addr_ip, is_static);
    let tf_mask = build_dialog_ip_row(&root, i18n::t("Netmask"), addr_mask, is_static);
    let tf_gw = build_dialog_ip_row(&root, i18n::t("Gateway"), addr_gw, is_static);
    let tf_dns = build_dialog_ip_row(&root, i18n::t("DNS"), addr_dns, is_static);

    // Wire method dropdown to enable/disable fields
    let ip_id = tf_ip.id();
    let mask_id = tf_mask.id();
    let gw_id = tf_gw.id();
    let dns_id = tf_dns.id();

    dd.on_selection_changed(move |e| {
        let enabled = e.index == 1; // Static
        ui::Control::from_id(ip_id).set_enabled(enabled);
        ui::Control::from_id(mask_id).set_enabled(enabled);
        ui::Control::from_id(gw_id).set_enabled(enabled);
        ui::Control::from_id(dns_id).set_enabled(enabled);
    });

    // ── Button row ──────────────────────────────────────────────
    let btn_row = ui::View::new();
    btn_row.set_dock(ui::DOCK_TOP);
    btn_row.set_size(380, 44);
    btn_row.set_margin(20, 16, 20, 16);

    let dd_id = dd.id();
    let wid = win_id;

    let name = alloc::string::String::from(iface_name);

    let apply_btn = ui::Button::new(i18n::t("Apply"));
    apply_btn.set_position(0, 4);
    apply_btn.set_size(100, 32);
    apply_btn.on_click(move |_| {
        let fixed = ui::Control::from_id(dd_id).get_state() == 1;
        let mut args = anyos_std::format!("network {name} {}", if fixed { "static" } else { "dhcp" });
        if fixed {
            for (field, needed) in [(ip_id, true), (mask_id, true), (gw_id, false), (dns_id, false)] {
                let address = match read_ip_field(field) {
                    Some(a) => a,
                    None if !needed && is_empty(field) => [0; 4],
                    None => {
                        let text = i18n::t("Enter complete IP addresses.");
                        ui::MessageBox::show(ui::MessageBoxType::Alert, text, None);
                        return;
                    }
                };
                let [a, b, c, d] = address;
                args.push_str(&anyos_std::format!(" {a}.{b}.{c}.{d}"));
            }
        }
        apply_btn.set_enabled(false);
        crate::change::apply(&args, move |result| match result {
            Ok(()) => {
                let w: ui::Window = unsafe { core::mem::transmute(wid) };
                w.destroy();
                crate::refresh_page(BuiltinId::Network);
            }
            Err(text) => {
                apply_btn.set_enabled(true);
                ui::MessageBox::show(ui::MessageBoxType::Alert, i18n::t(&text), None);
            }
        });
    });
    btn_row.add(&apply_btn);

    let wid2 = win_id;
    let cancel_btn = ui::Button::new(i18n::t("Cancel"));
    cancel_btn.set_position(110, 4);
    cancel_btn.set_size(100, 32);
    cancel_btn.on_click(move |_| {
        let w: ui::Window = unsafe { core::mem::transmute(wid2) };
        w.destroy();
    });
    btn_row.add(&cancel_btn);

    root.add(&btn_row);
    win.add(&root);

    let wid3 = win_id;
    win.on_close(move |_| {
        let w: ui::Window = unsafe { core::mem::transmute(wid3) };
        w.destroy();
    });
}

/// Build a labeled IP text field row inside a dialog.
fn build_dialog_ip_row(
    parent: &ui::View,
    label: &str,
    ip_bytes: &[u8],
    enabled: bool,
) -> ui::TextField {
    let row = ui::View::new();
    row.set_dock(ui::DOCK_TOP);
    row.set_size(380, 36);
    row.set_margin(20, 6, 20, 0);

    let lbl = ui::Label::new(label);
    lbl.set_position(0, 8);
    lbl.set_size(100, 20);
    lbl.set_text_color(layout::text());
    lbl.set_font_size(13);
    row.add(&lbl);

    let tf = ui::TextField::new();
    tf.set_position(110, 4);
    tf.set_size(260, 28);
    tf.set_placeholder("0.0.0.0");

    if ip_bytes.len() >= 4 && ip_bytes[..4] != [0, 0, 0, 0] {
        let mut buf = [0u8; 20];
        let s = fmt_ip(
            &mut buf,
            &[ip_bytes[0], ip_bytes[1], ip_bytes[2], ip_bytes[3]],
        );
        tf.set_text(s);
    }

    tf.set_enabled(enabled);
    row.add(&tf);
    parent.add(&row);
    tf
}

fn is_empty(field: u32) -> bool {
    let mut buf = [0u8; 16];
    ui::Control::from_id(field).get_text(&mut buf) == 0
}

/// Read an IP address from a text field control.
fn read_ip_field(tf_id: u32) -> Option<[u8; 4]> {
    let ctrl = ui::Control::from_id(tf_id);
    let mut buf = [0u8; 20];
    let len = ctrl.get_text(&mut buf) as usize;
    if len == 0 {
        return None;
    }
    let text = core::str::from_utf8(&buf[..len]).ok()?;
    parse_ip(text)
}

/// Parse "a.b.c.d" string into `[u8; 4]`.
fn parse_ip(s: &str) -> Option<[u8; 4]> {
    let mut parts = [0u8; 4];
    let mut idx = 0usize;
    let mut num: u32 = 0;
    let mut has_digit = false;

    for b in s.bytes() {
        match b {
            b'0'..=b'9' => {
                num = num * 10 + (b - b'0') as u32;
                if num > 255 {
                    return None;
                }
                has_digit = true;
            }
            b'.' => {
                if !has_digit || idx >= 3 {
                    return None;
                }
                parts[idx] = num as u8;
                idx += 1;
                num = 0;
                has_digit = false;
            }
            _ => return None,
        }
    }

    if !has_digit || idx != 3 {
        return None;
    }
    parts[3] = num as u8;
    Some(parts)
}

// ── IP / MAC formatting ─────────────────────────────────────────────────────

fn fmt_ip<'a>(buf: &'a mut [u8; 20], ip: &[u8; 4]) -> &'a str {
    let mut p = 0;
    for i in 0..4 {
        p = write_u8_dec(buf, p, ip[i]);
        if i < 3 {
            buf[p] = b'.';
            p += 1;
        }
    }
    core::str::from_utf8(&buf[..p]).unwrap_or("?")
}

fn fmt_mac<'a>(buf: &'a mut [u8; 20], mac: &[u8; 6]) -> &'a str {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut p = 0;
    for i in 0..6 {
        buf[p] = HEX[(mac[i] >> 4) as usize];
        buf[p + 1] = HEX[(mac[i] & 0xF) as usize];
        p += 2;
        if i < 5 {
            buf[p] = b':';
            p += 1;
        }
    }
    core::str::from_utf8(&buf[..p]).unwrap_or("?")
}

fn write_u8_dec(buf: &mut [u8], pos: usize, val: u8) -> usize {
    let mut p = pos;
    if val >= 100 {
        buf[p] = b'0' + val / 100;
        p += 1;
    }
    if val >= 10 {
        buf[p] = b'0' + (val / 10) % 10;
        p += 1;
    }
    buf[p] = b'0' + val % 10;
    p + 1
}
