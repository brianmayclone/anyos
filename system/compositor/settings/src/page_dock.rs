//! Live dock preferences, backed by the same per-user schema as the dock.
use alloc::format;
use anyos_std::i18n::t;
use libanyui_client as ui;
use ui::Widget;

use crate::layout;

#[path = "../../dock/src/settings.rs"]
mod preferences;

fn notify_dock(saved: bool) {
    if !saved {
        ui::show_notification(t("Dock"), t("Could not save your settings."), None, 3500);
        return;
    }
    let chan = anyos_std::ipc::evt_chan_create("dock");
    anyos_std::ipc::evt_chan_emit(chan, &[2, 0, 0, 0, 0]);
}

// ── Slider ↔ value mapping ─────────────────────────────────────────────────

/// Map slider value (0–100) to icon size (20–128).
fn slider_to_icon_size(v: u32) -> u32 {
    20 + v * 108 / 100
}

/// Map icon size (20–128) to slider value (0–100).
fn icon_size_to_slider(size: u32) -> u32 {
    if size <= 20 {
        return 0;
    }
    if size >= 128 {
        return 100;
    }
    (size - 20) * 100 / 108
}

/// Map slider value (0–100) to mag size (min_mag–128).
fn slider_to_mag_size(v: u32, icon_size: u32) -> u32 {
    let min_mag = (icon_size + 1).min(128);
    let range = 128u32.saturating_sub(min_mag);
    min_mag + v * range / 100
}

/// Map mag size to slider value (0–100).
fn mag_size_to_slider(mag_size: u32, icon_size: u32) -> u32 {
    let min_mag = (icon_size + 1).min(128);
    if mag_size <= min_mag {
        return 0;
    }
    if mag_size >= 128 {
        return 100;
    }
    let range = 128u32.saturating_sub(min_mag);
    if range == 0 {
        return 0;
    }
    (mag_size - min_mag) * 100 / range
}

fn slider_row(card: &ui::Card, title: &str, value: u32, position: u32, first: bool) -> (ui::Slider, u32) {
    let row = layout::build_setting_row(card, title, first);
    let label = ui::Label::new(&format!("{} px", value));
    label.set_dock(ui::DOCK_RIGHT);
    label.set_size(58, 20);
    label.set_margin(14, 12, 0, 12);
    label.set_text_color(layout::text_dim());
    row.add(&label);
    let slider = ui::Slider::new(position);
    slider.set_dock(ui::DOCK_FILL);
    slider.set_size(190, 24);
    slider.set_margin(196, 10, 0, 10);
    row.add(&slider);
    (slider, label.id())
}

fn hint_line(card: &ui::Card, text: &str) {
    let hint = ui::Label::new(text);
    hint.set_dock(ui::DOCK_TOP);
    hint.set_size(500, 20);
    hint.set_auto_size(true);
    hint.set_margin(20, 0, 20, 12);
    hint.set_text_color(layout::text_dim());
    hint.set_font_size(12);
    card.add(&hint);
}

