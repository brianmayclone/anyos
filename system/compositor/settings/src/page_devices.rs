//! Settings page: Devices — enumerate all detected hardware.
//!
//! Calls `sys::devlist()` to get all devices, groups them by type
//! (Storage, Display, Input, Network, Audio, Other), and displays
//! each group with optional driver paths and monitor details.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n;
use anyos_std::sys;
use libanyui_client as ui;
use libdevices::products::{self, Gap};
use ui::Widget;

use crate::layout;

// ── Device type constants (must match kernel) ───────────────────────────────

const DEV_BLOCK: u8 = 0;
const DEV_CHAR: u8 = 1;
const DEV_NETWORK: u8 = 2;
const DEV_DISPLAY: u8 = 3;
const DEV_INPUT: u8 = 4;
const DEV_AUDIO: u8 = 5;
const DEV_OUTPUT: u8 = 6;
const DEV_SENSOR: u8 = 7;
const DEV_MONITOR: u8 = 8;
const DEV_BUS: u8 = 9;

// ── Parsed device info ──────────────────────────────────────────────────────

struct DeviceInfo {
    path: String,
    driver: String,
    dev_type: u8,
}

// ── Device type helpers ─────────────────────────────────────────────────────

fn type_name(t: u8) -> &'static str {
    match t {
        DEV_BLOCK => "Storage",
        DEV_CHAR => "System devices",
        DEV_NETWORK => "Network",
        DEV_DISPLAY => "Display & GPU",
        DEV_INPUT => "Input",
        DEV_AUDIO => "Audio",
        DEV_OUTPUT => "Output",
        DEV_SENSOR => "Sensor",
        DEV_MONITOR => "Monitors",
        DEV_BUS => "Controllers",
        _ => "Other",
    }
}

fn type_icon(t: u8) -> &'static str {
    match t {
        DEV_BLOCK => "database",
        DEV_NETWORK => "world",
        DEV_DISPLAY | DEV_MONITOR => "device-desktop",
        DEV_INPUT => "keyboard",
        DEV_AUDIO => "volume",
        _ => "devices",
    }
}

// ── Group ordering ──────────────────────────────────────────────────────────

const GROUP_ORDER: &[u8] = &[
    DEV_MONITOR,
    DEV_BLOCK,
    DEV_DISPLAY,
    DEV_INPUT,
    DEV_NETWORK,
    DEV_AUDIO,
    DEV_OUTPUT,
    DEV_CHAR,
    DEV_SENSOR,
    DEV_BUS,
    10, // 10 = Unknown
];

// ── Build ───────────────────────────────────────────────────────────────────

