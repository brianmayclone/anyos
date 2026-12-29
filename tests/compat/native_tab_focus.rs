// SPDX-License-Identifier: MIT
//! Build with build-native-window.sh tabfocus native_tab_focus.rs OUTPUT.
//! At each TAB_READY send Tab, Shift+Tab, Ctrl+Tab or Ctrl+Shift+Tab
//! according to the low two bits of the step number.
#![no_std]
#![no_main]

use anyos_std::{println, process, sys};
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use libanyui_client as ui;

anyos_std::entry!(main);

static WINDOW: AtomicU32 = AtomicU32::new(0);
static CONTROL: AtomicU32 = AtomicU32::new(0);
static RELEASE: AtomicU32 = AtomicU32::new(0);

fn observe(k: &ui::KeyEvent, count: &AtomicU32) {
    if k.keycode == ui::KEY_TAB {
        // A single event scores 4..=7. A second event always exceeds that range.
        let chord = k.shift() as u32 + 2 * k.ctrl() as u32;
        count.fetch_add(4 + chord, Relaxed);
    }
}

fn main() {
    if !ui::init() {
        process::exit(64);
    }
    let win = ui::Window::new("Tab focus", 100, 100, 320, 190);
    let first = ui::TextField::new();
    let second = ui::TextField::new();
    let third = ui::TextField::new();
    for (i, field) in [&first, &second, &third].iter().enumerate() {
        field.set_position(12, 12 + i as i32 * 42);
        field.set_size(290, 32);
        win.add(*field);
    }
    let canvas = ui::Canvas::new(290, 32);
    canvas.set_position(12, 138);
    canvas.set_console_input();
    win.add(&canvas);
    second.on_key_down(|k| observe(&k, &CONTROL));
    canvas.on_key_down(|k| observe(&k, &CONTROL));
    win.on_key_down(|k| observe(&k, &WINDOW));
    win.on_key_up(|k| {
        if k.keycode == ui::KEY_TAB {
            RELEASE.store(1, Relaxed);
        }
    });
    let start = sys::uptime_ms();
    while sys::uptime_ms().wrapping_sub(start) < 750 {
        ui::run_once();
        process::sleep(5);
    }
    let mut failures = 0;
    for step in 0..12 {
        if step == 4 && !second.set_capture_tab(true) {
            process::exit(65);
        }
        if step < 8 {
            second.focus();
        } else {
            canvas.focus();
        }
        WINDOW.store(0, Relaxed);
        CONTROL.store(0, Relaxed);
        RELEASE.store(0, Relaxed);
        println!("TAB_READY {}", step);
        while RELEASE.load(Relaxed) == 0 {
            if !ui::run_once() || sys::uptime_ms().wrapping_sub(start) > 40000 {
                process::exit(66);
            }
            process::sleep(5);
        }
        let chord = step % 4;
        let focus = match step {
            0 => third.has_focus(),
            1 => first.has_focus(),
            2..=7 => second.has_focus(),
            _ => canvas.has_focus(),
        };
        let captured = matches!(step, 4 | 5);
        let window = WINDOW.load(Relaxed);
        let control = CONTROL.load(Relaxed);
        println!("TAB_RESULT {} {} {} {}", step, focus, window, control);
        if !focus
            || window != (4 + chord) * (!captured as u32)
            || control != (4 + chord) * ((captured || step >= 8) as u32)
        {
            failures += 1;
        }
    }
    process::exit(failures);
}