pub fn build(parent: &ui::ScrollView) -> u32 {
    let panel = ui::View::new();
    panel.set_dock(ui::DOCK_TOP);
    panel.set_auto_size(true);
    panel.set_color(layout::bg());
    layout::build_page_header(&panel, t("Dock"), t("Changes take effect immediately."));
    let settings = preferences::load_dock_settings("settings");

    layout::section_title(&panel, t("Position and visibility"));
    let card = layout::build_auto_card(&panel);
    let row = layout::build_setting_row(&card, t("Screen edge"), true);
    let edges = format!("{}|{}|{}", t("Bottom"), t("Left"), t("Right"));
    let seg = ui::SegmentedControl::new(&edges);
    // Narrow enough to stay beside its label in a small window.
    seg.set_dock(ui::DOCK_RIGHT);
    seg.set_margin(8, 6, 0, 6);
    seg.set_size(204, 32);
    seg.set_state(settings.position);
    row.add(&seg);
    seg.on_active_changed(move |e| {
        notify_dock(preferences::schema("settings").write_i64("config/position", e.index as i64).is_ok());
    });
    layout::build_separator(&card);
    let row = layout::build_setting_row(&card, t("Auto-hide"), false);
    let toggle = layout::add_toggle_to_row(&row, settings.auto_hide);
    toggle.on_checked_changed(move |e| {
        notify_dock(preferences::schema("settings").write_bool("config/auto_hide", e.checked).is_ok());
    });
    hint_line(&card, t("Move the pointer to the screen edge to show the Dock."));

    layout::section_title(&panel, t("App launcher"));
    let card = layout::build_auto_card(&panel);
    let row = layout::build_setting_row(&card, t("Show in Dock"), true);
    let toggle = layout::add_toggle_to_row(&row, settings.launcher);
    toggle.on_checked_changed(move |e| {
        notify_dock(preferences::schema("settings").write_bool("config/launcher", e.checked).is_ok());
    });
    hint_line(&card, t("The Windows key always opens the launcher."));

    layout::section_title(&panel, t("Open windows"));
    let card = layout::build_auto_card(&panel);
    let row = layout::build_setting_row(&card, t("Group instances"), true);
    let toggle = layout::add_toggle_to_row(&row, settings.group_instances);
    toggle.on_checked_changed(move |e| {
        notify_dock(preferences::schema("settings").write_bool("config/group_instances", e.checked).is_ok());
    });
    hint_line(&card, t("From three open instances on, a program uses one icon. Click it to choose a window."));

    layout::section_title(&panel, t("Icons"));
    let icons = layout::build_auto_card(&panel);
    let (size, size_label) = slider_row(&icons, t("Icon size"), settings.icon_size,
        icon_size_to_slider(settings.icon_size), true);
    layout::build_separator(&icons);
    let row = layout::build_setting_row(&icons, t("Magnify on hover"), false);
    let magnify = layout::add_toggle_to_row(&row, settings.magnification);
    layout::build_separator(&icons);
    let (zoom, zoom_label) = slider_row(&icons, t("Maximum size"), settings.mag_size,
        mag_size_to_slider(settings.mag_size, settings.icon_size), false);
    let zoom_id = zoom.id();
    let size_id = size.id();
    let magnify_id = magnify.id();
    zoom.set_enabled(settings.magnification && settings.icon_size < 128);

    // Keep the relative zoom slider in sync while the lower limit changes.
    // Only the modified keys are written, avoiding a full schema reload on
    // every pointer sample and preserving unrelated preferences.
    size.on_value_changed(move |e| {
        let icon = slider_to_icon_size(e.value);
        let schema = preferences::schema("settings");
        let mag = schema.read_i64("config/mag_size").unwrap_or(settings.mag_size as i64);
        let maximum = mag.clamp((icon + 1).min(128) as i64, 128) as u32;
        let saved = schema.write_i64("config/icon_size", icon as i64).is_ok()
            && (maximum as i64 == mag || schema.write_i64("config/mag_size", maximum as i64).is_ok());
        ui::Control::from_id(size_label).set_text(&format!("{} px", icon));
        let zoom = ui::Control::from_id(zoom_id);
        zoom.set_state(mag_size_to_slider(maximum, icon));
        zoom.set_enabled(ui::Control::from_id(magnify_id).get_state() != 0 && icon < 128);
        ui::Control::from_id(zoom_label).set_text(&format!("{} px", maximum));
        notify_dock(saved);
    });
    magnify.on_checked_changed(move |e| {
        let icon = slider_to_icon_size(ui::Control::from_id(size_id).get_state());
        ui::Control::from_id(zoom_id).set_enabled(e.checked && icon < 128);
        notify_dock(preferences::schema("settings").write_bool("config/magnification", e.checked).is_ok());
    });
    zoom.on_value_changed(move |e| {
        let icon = slider_to_icon_size(ui::Control::from_id(size_id).get_state());
        let maximum = slider_to_mag_size(e.value, icon);
        ui::Control::from_id(zoom_label).set_text(&format!("{} px", maximum));
        notify_dock(preferences::schema("settings").write_i64("config/mag_size", maximum as i64).is_ok());
    });

    parent.add(&panel);
    panel.id()
}
