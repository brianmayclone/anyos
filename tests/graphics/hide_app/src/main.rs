//! Native hide/show probe. Run `hideapp restart` after the hidden process exits.
//! With `hideapp tray`, click the purple status icon after HIDDEN.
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
            println!("HIDEAPP FAIL closed early");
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

fn wait_for_click(icon: &ui::TrayIcon) -> Option<()> {
    let clicked = alloc::rc::Rc::new(core::cell::Cell::new(false));
    let signal = clicked.clone();
    icon.on_click(move || signal.set(true));
    phase("HIDDEN", 0)?;
    let start = sys::uptime_ms();
    while !clicked.get() {
        if sys::uptime_ms().wrapping_sub(start) >= 15_000 {
            println!("HIDEAPP FAIL tray timeout");
            return None;
        }
        pump(10)?;
    }
    println!("HIDEAPP CLICK");
    Some(())
}

fn probe(mode: &str) -> Option<()> {
    let tid = process::getpid();
    let channel = ipc::evt_chan_create("compositor");
    let send = |cmd| ipc::evt_chan_emit(channel, &[cmd, tid, 0, 0, 0]);
    println!("HIDEAPP START tid={}", tid);
    let a = window("Hide A", 48, 90, 0xffe62983);
    let tray = (mode == "tray").then(|| ui::TrayIcon::new(1, &[0xffaa44ff; 256]));
    phase("A", 3000)?;
    if mode == "restart" {
        a.minimize();
        phase("MINIMIZED", 2000)?;
        send(CMD_HIDE_BY_TID);
        pump(600)?;
        send(CMD_FOCUS_BY_TID);
        return phase("ONLY", 2000);
    }
    send(CMD_HIDE_BY_TID);
    if let Some(icon) = tray {
        wait_for_click(&icon)?;
        a.move_to(112, 300);
        phase("MOVED", 4000)?;
        let _b = window("Hide B", 600, 110, 0xff17cc92);
        phase("B", 4000)?;
        send(CMD_FOCUS_BY_TID);
        return phase("FOCUS", 4000);
    }
    phase("HIDDEN", 4000)?;
    let b = window("Hide B", 600, 110, 0xff17cc92);
    phase("B", 4000)?;
    a.move_to(112, 300);
    phase("MOVED", 4000)?;
    b.set_modal(&a);
    phase("MODAL", 4000)?;
    b.set_maximized(true);
    phase("MAX", 4000)?;
    // Run only on a fresh test desktop. Both changes replace client surfaces.
    for (scale, name) in [(125, "SCALED"), (100, "RESET")] {
        ui::theme::set_scale_factor(scale);
        pump(800)?;
        if ui::theme::get_scale_factor() != scale {
            println!("HIDEAPP FAIL scale");
            return None;
        }
        phase(name, 4000)?;
    }
    send(CMD_FOCUS_BY_TID);
    phase("FOCUS", 4000)?;
    b.set_maximized(false);
    phase("RESTORE", 4000)?;
    send(CMD_HIDE_BY_TID);
    phase("REHIDE", 2000)?;
    send(CMD_FOCUS_BY_TID);
    pump(800)?;
    b.minimize();
    phase("BLOCKED", 4000)?;
    phase("CLICKOWNER", 3000)?;
    b.minimize();
    pump(800)?;
    send(CMD_HIDE_BY_TID);
    pump(800)?;
    a.on_key_down(|_| println!("HIDEAPP OWNER"));
    b.on_key_down(|_| println!("HIDEAPP DIALOG"));
    send(CMD_FOCUS_BY_TID);
    phase("PARENT", 4000)?;
    send(CMD_HIDE_BY_TID);
    pump(800)
}

// Let the host put the keyboard in an embedded child before hiding its parent.
fn timed_hide(tid: u32) {
    let channel = ipc::evt_chan_create("compositor");
    println!("HIDEAPP READY");
    process::sleep(6000);
    ipc::evt_chan_emit(channel, &[CMD_HIDE_BY_TID, tid, 0, 0, 0]);
    process::sleep(900);
    println!("HIDEAPP AWAY");
    process::sleep(6500);
    ipc::evt_chan_emit(channel, &[CMD_FOCUS_BY_TID, tid, 0, 0, 0]);
    process::sleep(900);
    println!("HIDEAPP BACK");
}

fn main() {
    let mut args = [0; 128];
    let mut words = process::args(&mut args).split_ascii_whitespace();
    let mode = words.next().unwrap_or("");
    if mode == "later" {
        return timed_hide(words.next().unwrap().parse().unwrap());
    }
    if !ui::init() {
        println!("HIDEAPP FAIL init");
        process::exit(1);
    }
    let result = probe(mode);
    ui::shutdown();
    if result.is_none() {
        process::exit(1);
    }
    println!("HIDEAPP DONE");
}
