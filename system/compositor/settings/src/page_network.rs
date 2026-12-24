//! Settings page: Network — connection status and per-NIC configuration.
//!
//! Reads live network state via `net::get_config()` and interface configs via
//! `net::get_interfaces()`.  Shows only kernel-detected NICs.  The "Configure..."
//! button opens a dedicated dialog for DHCP/static selection and IP entry.

use anyos_std::i18n;
use anyos_std::net;
use libanyui_client as ui;
use ui::Widget;

use crate::layout;
mod wireless;

fn wireless_card(panel: &ui::View, available: bool) {
    use net::WifiState::*;
    let card = layout::build_auto_card(panel);
    if !available {
        layout::build_info_row(&card, i18n::t("Wi-Fi"), i18n::t("Not available"), true);
        return;
    }
    let status = net::wifi_status();
    let (label, color) = match status.state {
        Connected if status.connected => ("Connected", ui::theme::colors().success),
        Scanning => ("Scanning…", layout::accent()),
        Associating | Authenticating => ("Joining…", layout::accent()),
        _ => ("Disconnected", layout::text_dim()),
    };
    layout::build_info_row_colored(&card, i18n::t("Wi-Fi"), i18n::t(label), color, true);
    let measure = |s: &str| ui::measure_text(s, 0, 13).0;
    if status.connected {
        layout::build_separator(&card);
        let ssid = wireless::title(&status.ssid[..status.ssid_len], measure);
        layout::build_info_row(
            &card,
            i18n::t("Network"),
            if ssid.is_empty() {
                i18n::t("Hidden network")
            } else {
                &ssid
            },
            false,
        );
    }
    let rows = wireless::group(
        net::wifi_scan_results(128)
            .into_iter()
            .map(|b| wireless::Network {
                name: b.ssid[..b.ssid_len].to_vec(),
                // "Open" alone is what a button does with a file.
                mode: match b.security.label() {
                    "Open" => "Open network",
                    label => label,
                },
                signal: b.rssi,
                active: status.connected && b.bssid == status.bssid,
            })
            .collect(),
    );
    if rows.is_empty() {
        return;
    }
    let networks = layout::build_auto_card(panel);
    layout::build_info_row(
        &networks,
        i18n::t("Available networks"),
        &alloc::format!("{}", rows.len()),
        true,
    );
    for row in rows {
        layout::build_separator(&networks);
        let mut detail = alloc::string::String::from(i18n::t(row.mode));
        if row.signal != i8::MIN {
            detail.push_str(&alloc::format!("  ·  {} dBm", row.signal));
        }
        if row.active {
            detail.insert_str(0, "✓  ");
        }
        layout::build_info_row_colored(
            &networks,
            &wireless::title(&row.name, measure),
            &detail,
            if row.active {
                ui::theme::colors().success
            } else {
                layout::text_dim()
            },
            false,
        );
    }
}

// ── Build ───────────────────────────────────────────────────────────────────

/// Build the Network settings panel. Returns the panel View ID.
pub fn build(parent: &ui::ScrollView) -> u32 {
    let panel = ui::View::new();
    panel.set_dock(ui::DOCK_TOP);
    panel.set_auto_size(true);
    panel.set_color(layout::bg());

    layout::build_page_header(
        &panel,
        i18n::t("Network"),
        i18n::t("Connection status and interface configuration"),
    );

    let adapters = net::adapters();
    let available = net::wifi_available();
    let detected = available || adapters.iter().any(|a| a.wifi) || net::wifi_detected();
    if detected {
        wireless_card(&panel, available);
    }
    let mut table = [0u8; 1024];
    let entries = net::get_interfaces(&mut table) as usize;
    for a in &adapters {
        adapter_card(&panel, a, find_entry(&table, entries, &a.name));
    }
    if adapters.is_empty() && !detected {
        let no_nic_card = layout::build_auto_card(&panel);
        layout::build_info_row(
            &no_nic_card,
            i18n::t("Interfaces"),
            i18n::t("No network adapter detected"),
            true,
        );
    }

    parent.add(&panel);
    panel.id()
}

const ENTRY: usize = 128;