/// Build the Devices settings panel. Returns the panel View ID.
pub fn build(parent: &ui::ScrollView, watch: &mut Option<MediaWatch>) -> u32 {
    let panel = ui::View::new();
    panel.set_dock(ui::DOCK_TOP);
    panel.set_auto_size(true);
    panel.set_color(layout::bg());

    layout::build_page_header(
        &panel,
        i18n::t("Devices"),
        i18n::t("Connected hardware and drivers"),
    );

    printers::build(&panel);
    if let Some(interfaces) = sys::usb_interfaces() {
        let modes = sys::usb_media_modes().unwrap_or_default();
        let host = ui::View::new();
        host.set_dock(ui::DOCK_TOP);
        host.set_auto_size(true);
        panel.add(&host);
        let content = usb_inventory(&host, &interfaces, &modes);
        *watch = Some(MediaWatch { interfaces, modes, host: host.id(), content,
            timer: ui::set_timer_raw(800, refresh_media, 0) });
    } else if let Some(modes) = sys::usb_media_modes() {
        usb_media(&panel, &modes);
    }
    let devices = enumerate_devices();

    if devices.is_empty() {
        let empty = ui::Label::new(i18n::t("No devices detected"));
        empty.set_dock(ui::DOCK_TOP);
        empty.set_size(552, 30);
        empty.set_font_size(13);
        empty.set_text_color(layout::text_dim());
        empty.set_margin(24, 8, 24, 0);
        panel.add(&empty);
    } else {
        let summary = layout::build_auto_card(&panel);
        let row = layout::build_setting_row(&summary, i18n::t("Technical details"), true);
        let toggle = layout::add_toggle_to_row(&row, false);
        let count = ui::Label::new(&format!("{} {}", devices.len(), i18n::t("devices")));
        count.set_dock(ui::DOCK_FILL);
        count.set_margin(196, 12, 0, 12);
        count.set_text_color(layout::text_dim());
        row.add(&count);

        let pci = sys::pci_devices().unwrap_or_default();
        let mut details = Vec::new();
        for &gt in GROUP_ORDER {
            let group: Vec<&DeviceInfo> = devices.iter().filter(|d| d.dev_type.min(10) == gt).collect();
            if group.is_empty() { continue; }
            let names: Vec<String> = group.iter().map(|d| device_name(d, &pci)).collect();
            let title = format!("{}   ·   {}", i18n::t(type_name(gt)), group.len());
            layout::section_title(&panel, &title);
            let card = layout::build_auto_card(&panel);
            for (i, device) in group.iter().enumerate() {
                if i > 0 { layout::build_separator(&card); }
                let monitor = if gt == DEV_MONITOR { sys::monitor_info(i as u32) } else { None };
                let (name, description) = match &monitor {
                    Some(info) => monitor_description(info, i as u32),
                    None => (numbered(&names, i), driver_text(device)),
                };
                let icon = if device_title(device) == "Mouse" { "mouse" } else { type_icon(gt) };
                device_row(&card, icon, &name, &description);
                details.push(technical_row(&card, &format!("{}    ·    {}", device.path, device.driver)));
                if let Some(info) = monitor {
                    if info.has_edid != 0 {
                        let extra = ui::Card::new();
                        extra.set_dock(ui::DOCK_TOP);
                        extra.set_margin(12, 0, 12, 8);
                        extra.set_auto_size(true);
                        build_monitor_details(&extra, &info);
                        extra.set_visible(false);
                        details.push(extra.id());
                        card.add(&extra);
                    }
                }
            }
        }
        without_driver(&panel, &pci, &mut details);
        toggle.on_checked_changed(move |event| {
            for &id in &details {
                ui::Control::from_id(id).set_visible(event.checked);
            }
        });
    }
    parent.add(&panel);
    panel.id()
}

/// Devices without a driver: first those that people may miss, then those that
/// need none.
fn without_driver(panel: &ui::View, pci: &[sys::PciDeviceInfo], details: &mut Vec<u32>) {
    let (quiet, missing): (Vec<_>, Vec<_>) = pci.iter()
        .filter_map(|p| Some((p, products::gap(p)?)))
        .partition(|(_, gap)| matches!(gap, Gap::NotNeeded | Gap::NotUsed));
    for (title, rows) in [("Without a matching driver", missing), ("Work without a driver", quiet)] {
        if rows.is_empty() { continue; }
        layout::section_title(panel, i18n::t(title));
        let card = layout::build_auto_card(panel);
        let names: Vec<String> = rows.iter().map(|(p, _)| products::name(p)).collect();
        for (i, (p, gap)) in rows.iter().enumerate() {
            if i != 0 { layout::build_separator(&card); }
            let hint = i18n::t(match gap {
                Gap::NotNeeded => "No driver needed",
                Gap::NotUsed => "Not used by anyOS",
                Gap::InventoryOnly => "Detection only. No 3D acceleration.",
                Gap::SwitchedOff => "The NVIDIA driver is still switched off in this version.",
                Gap::Thunderbolt => "Thunderbolt devices are not supported yet.",
                Gap::Failed => "The driver could not start this device.",
                Gap::Unsupported => "Not supported yet",
            });
            let icon = if p.class[0] == 3 { type_icon(DEV_DISPLAY) } else { "cpu" };
            device_row(&card, icon, &numbered(&names, i), hint);
            details.push(technical_row(&card, &format!("PCI {:04X}:{:04X}    ·    {} {:02X}:{:02X}:{:02X}    ·    {} {:02X}",
                p.vendor, p.product, i18n::t("Class"), p.class[0], p.class[1], p.class[2], i18n::t("Revision"), p.revision)));
        }
    }
}

