// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Small shared dialogs: question with two buttons, time choice.

use alloc::string::String;
use anyos_std::format;
use libanyui_client as anyui;
use libanyui_client::Widget;

use crate::mail::rfc2822;
use crate::ui::style::{Kind, Pill};

fn t(s: &str) -> &str {
    anyos_std::i18n::t(s)
}

/// Modal question: `text`, a button `action` that runs `run`, and Cancel.
pub(crate) fn ask(title: &str, text: &str, action: &str, mut run: impl FnMut() + 'static) {
    let colors = crate::tc();
    let win = anyui::Window::new(title, -1, -1, 460, 190);
    win.set_color(colors.window_bg);
    win.set_modal(&crate::app().win);
    let v = anyui::View::new();
    v.set_dock(anyui::DOCK_FILL);
    v.set_color(colors.window_bg);
    win.add(&v);
    let l = anyui::Label::new(text);
    l.set_position(16, 14);
    l.set_size(428, 90);
    l.set_text_color(colors.text);
    v.add(&l);
    let ok = Pill::new(&v, 220, 120, 120, 32, action, Kind::Primary);
    let cancel = Pill::new(&v, 350, 120, 94, 32, t("Cancel"), Kind::Secondary);
    ok.on_click(move |_| {
        win.destroy();
        run();
    });
    cancel.on_click(move |_| win.destroy());
    win.on_close(|_| {});
}

/// Preset moments for "send later" and "snooze" (epoch of the local clock).
pub(crate) fn presets(now: i64) -> [i64; 4] {
    let day = now - now.rem_euclid(86400);
    let monday = day + (7 - rfc2822::weekday(now)) * 86400;
    [now + 3600, day + 86400 + 8 * 3600, day + 86400 + 13 * 3600, monday + 8 * 3600]
}

/// Item list matching [`presets`] plus a free choice.
pub(crate) fn preset_items() -> String {
    format!(
        "{}|{}|{}|{}|{}",
        t("In one hour"),
        t("Tomorrow morning (08:00)"),
        t("Tomorrow afternoon (13:00)"),
        t("Monday morning (08:00)"),
        t("At a specific time")
    )
}

/// Ask for a moment in the future; `done` gets the epoch value.
pub(crate) fn pick_time(title: &str, prompt: &str, action: &str, mut done: impl FnMut(i64) + 'static) {
    let colors = crate::tc();
    let now = crate::outbox::now();
    let presets = presets(now);
    let win = anyui::Window::new(title, -1, -1, 400, 210);
    win.set_color(colors.window_bg);
    win.set_modal(&crate::app().win);
    let v = anyui::View::new();
    v.set_dock(anyui::DOCK_FILL);
    v.set_color(colors.window_bg);
    win.add(&v);
    let l = anyui::Label::new(prompt);
    l.set_position(16, 16);
    l.set_size(360, 20);
    l.set_text_color(colors.text);
    v.add(&l);
    let choice = anyui::DropDown::new(&preset_items());
    choice.set_position(16, 44);
    choice.set_size(368, 26);
    choice.set_selected_index(1);
    v.add(&choice);
    let custom = anyui::TextField::new();
    custom.set_position(16, 80);
    custom.set_size(368, 26);
    custom.set_text(&rfc2822::from_epoch(now + 3600)[..16]);
    custom.set_placeholder("YYYY-MM-DD HH:MM");
    v.add(&custom);
    let ok = Pill::new(&v, 168, 130, 100, 32, action, Kind::Primary);
    let cancel = Pill::new(&v, 280, 130, 104, 32, t("Cancel"), Kind::Secondary);
    ok.on_click(move |_| {
        let sel = choice.selected_index() as usize;
        let at = if sel < presets.len() {
            presets[sel]
        } else {
            match rfc2822::epoch_secs(crate::get_field_text(&custom).trim()) {
                Some(e) => e,
                None => {
                    anyui::MessageBox::show(
                        anyui::MessageBoxType::Warning,
                        t("Please enter the time as YYYY-MM-DD HH:MM."),
                        Some("OK"),
                    );
                    return;
                }
            }
        };
        if at <= crate::outbox::now() {
            anyui::MessageBox::show(anyui::MessageBoxType::Warning, t("The time is in the past."), Some("OK"));
            return;
        }
        win.destroy();
        done(at);
    });
    cancel.on_click(move |_| win.destroy());
    win.on_close(|_| {});
}
