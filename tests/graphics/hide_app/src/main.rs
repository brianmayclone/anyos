//! Native hide/show probe. Run `hideapp restart` after the hidden process exits.
#![no_std]
#![no_main]

use anyos_std::{ipc, println, process, sys};
use libanyui_client as ui;

anyos_std::entry!(main);

const CMD_HIDE_BY_TID: u32 = 0x1014;
const CMD_FOCUS_BY_TID: u32 = 0x100A;

fn window(title: &str, x: i32, y: i32, color: u32) -> ui::Window {
    let win = ui::Window::new(title, x, y, 280, 180);
    win.set_color(color);
    win.set_visible(true);
    win
}

fn pump(ms: u32) -> Option<()> {
    let start = sys::uptime_ms();
    while sys::uptime_ms().wrapping_sub(start) < ms {
        if !ui::run_once() {
            return None;
        }
        process::sleep(10);
    }
    Some(())
}

// Let the compositor finish the transition before the host samples the screen.
fn phase(name: &str, ms: u32) -> Option<()> {
    pump(500)?;
    println!("HIDEAPP {}", name);
    pump(ms)
}

fn probe(restart: bool) -> Option<()> {
    let tid = process::getpid();
    let channel = ipc::evt_chan_create("compositor");
    let send = |cmd| ipc::evt_chan_emit(channel, &[cmd, tid, 0, 0, 0]);
    println!("HIDEAPP START tid={}", tid);
    let a = window("Hide A", 48, 90, 0xffe62983);
    if restart {
        return phase("A", 2000);
    }
    phase("A", 4000)?;
    send(CMD_HIDE_BY_TID);
    phase("HIDDEN", 4000)?;
    let b = window("Hide B", 600, 110, 0xff17cc92);
    phase("B", 4000)?;
    a.move_to(112, 300);
    phase("MOVED", 4000)?;
    b.set_modal(&a);
    phase("MODAL", 4000)?;
    b.set_maximized(true);
    phase("MAX", 4000)?;
    send(CMD_FOCUS_BY_TID);
    phase("FOCUS", 4000)?;
    b.set_maximized(false);
    phase("RESTORE", 4000)?;
    send(CMD_HIDE_BY_TID);
    phase("REHIDE", 2000)
}

fn main() {
    if !ui::init() {
        println!("HIDEAPP FAIL init");
        process::exit(1);
    }
    let mut args = [0; 128];
    let restart = process::args(&mut args).split_ascii_whitespace().any(|arg| arg == "restart");
    let result = probe(restart);
    ui::shutdown();
    if result.is_none() {
        println!("HIDEAPP FAIL closed early");
        process::exit(1);
    }
    println!("HIDEAPP DONE");
}
