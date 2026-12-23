// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Settings page: Mouse — pointer behaviour and ergonomics.
//!
//! Store mouse preferences in the current user's ConfD profile.
//! Cursor size still requires renderer support.

use alloc::format;
use alloc::string::String;
use anyos_std::i18n;
use libanyui_client as ui;
use libconf_schema::{manifest, RegistryScope, ServiceSchema};
use ui::Widget;

use crate::layout;

fn read_int(key: &str, default: i64) -> i64 {
    const SYSTEM: libconf_schema::RegistryManifest<'static> =
        manifest("system/compositor/input", RegistryScope::System, 1, &[], &[], &[]);
    libconf_schema::mouse_profile("settings").read_i64(key)
        .or_else(|| ServiceSchema::new("settings", &SYSTEM).read_i64(key))
        .unwrap_or(default)
}

fn write_int(key: &str, value: i64) -> bool {
    if let Err(err) = libconf_schema::mouse_profile("settings").write_i64(key, value) {
        anyos_std::println!("Settings: unable to save mouse preference {}: {:?}", key, err);
        return false;
    }
    // CMD_REFRESH_INPUT. The compositor reads the authenticated profile itself.
    anyos_std::ipc::evt_chan_emit(ui::get_compositor_channel(), &[0x103F, 0, 0, 0, 0]);
    true
}

// ── Phase-2 control ranges ──────────────────────────────────────────────────

const DOUBLE_CLICK_MIN: i64 = 100;
const DOUBLE_CLICK_MAX: i64 = 1000;
const DOUBLE_CLICK_STEP: i64 = 50;

const POINTER_SPEED_MIN: i64 = 25;
const POINTER_SPEED_MAX: i64 = 400;
const POINTER_SPEED_STEP: i64 = 25;

// Cursor sizes are an enum (small/medium/large) rather than a slider so
// the dropdown matches what the cursor-render path will eventually
// support. Index 0/1/2 in confd.
const CURSOR_SIZE_LABELS: &[&str] = &["Small", "Medium", "Large"];

// ── Live label state ────────────────────────────────────────────────────────
//
// Plus/minus buttons need to repaint the numeric value next to them.
// Stash the label control IDs after they're built so the click handlers
// can update them in place.

static mut DOUBLE_CLICK_LABEL_ID: u32 = 0;
static mut POINTER_SPEED_LABEL_ID: u32 = 0;
static mut CURSOR_SIZE_LABEL_ID: u32 = 0;

fn update_label(id: u32, text: &str) {
    if id != 0 {
        let ctrl = ui::Control::from_id(id);
        ctrl.set_text(text);
    }
}

// ── Build ───────────────────────────────────────────────────────────────────

