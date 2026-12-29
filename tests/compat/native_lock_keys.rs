// SPDX-License-Identifier: MIT
//! Send Num Lock twice, Scroll Lock twice, then K in a disposable guest.
#![no_std]
#![no_main]
use anyos_std::{kbd, process, sys};
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use libanyui_client as ui;
#[path = "../../bin/wxeui/src/keys.rs"]
mod keys;
anyos_std::entry!(main);

// Count only the two test keys. The upper half counts correct translations.
static NUM: AtomicU32 = AtomicU32::new(0);
static SCROLL: AtomicU32 = AtomicU32::new(0);
static DONE: AtomicU32 = AtomicU32::new(0);

fn observe(event: &ui::KeyEvent, down: bool) {
    let code = keys::virtual_key(event, kbd::get_layout());
    let (counter, expected) = match event.keycode {
        0x45 => (&NUM, 0x90),
        0x46 => (&SCROLL, 0x91),
        _ => {
            if !down && code == Some(0x4b) {
                DONE.store(1, Relaxed);
            }
            return;
        }
    };
    let step = if down { 1 } else { 256 };
    counter.fetch_add(step, Relaxed);
    if code == Some(expected) {
        counter.fetch_add(step << 16, Relaxed);
    }
}

fn main() {
    if !ui::init() {
        process::exit(64);
    }
    let win = ui::Window::new("Lock keys", 100, 100, 320, 180);
    win.on_key_down(|k| observe(k, true));
    win.on_key_up(|k| observe(k, false));
    let start = sys::uptime_ms();
    while DONE.load(Relaxed) == 0 {
        if !ui::run_once() || sys::uptime_ms().wrapping_sub(start) > 20000 {
            process::exit(65);
        }
        process::sleep(5);
    }
    if NUM.load(Relaxed) != 0x02020202 {
        process::exit(66);
    }
    let count = SCROLL.load(Relaxed);
    if count == 0 {
        process::exit(80);
    }
    if count == 0x0202 {
        process::exit(81);
    }
    let mut result = 0;
    for i in 0..4 {
        if (count >> (8 * i)) & 255 != 2 {
            result |= 1 << i;
        }
    }
    process::exit(result);
}