/// A line below a device that only "Technical details" shows
fn technical_row(card: &ui::Card, text: &str) -> u32 {
    let label = ui::Label::new(text);
    label.set_dock(ui::DOCK_TOP);
    label.set_size(420, 20);
    label.set_margin(58, 0, 18, 8);
    label.set_font_size(12);
    label.set_text_color(layout::text_dim());
    label.set_visible(false);
    card.add(&label);
    label.id()
}

fn device_row(card: &ui::Card, symbol: &'static str, title: &str, subtitle: &str) {
    let row = ui::View::new();
    row.set_dock(ui::DOCK_TOP);
    row.set_size(552, 58);
    row.set_margin(20, 2, 20, 2);
    if let Some(icon) = layout::symbol(symbol, 24) {
        icon.set_dock(ui::DOCK_LEFT);
        icon.set_margin(0, 17, 14, 17);
        row.add(&icon);
    }
    let label = ui::Label::new(title);
    label.set_dock(ui::DOCK_TOP);
    label.set_size(420, 21);
    label.set_font_size(14);
    label.set_text_color(layout::text());
    label.set_margin(0, 9, 0, 1);
    row.add(&label);
    let hint = ui::Label::new(subtitle);
    hint.set_dock(ui::DOCK_TOP);
    hint.set_size(420, 18);
    hint.set_font_size(12);
    hint.set_text_color(layout::text_dim());
    hint.set_tooltip(subtitle);
    row.add(&hint);
    card.add(&row);
}

fn device_title(device: &DeviceInfo) -> &'static str {
    match device.dev_type {
        DEV_BLOCK => "Drive",
        DEV_NETWORK => "Network adapter",
        DEV_DISPLAY => "Graphics adapter",
        DEV_INPUT if device.driver.to_lowercase().contains("mouse") => "Mouse",
        DEV_INPUT if device.driver.to_lowercase().contains("keyboard") => "Keyboard",
        DEV_INPUT => "Input device",
        DEV_AUDIO => "Audio device",
        DEV_BUS => "Controller",
        _ => type_name(device.dev_type),
    }
}

/// The name of the PCI device behind it, or else what it is
fn device_name(device: &DeviceInfo, pci: &[sys::PciDeviceInfo]) -> String {
    match pci.iter().find(|p| p.path == device.path) {
        Some(p) => products::name(p),
        None => String::from(i18n::t(device_title(device))),
    }
}

/// Only devices with the same name are counted.
fn numbered(names: &[String], index: usize) -> String {
    let name = &names[index];
    let same = |names: &[String]| names.iter().filter(|n| *n == name).count();
    if same(names) > 1 {
        format!("{} {}", name, same(&names[..=index]))
    } else {
        name.clone()
    }
}

fn driver_text(device: &DeviceInfo) -> String {
    if device.driver.is_empty() || device.driver.eq_ignore_ascii_case("unknown") {
        String::from(i18n::t("No driver information"))
    } else {
        device.driver.clone()
    }
}

fn monitor_description(info: &sys::MonitorInfoFlat, index: u32) -> (String, String) {
    let manufacturer = str_from_bytes(&info.manufacturer);
    let model = str_from_bytes(&info.model_name);
    let title = if !model.is_empty() {
        model
    } else if manufacturer.is_empty() || manufacturer == "UNK" {
        format!("{} {}", i18n::t("Display"), index + 1)
    } else {
        format!("{} {}", manufacturer, i18n::t("Monitor"))
    };
    let native = (info.native_width, info.native_height);
    // What the display is set to now. It names its own best size at the start.
    let (w, h) = anyos_std::display::list(16)
        .iter()
        .find(|d| d.id == info.gpu_output && d.is_connected() && d.current_w != 0)
        .map_or(native, |d| (d.current_w, d.current_h));
    let refresh = if (w, h) == native { info.native_refresh_100 } else { 0 };
    let summary = if w == 0 || h == 0 {
        String::from(i18n::t("Connected"))
    } else if refresh != 0 {
        format!("{} × {}   ·   {} Hz", w, h, (refresh + 50) / 100)
    } else {
        format!("{} × {}", w, h)
    };
    (title, summary)
}