pub fn build(parent: &ui::ScrollView) -> u32 {
    let _ = libconf_schema::mouse_profile("settings").register();
    let panel = ui::View::new();
    panel.set_dock(ui::DOCK_TOP);
    panel.set_auto_size(true);
    panel.set_color(layout::bg());

    layout::build_page_header(
        &panel,
        i18n::t("Mouse"),
        i18n::t("Pointer, scrolling and click behaviour"),
    );

    // ── Card 1: Wheel + buttons (Phase 1, live) ─────────────────────────
    let buttons_card = layout::build_auto_card(&panel);

    let natural_now = read_int("natural_scroll", 0) != 0;
    let nat_row = layout::build_setting_row(&buttons_card, i18n::t("Natural scrolling"), true);
    let nat_toggle = layout::add_toggle_to_row(&nat_row, natural_now);
    nat_toggle.on_checked_changed(|e| {
        write_int("natural_scroll", i64::from(e.checked));
    });

    layout::build_separator(&buttons_card);
    let left_now = read_int("left_handed", 0) != 0;
    let left_row =
        layout::build_setting_row(&buttons_card, i18n::t("Left-handed (swap buttons)"), false);
    let left_toggle = layout::add_toggle_to_row(&left_row, left_now);
    left_toggle.on_checked_changed(|e| {
        write_int("left_handed", i64::from(e.checked));
    });

    panel.add(&buttons_card);

    // ── Card 2: Double-click (Phase 2) ──────────────────────────────────
    let dbl_card = layout::build_auto_card(&panel);
    let dbl_now = read_int("double_click_ms", 400).clamp(DOUBLE_CLICK_MIN, DOUBLE_CLICK_MAX);

    let dbl_row = layout::build_setting_row(&dbl_card, i18n::t("Double-click speed"), true);
    build_int_stepper(
        &dbl_row,
        "double_click_ms",
        dbl_now,
        DOUBLE_CLICK_MIN,
        DOUBLE_CLICK_MAX,
        DOUBLE_CLICK_STEP,
        |v| format!("{} ms", v),
        unsafe { &raw mut DOUBLE_CLICK_LABEL_ID },
    );

    panel.add(&dbl_card);

    // ── Card 3: Pointer speed (Phase 2) ─────────────────────────────────
    let speed_card = layout::build_auto_card(&panel);
    let speed_now =
        read_int("pointer_speed", 100).clamp(POINTER_SPEED_MIN, POINTER_SPEED_MAX);

    let speed_row = layout::build_setting_row(&speed_card, i18n::t("Pointer speed"), true);
    build_int_stepper(
        &speed_row,
        "pointer_speed",
        speed_now,
        POINTER_SPEED_MIN,
        POINTER_SPEED_MAX,
        POINTER_SPEED_STEP,
        |v| format!("{} %", v),
        unsafe { &raw mut POINTER_SPEED_LABEL_ID },
    );

    panel.add(&speed_card);

    // ── Card 4: Cursor size (Phase 2) ───────────────────────────────────
    let cursor_card = layout::build_auto_card(&panel);
    let cursor_now =
        read_int("cursor_size", 1).clamp(0, (CURSOR_SIZE_LABELS.len() - 1) as i64);

    let cursor_row = layout::build_setting_row(&cursor_card, i18n::t("Cursor size"), true);
    build_int_stepper(
        &cursor_row,
        "cursor_size",
        cursor_now,
        0,
        (CURSOR_SIZE_LABELS.len() - 1) as i64,
        1,
        |v| String::from(i18n::t(CURSOR_SIZE_LABELS[v as usize])),
        unsafe { &raw mut CURSOR_SIZE_LABEL_ID },
    );

    panel.add(&cursor_card);

    parent.add(&panel);
    panel.id()
}

/// Build a [-] [value] [+] stepper control inside an existing setting
/// row. Persists each change to confd immediately so the compositor's
/// input cache can refresh immediately. The label is identified by
/// `label_slot` so the click handlers can repaint it in place.
fn build_int_stepper<F>(
    row: &ui::View,
    confd_key: &'static str,
    initial: i64,
    min: i64,
    max: i64,
    step: i64,
    formatter: F,
    label_slot: *mut u32,
) where
    F: Fn(i64) -> String + Copy + 'static,
{
    let btn_minus = ui::IconButton::new("−");
    btn_minus.set_dock(ui::DOCK_RIGHT);
    btn_minus.set_margin(6, 7, 0, 7);
    btn_minus.set_size(36, 30);
    let key_minus = confd_key;
    btn_minus.on_click(move |_| {
        let cur = read_int(key_minus, initial);
        let new_val = (cur - step).max(min);
        if new_val != cur && write_int(key_minus, new_val) {
            let id = unsafe { *label_slot };
            update_label(id, &formatter(new_val));
        }
    });

    let value_label = ui::Label::new(&formatter(initial));
    value_label.set_dock(ui::DOCK_RIGHT);
    value_label.set_margin(6, 12, 0, 12);
    value_label.set_size(80, 20);
    value_label.set_text_color(layout::text());
    value_label.set_font_size(13);
    value_label.set_text_align(ui::TEXT_ALIGN_CENTER);
    unsafe {
        *label_slot = value_label.id();
    }

    let btn_plus = ui::IconButton::new("+");
    btn_plus.set_dock(ui::DOCK_RIGHT);
    btn_plus.set_margin(6, 7, 0, 7);
    btn_plus.set_size(36, 30);
    let key_plus = confd_key;
    btn_plus.on_click(move |_| {
        let cur = read_int(key_plus, initial);
        let new_val = (cur + step).min(max);
        if new_val != cur && write_int(key_plus, new_val) {
            let id = unsafe { *label_slot };
            update_label(id, &formatter(new_val));
        }
    });
    row.add(&btn_plus);
    row.add(&value_label);
    row.add(&btn_minus);
}
