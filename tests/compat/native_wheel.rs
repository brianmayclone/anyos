// SPDX-License-Identifier: MIT
//! Observe window events before any widget or application-level hit testing.
#![no_std]
#![no_main]

use anyos_std::{println, process, sys, ui::window};

anyos_std::entry!(main);

fn main() {
    let win = window::create("Wheel input order", 150, 180, 560, 360);
    if win == u32::MAX {
        process::exit(1);
    }
    window::fill_rect(win, 0, 0, 280, 360, 0xff617ea3);
    window::fill_rect(win, 280, 0, 280, 360, 0xff426953);
    window::draw_text(win, 24, 32, 0xffffffff, "Left");
    window::draw_text(win, 304, 32, 0xffffffff, "Right");
    window::present(win);
    println!("WHEELPROBE ready");
    let start = sys::uptime_ms();
    while sys::uptime_ms().wrapping_sub(start) < 30000 {
        let mut event = [0; 5];
        if window::get_event(win, &mut event) == 0 {
            process::sleep(5);
            continue;
        }
        match event[0] {
            window::EVENT_MOUSE_MOVE => println!("WHEELPROBE move {} {}", event[1] as i32, event[2] as i32),
            window::EVENT_MOUSE_SCROLL => println!("WHEELPROBE wheel {}", event[1] as i32),
            window::EVENT_MOUSE_DOWN | window::EVENT_MOUSE_UP => println!("WHEELPROBE button"),
            window::EVENT_WINDOW_CLOSE => {
                window::destroy(win);
                return;
            }
            _ => {}
        }
    }
    process::exit(2);
}
