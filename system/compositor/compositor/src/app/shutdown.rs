//! Shutdown and restart handling.

use anyos_std::println;
use anyos_std::process;
use anyos_std::sys;
use anyos_std::Vec;

use crate::desktop::{farewell::Farewell, Desktop};
use crate::render::{acquire_lock, desktop_ref, release_lock, signal_render};

const FADE_MS: u32 = 280;
const FRAME_MS: u32 = 16;
/// Twelve steps of the ring per second, as during the start
const RING_MS: u32 = 83;

static mut FAREWELL: Option<Farewell> = None;

fn with_screen(work: impl FnOnce(&mut Farewell, &mut Desktop)) {
    acquire_lock();
    if let Some(farewell) = unsafe { (*core::ptr::addr_of_mut!(FAREWELL)).as_mut() } {
        work(farewell, unsafe { desktop_ref() });
    }
    release_lock();
    signal_render();
}

/// Turns until the kernel stops this processor.
fn ring() {
    loop {
        with_screen(|farewell, desktop| farewell.turn(desktop));
        process::sleep(RING_MS);
    }
}

/// Cover the desktop before its windows disappear one by one.
fn cover(restart: bool) {
    anyos_std::i18n::init();
    let text = anyos_std::i18n::t(if restart { "Restarting…" } else { "Shutting down…" });
    acquire_lock();
    let desktop = unsafe { desktop_ref() };
    let animate = desktop.frame_budget.controls_enabled();
    let farewell = Farewell::new(desktop, text);
    unsafe { FAREWELL = Some(farewell) };
    release_lock();
    let start = anyos_std::sys::uptime_ms();
    loop {
        let age = anyos_std::sys::uptime_ms().wrapping_sub(start);
        let done = !animate || age >= FADE_MS;
        let opacity = if done { 255 } else { (age * 255 / FADE_MS) as u8 };
        with_screen(|farewell, desktop| farewell.show(desktop, opacity));
        if done {
            break;
        }
        process::sleep(FRAME_MS);
    }
    match process::Thread::spawn_with_stack(ring, 64 * 1024, "compositor/farewell") {
        // Dropping the handle would wait for a thread that never ends.
        Ok(thread) => core::mem::forget(thread),
        Err(_) => with_screen(|farewell, desktop| farewell.turn(desktop)),
    }
}

pub(crate) fn perform_shutdown(mode: u8, service_tids: &mut Vec<u32>) {
    let action = if mode == 2 { "restart" } else { "shutdown" };
    println!(
        "compositor: {} requested — terminating all processes...",
        action
    );

    cover(mode == 2);
    // A program that is on its way would appear after the others have ended.
    let since = sys::uptime_ms();
    while !super::disk::close() && sys::uptime_ms().wrapping_sub(since) < super::disk::PATIENCE_MS {
        process::sleep(10);
    }
    service_tids.extend(super::disk::leftovers());

    let mut tids_to_kill: Vec<u32>;
    {
        acquire_lock();
        let desktop = unsafe { desktop_ref() };
        tids_to_kill = Vec::with_capacity(desktop.windows.len() + desktop.app_subs.len());
        for win in &desktop.windows {
            if win.owner_tid != 0 && !tids_to_kill.contains(&win.owner_tid) {
                tids_to_kill.push(win.owner_tid);
            }
        }
        for &(tid, _) in &desktop.app_subs {
            if tid != 0 && !tids_to_kill.contains(&tid) {
                tids_to_kill.push(tid);
            }
        }
        release_lock();
    }

    for &tid in service_tids.iter() {
        if !tids_to_kill.contains(&tid) {
            tids_to_kill.push(tid);
        }
    }
    service_tids.clear();

    for &tid in &tids_to_kill {
        process::kill(tid);
    }
    process::sleep(300);

    {
        acquire_lock();
        let desktop = unsafe { desktop_ref() };
        let remaining: Vec<u32> = desktop.windows.iter().map(|w| w.id).collect();
        for id in remaining {
            desktop.destroy_window(id);
        }
        release_lock();
    }

    // One more frame, the kernel leaves it on the screen.
    process::sleep(100);
    println!("compositor: all processes terminated, invoking kernel {}...", action);
    process::power_off(mode == 2);
}