fn build_monitor_details(card: &ui::Card, info: &sys::MonitorInfoFlat) {
    let (w, h) = (info.native_width, info.native_height);
    if w != 0 && h != 0 {
        let size = format!("{} × {}", w, h);
        layout::build_info_row(card, i18n::t("Best resolution"), &size, false);
        layout::build_separator(card);
    }

    // Physical size
    let wmm = unsafe { core::ptr::addr_of!(info.width_mm).read_unaligned() };
    let hmm = unsafe { core::ptr::addr_of!(info.height_mm).read_unaligned() };
    if wmm > 0 && hmm > 0 {
        // Calculate diagonal in inches: sqrt(w² + h²) / 25.4
        let diag_mm_sq = (wmm as u32) * (wmm as u32) + (hmm as u32) * (hmm as u32);
        let diag_mm = isqrt(diag_mm_sq);
        let diag_inch_10 = diag_mm * 100 / 254; // ×10 for one decimal
        let size_str = format!(
            "{} x {} mm ({}.{}\")",
            wmm,
            hmm,
            diag_inch_10 / 10,
            diag_inch_10 % 10
        );
        layout::build_info_row(card, i18n::t("Physical Size"), &size_str, false);
        layout::build_separator(card);
    }

    // Connection type
    let conn = if info.is_digital != 0 {
        i18n::t("Digital (DVI/HDMI/DP)")
    } else {
        i18n::t("Analog (VGA)")
    };
    layout::build_info_row(card, i18n::t("Connection"), conn, false);
    layout::build_separator(card);

    if info.color_depth > 0 {
        layout::build_info_row(card, i18n::t("Color Depth"), &format!("{} bit", info.color_depth), false);
    }
    let gamma = info.gamma;
    if gamma > 0 {
        let gamma_str = format!("{}.{:02}", gamma / 100, gamma % 100);
        layout::build_info_row(card, i18n::t("Gamma"), &gamma_str, false);
    }

    // Serial (if available)
    let serial = str_from_bytes(&info.serial_string);
    if !serial.is_empty() {
        layout::build_separator(card);
        layout::build_info_row(card, i18n::t("Serial"), &serial, false);
    }

    // Manufacture year
    let year = unsafe { core::ptr::addr_of!(info.manufacture_year).read_unaligned() };
    if year > 1990 {
        layout::build_separator(card);
        let year_str = format!("{}", year);
        layout::build_info_row(card, i18n::t("Year"), &year_str, false);
    }

    // Bottom padding
    let pad = ui::View::new();
    pad.set_dock(ui::DOCK_TOP);
    pad.set_size(552, 8);
    card.add(&pad);
}

/// Extract a trimmed string from a null-terminated byte array.
fn str_from_bytes(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    match core::str::from_utf8(&bytes[..end]) {
        Ok(s) => String::from(s.trim()),
        Err(_) => String::new(),
    }
}

