// SPDX-License-Identifier: MIT
//! Send Enter and Space three times, with at least 300 ms between keys.
//! Pass "legacy" when the installed library predates set_pass_enter.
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

fn main() {
    let mut args = [0; 64];
    let legacy = process::args(&mut args).trim() == "legacy";
    if !ui::init() {
        process::exit(64);
    }
    let win = ui::Window::new("Radio keys", 100, 100, 320, 160);
    let radio = ui::RadioButton::new("Choice");
    radio.set_position(20, 20);
    radio.set_size(160, 30);
    radio.on_checked_changed(|event| {
        if event.checked {
            CHANGES.fetch_add(1, Relaxed);
        }
    });
    win.add(&radio);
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
    radio.focus();
    for step in 0..6 {
        if (step == 2 || step == 4) && radio.set_pass_enter(step == 2) == legacy {
            process::exit(66);
        }
        radio.set_state(0);
        CHANGES.store(0, Relaxed);
        ENTERS.store(0, Relaxed);
        RELEASE.store(0, Relaxed);
        while RELEASE.load(Relaxed) == 0 {
            pump(start);
        }
        let expected = if step % 2 == 0 { ui::KEY_ENTER } else { ui::KEY_SPACE };
        if RELEASE.load(Relaxed) != expected || !radio.has_focus() {
            process::exit(70 + step);
        }
        let pass = step == 2 && !legacy;
        if ENTERS.load(Relaxed) != pass as u32 || CHANGES.load(Relaxed) != (!pass) as u32
            || radio.get_state() != (!pass) as u32
        {
            process::exit(80 + step);
        }
    }
}
