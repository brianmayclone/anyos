//! Settings home. The summary rows double as shortcuts to the corresponding page.

use alloc::format;
use alloc::{string::String, vec::Vec};
use anyos_std::i18n::t;
use anyos_std::ui::window;
use anyos_std::{net, sys};
use libanyui_client as ui;
use ui::Widget;

use crate::{layout, module_loader, types::BuiltinId};

pub fn build(parent: &ui::ScrollView) -> u32 {
    let panel = ui::View::new();
    panel.set_dock(ui::DOCK_TOP);
    panel.set_auto_size(true);
    panel.set_color(layout::bg());
    layout::build_page_header(&panel, t("Dashboard"), "");

    let mut host = [0u8; 64];
    let len = sys::get_hostname(&mut host) as usize;
    let hostname = host.get(..len).and_then(|b| core::str::from_utf8(b).ok())
        .filter(|s| !s.is_empty()).unwrap_or(t("anyOS Computer"));
    let (_, user, _) = module_loader::resolve_user();
    let identity = layout::build_section_card(&panel, 84);
    if let Some(icon) = layout::symbol("user", 40) {
        icon.set_dock(ui::DOCK_LEFT);
        icon.set_margin(18, 22, 16, 22);
        identity.add(&icon);
    }
    let title = ui::Label::new(hostname);
    title.set_dock(ui::DOCK_TOP);
    title.set_size(320, 28);
    title.set_font_size(20);
    title.set_text_color(layout::text());
    title.set_margin(0, 16, 12, 0);
    identity.add(&title);
    let subtitle = ui::Label::new(&format!("anyOS {}    ·    {} {}", env!("ANYOS_VERSION"), t("Signed in as"), user));
    subtitle.set_dock(ui::DOCK_TOP);
    subtitle.set_size(360, 20);
    subtitle.set_font_size(13);
    subtitle.set_text_color(layout::text_dim());
    subtitle.set_margin(0, 3, 12, 0);
    identity.add(&subtitle);
    identity.on_click_raw(open_shortcut, BuiltinId::Profile as u64);

    layout::section_title(&panel, t("Quick access"));
    let quick = layout::build_auto_card(&panel);
    let scale = ui::theme::get_scale_factor();
    // The logical size is rounded, 1280 would come back as 1279 at 150 %.
    let main = anyos_std::display::list(16).into_iter()
        .find(|info| info.is_primary() && info.current_w > 0);
    let (w, h) = main.map_or_else(|| {
        let (w, h) = ui::screen_size();
        (w * scale / 100, h * scale / 100)
    }, |info| (info.current_w, info.current_h));
    let size = format!("{} × {}   ·   {} %", w, h, scale);
    shortcut(&quick, BuiltinId::Display, "device-desktop", t("Display"), &size);
    layout::build_separator(&quick);
    let mut config = [0; 24];
    net::get_config(&mut config);
    let address = if config[22] != 0 {
        format!("{}.{}.{}.{}", config[0], config[1], config[2], config[3])
    } else {
        String::from(t("Disconnected"))
    };
    shortcut(&quick, BuiltinId::Network, "world", t("Network"), &address);
    layout::build_separator(&quick);
    shortcut(&quick, BuiltinId::Dock, "layout-bottombar", t("Dock"), t("Position, size and auto-hide"));
    layout::build_separator(&quick);
    shortcut(&quick, BuiltinId::Apps, "apps", t("Apps"), t("Applications and permissions"));

    layout::section_title(&panel, t("System information"));
    let hardware = layout::build_auto_card(&panel);
    let mut mem = [0u8; 8];
    sys::sysinfo(0, &mut mem);
    let total = u32::from_le_bytes([mem[0], mem[1], mem[2], mem[3]]) / 256;
    let free = u32::from_le_bytes([mem[4], mem[5], mem[6], mem[7]]) / 256;
    let summary = format!("{} {}   ·   {} / {} MiB", sys::cpu_count(), t("cores"), total.saturating_sub(free), total);
    shortcut(&hardware, BuiltinId::Devices, "cpu", t("CPU and memory"), &summary);
    layout::build_separator(&hardware);
    shortcut(&hardware, BuiltinId::Devices, "devices", t("Graphics"), &graphics());
    layout::build_separator(&hardware);
    let secs = sys::uptime() / sys::tick_hz().max(1);
    layout::build_info_row(&hardware, t("Uptime"), &duration(secs as u64 / 60), false);

    parent.add(&panel);
    panel.id()
}

/// Without seconds, because the page does not count on.
fn duration(minutes: u64) -> String {
    let (days, hours, minutes) = (minutes / 1440, minutes / 60 % 24, minutes % 60);
    match (days, hours) {
        (0, 0) => format!("{minutes} min"),
        (0, _) => format!("{hours} h {minutes} min"),
        _ => format!("{days} {}, {hours} h", t(if days == 1 { "day" } else { "days" })),
    }
}

/// Cards that have really worked with the driver of their maker, otherwise what
/// shows the desktop
fn graphics() -> String {
    let cards = libdevices::at_work::all();
    let names: Vec<_> = cards.iter().filter(|c| c.done > 0).map(|c| c.name.as_str()).collect();
    if names.is_empty() { window::gpu_name() } else { names.join(", ") }
}

fn shortcut(card: &ui::Card, page: BuiltinId, icon: &'static str, name: &str, detail: &str) {
    let row = ui::View::new();
    row.set_dock(ui::DOCK_TOP);
    row.set_size(540, 46);
    row.set_margin(6, 1, 6, 1);
    if let Some(icon) = layout::symbol(icon, 22) {
        icon.set_dock(ui::DOCK_LEFT);
        icon.set_margin(14, 12, 12, 12);
        row.add(&icon);
    }
    if let Some(arrow) = layout::symbol("chevron-right", 16) {
        arrow.set_dock(ui::DOCK_RIGHT);
        arrow.set_margin(4, 15, 14, 15);
        row.add(&arrow);
    }
    let label = ui::Label::new(name);
    label.set_dock(ui::DOCK_LEFT);
    label.set_size(158, 20);
    label.set_margin(0, 13, 4, 13);
    label.set_font_size(14);
    label.set_text_color(layout::text());
    row.add(&label);
    let hint = ui::Label::new(detail);
    hint.set_dock(ui::DOCK_FILL);
    hint.set_margin(0, 14, 0, 12);
    hint.set_font_size(13);
    hint.set_text_color(layout::text_dim());
    hint.set_tooltip(detail);
    row.add(&hint);
    row.on_click_raw(open_shortcut, page as u64);
    card.add(&row);
}

extern "C" fn open_shortcut(_: u32, _: u32, key: u64) {
    if let Some(page) = crate::app().pages.iter().find(|p| p.id as u64 == key).map(|p| p.id) {
        crate::open_page(page);
    }
}
