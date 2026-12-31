// SPDX-License-Identifier: MIT
//! Send Enter and Space three times, with at least 300 ms between keys.
//! Pass "legacy" when the installed library predates set_pass_enter and
//! "check" to test a check box instead of a radio button.
#![no_std]
#![no_main]

use anyos_std::{process, sys};
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use libanyui_client as ui;

anyos_std::entry!(main);

static CHANGES: AtomicU32 = AtomicU32::new(0);
static ENTERS: AtomicU32 = AtomicU32::new(0);
static RELEASE: AtomicU32 = AtomicU32::new(0);

fn pump(start: u32) {
    if !ui::run_once() || sys::uptime_ms().wrapping_sub(start) > 20000 {
        process::exit(65);
    }
    process::sleep(5);
}

fn changed(event: &ui::CheckedChangedEvent) {
    if event.checked {
        CHANGES.fetch_add(1, Relaxed);
    }
}

fn main() {
    let mut args = [0; 64];
    let args = process::args(&mut args);
    let legacy = args.split_whitespace().any(|a| a == "legacy");
    let check = args.split_whitespace().any(|a| a == "check");
    if !ui::init() {
        process::exit(64);
    }
    let win = ui::Window::new("Radio keys", 100, 100, 320, 160);
    let (radio, mark) = (ui::RadioButton::new("Choice"), ui::Checkbox::new("Mark"));
    radio.on_checked_changed(changed);
    mark.on_checked_changed(changed);
    let choice: ui::Control = if check { *mark } else { *radio };
    choice.set_position(20, 20);
    choice.set_size(160, 30);
    win.add(&choice);
    win.on_key_down(|k| {
        if k.keycode == ui::KEY_ENTER {
            ENTERS.fetch_add(1, Relaxed);
        }
    });
    win.on_key_up(|k| {
        if matches!(k.keycode, ui::KEY_SPACE | ui::KEY_ENTER) {
            RELEASE.store(k.keycode, Relaxed);
        }
    });
    let start = sys::uptime_ms();
    while sys::uptime_ms().wrapping_sub(start) < 750 {
        pump(start);
    }
    choice.focus();
    for step in 0..6 {
        if step == 2 || step == 4 {
            let set = if check { mark.set_pass_enter(step == 2) } else { radio.set_pass_enter(step == 2) };
            if set == legacy {
                process::exit(66);
            }
        }
        choice.set_state(0);
        CHANGES.store(0, Relaxed);
        ENTERS.store(0, Relaxed);
        RELEASE.store(0, Relaxed);
        while RELEASE.load(Relaxed) == 0 {
            pump(start);
        }
        let expected = if step % 2 == 0 { ui::KEY_ENTER } else { ui::KEY_SPACE };
        if RELEASE.load(Relaxed) != expected || !choice.has_focus() {
            process::exit(70 + step);
        }
        let pass = step == 2 && !legacy;
        if ENTERS.load(Relaxed) != pass as u32 || CHANGES.load(Relaxed) != (!pass) as u32
            || choice.get_state() != (!pass) as u32
        {
            process::exit(80 + step);
        }
    }
}