/// Settings of an interface. `eth0` stands for the first wired entry.
fn find_entry(table: &[u8; 1024], count: usize, name: &str) -> [u8; ENTRY] {
    let mut rows = table.chunks_exact(ENTRY).take(count);
    let found = rows.find(|r| {
        let own = &r[2..2 + r[1].min(16) as usize];
        r[0] != 2 && (own == name.as_bytes() || name == "eth0" && own != b"wlan0")
    });
    found.map_or([0; ENTRY], |r| r.try_into().unwrap())
}

/// Addresses of one adapter and its settings
fn adapter_card(panel: &ui::View, a: &net::Adapter, entry: [u8; ENTRY]) {
    let card = layout::build_auto_card(panel);
    let title = if a.wifi { "Wi-Fi" } else { "Ethernet" };
    let (status, color) = match (a.enabled, a.link) {
        (false, _) => (i18n::t("Off"), layout::text_dim()),
        (_, true) => (i18n::t("Connected"), ui::theme::colors().success),
        _ => (i18n::t("Disconnected"), layout::text_dim()),
    };
    let heading = anyos_std::format!("{title} · {}", a.name);
    layout::build_info_row_colored(&card, &heading, status, color, true);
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
    let label = method.id();
    let button = ui::Button::new(i18n::t("Configure..."));
    button.set_dock(ui::DOCK_RIGHT);
    button.set_margin(8, 8, 0, 8);
    button.set_size(110, 28);
    let (name, fixed) = (a.name.clone(), a.fixed);
    button.on_click(move |_| open_configure_dialog(&name, fixed.into(), &entry, label));
    row.add(&button);
}

// ── Configure dialog ────────────────────────────────────────────────────────

/// Open a dedicated configuration dialog for the given interface.
fn open_configure_dialog(
    iface_name: &str,
    current_method: u8,
    iface_buf: &[u8; ENTRY],
    method_label_id: u32,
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
    let mlbl_id = method_label_id;

    // Build name bytes for the syscall entry
    let name_bytes: [u8; 16] = {
        let mut nb = [0u8; 16];
        let src = iface_name.as_bytes();
        let len = src.len().min(16);
        nb[..len].copy_from_slice(&src[..len]);
        nb
    };
    let name_len = iface_name.len().min(16) as u8;

    let apply_btn = ui::Button::new(i18n::t("Apply"));
    apply_btn.set_position(0, 4);
    apply_btn.set_size(100, 32);
    apply_btn.on_click(move |_| {
        let method_idx = ui::Control::from_id(dd_id).get_state() as u8;

        // Build entry (128 bytes)
        let mut entry = [0u8; 128];
        entry[0] = method_idx;
        entry[1] = name_len;
        entry[2..2 + name_len as usize].copy_from_slice(&name_bytes[..name_len as usize]);

        if method_idx == 1 {
            if let Some(a) = read_ip_field(ip_id) {
                entry[18..22].copy_from_slice(&a);
            }
            if let Some(a) = read_ip_field(mask_id) {
                entry[22..26].copy_from_slice(&a);
            }
            if let Some(a) = read_ip_field(gw_id) {
                entry[26..30].copy_from_slice(&a);
            }
            if let Some(a) = read_ip_field(dns_id) {
                entry[30..34].copy_from_slice(&a);
            }
        }

        // Replace only the entry of this interface.
        let mut table = [0u8; 1024];
        let count = (net::get_interfaces(&mut table) as usize).min(8);
        let name = core::str::from_utf8(&name_bytes[..name_len as usize]).unwrap_or("");
        let old = find_entry(&table, count, name);
        let place = table.chunks_exact(ENTRY).take(count).position(|r| r == &old[..]);
        let place = place.unwrap_or(count).min(7);
        table[place * ENTRY..][..ENTRY].copy_from_slice(&entry);
        let count = count.max(place + 1);
        // [count:u32, entries...]
        let mut syscall_buf = [0u8; 4 + 1024];
        syscall_buf[..4].copy_from_slice(&(count as u32).to_le_bytes());
        syscall_buf[4..].copy_from_slice(&table);
        net::set_interfaces(&syscall_buf);

        // Update the method label in the main settings page
        let new_text = if method_idx == 1 {
            i18n::t("Static")
        } else {
            "DHCP"
        };
        ui::Control::from_id(mlbl_id).set_text(new_text);

        // Close the dialog
        let w: ui::Window = unsafe { core::mem::transmute(wid) };
        w.destroy();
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