/// Integer square root (Babylonian method).
fn isqrt(n: u32) -> u32 {
    if n == 0 {
        return 0;
    }
    let mut x = n;
    let mut y = (x + 1) / 2;
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

// ── Device enumeration ──────────────────────────────────────────────────────

fn enumerate_devices() -> Vec<DeviceInfo> {
    let mut devices = Vec::new();

    // Each entry is 64 bytes:
    //   [0..32]  path (null-terminated)
    //   [32..56] driver name (null-terminated)
    //   [56]     device type
    //   [57..64] padding
    const MAX_DEVICES: usize = 64;
    let mut buf = [0u8; MAX_DEVICES * 64];
    let count = sys::devlist(&mut buf);
    if count == u32::MAX || count == 0 {
        return devices;
    }

    let n = (count as usize).min(MAX_DEVICES);
    for i in 0..n {
        let entry = &buf[i * 64..(i + 1) * 64];

        // Path: null-terminated string in [0..32]
        let path_end = entry[..32].iter().position(|&b| b == 0).unwrap_or(32);
        let path = match core::str::from_utf8(&entry[..path_end]) {
            Ok(s) if !s.is_empty() => String::from(s),
            _ => continue,
        };

        // Driver: null-terminated string in [32..56]
        let drv_end = entry[32..56].iter().position(|&b| b == 0).unwrap_or(24);
        let driver = match core::str::from_utf8(&entry[32..32 + drv_end]) {
            Ok(s) => String::from(s),
            Err(_) => String::from(i18n::t("unknown")),
        };

        let dev_type = entry[56];

        devices.push(DeviceInfo {
            path,
            driver,
            dev_type,
        });
    }

    devices
}

/// Keep passive descriptor discovery separate from operational drivers.
fn usb_media(panel: &ui::View, modes: &[sys::UsbMediaMode]) {
    use sys::UsbMediaFormat::*;
    if modes.is_empty() { return; }
    layout::section_title(panel, i18n::t("USB video and audio"));
    let card = layout::build_auto_card(panel);
    for (i, mode) in modes.iter().enumerate() {
        if i > 0 { layout::build_separator(&card); }
        let a = mode.width_or_channels;
        let b = mode.height_or_bits;
        let rate = mode.interval_or_hz;
        let (icon, name, details) = match mode.format {
            Mjpeg | Yuy2 => {
                let format = if mode.format == Mjpeg { "MJPEG" } else { "YUY2" };
                ("camera", "Camera", format!("{} · {} × {} · {} fps", format, a, b, 10_000_000 / rate.max(1)))
            }
            PcmInput | PcmOutput => {
                let (icon, name) = if mode.format == PcmInput {
                    ("microphone", "Audio input")
                } else {
                    ("volume", "Audio output")
                };
                (icon, name, format!("PCM · {} Hz · {} ch · {} bit", rate, a, b))
            }
        };
        let title = format!("{} · USB {:04X}:{:04X}", i18n::t(name), mode.vendor_id, mode.product_id);
        let hint = format!("{} · {}", details, i18n::t("Streaming unavailable"));
        device_row(&card, icon, &title, &hint);
    }
}


fn usb_inventory(host: &ui::View, interfaces: &[sys::UsbInterfaceInfo], modes: &[sys::UsbMediaMode]) -> u32 {
    let panel = ui::View::new();
    panel.set_dock(ui::DOCK_TOP);
    panel.set_auto_size(true);
    if !interfaces.is_empty() {
        layout::section_title(&panel, i18n::t("USB interfaces"));
        let card = layout::build_auto_card(&panel);
        for (i, iface) in interfaces.iter().enumerate() {
            if i > 0 { layout::build_separator(&card); }
            let controller = match iface.controller { 1 => "UHCI", 2 => "EHCI", 3 => "xHCI", _ => "USB" };
            let icon = match iface.class[0] {
                1 => "volume", 3 => "keyboard", 7 => "printer", 8 => "database", 14 => "camera", _ => "usb",
            };
            let title = format!("{} · {:04X}:{:04X}", i18n::t(&iface.name), iface.vendor, iface.product);
            let detail = format!("{} · {} {} · {} {} · {:02X}:{:02X}:{:02X}",
                controller, i18n::t("Port"), iface.port, i18n::t("Interface"), iface.interface,
                iface.class[0], iface.class[1], iface.class[2]);
            device_row(&card, icon, &title, &detail);
        }
    }
    usb_media(&panel, modes);
    host.add(&panel);
    panel.id()
}

pub struct MediaWatch {
    interfaces: Vec<sys::UsbInterfaceInfo>,
    host: u32,
    content: u32,
    modes: Vec<sys::UsbMediaMode>,
    timer: u32,
}

impl Drop for MediaWatch {
    fn drop(&mut self) {
        ui::kill_timer(self.timer);
    }
}

extern "C" fn refresh_media(_: u32, _: u32, _: u64) {
    let Some(watch) = &crate::app().media_watch else { return };
    let Some(interfaces) = sys::usb_interfaces() else { return };
    let modes = sys::usb_media_modes().unwrap_or_default();
    if watch.interfaces == interfaces && watch.modes == modes { return; }
    // Preserve printer discovery, unsaved edits and the technical details toggle.
    let (host, old) = (watch.host, watch.content);
    ui::Control::from_id(old).remove();
    let content = usb_inventory(&ui::View::from_id(host), &interfaces, &modes);
    if let Some(watch) = &mut crate::app().media_watch {
        watch.content = content;
        watch.interfaces = interfaces;
        watch.modes = modes;
    }
}
mod printers;
