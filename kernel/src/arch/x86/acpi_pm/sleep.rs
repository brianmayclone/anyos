// SPDX-License-Identifier: MIT
//! Sleep. Only the memory keeps its power (S3) if the firmware offers that and
//! every device in use can be brought back. Otherwise the devices stay on:
//! applications stand still, the display is dark and the CPU remains in its
//! deepest idle state. The power worker carries it out.
use super::{backlight, deep, events};
use crate::{
    arch::x86::{pit, power::quiet},
    drivers::input::{keyboard, mouse},
    task::scheduler::{self, frost},
};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

/// Desktop only: the computer woke up. The value is its rest in seconds.
const WOKE: u32 = 33;

static REQUESTED: AtomicBool = AtomicBool::new(false);
static ASLEEP: AtomicBool = AtomicBool::new(false);
static WOKEN: AtomicBool = AtomicBool::new(false);
/// Uptime in ms when the last rest ended
pub(crate) static ENDED: AtomicU64 = AtomicU64::new(0);
/// Did the last rest end less than a second ago?
pub(super) fn just_ended() -> bool {
    lately(ENDED.load(Ordering::Relaxed), pit::real_ms_since_boot())
}
pub(crate) fn lately(ended: u64, now: u64) -> bool {
    ended != 0 && now.saturating_sub(ended) < 1000
}

/// Settings of the user: actions in the first word, minutes in the second.
/// The desktop and the settings give them their meaning.
pub(crate) static POLICY: [core::sync::atomic::AtomicU32; 2] =
    [const { core::sync::atomic::AtomicU32::new(0) }; 2];

pub(crate) fn request() -> bool {
    if !events::ready() || ASLEEP.load(Ordering::Acquire) {
        return false;
    }
    // The key that ended the last rest must not start another one.
    if just_ended() {
        return false;
    }
    REQUESTED.store(true, Ordering::Release);
    events::wake();
    true
}
/// A key, a button or the lid. True if that ends the rest, and means no more.
pub(crate) fn wake() -> bool {
    if !ASLEEP.load(Ordering::Acquire) {
        return false;
    }
    WOKEN.store(true, Ordering::Release);
    events::wake();
    true
}

/// Did somebody wake the computer while it was still going to sleep? The lid
/// and the buttons wait for this thread to look at them.
pub(super) fn woken() -> bool {
    events::run();
    called()
}
/// The same without looking at new events. For the last moment, when only one
/// CPU runs, without interrupts, and nobody can call `wake` any more.
pub(crate) fn called() -> bool {
    WOKEN.load(Ordering::Acquire)
}

extern "C" {
    fn anyos_sleep_prepare(state: u32) -> u32;
    fn anyos_sleep_enter(state: u32) -> u32;
}
/// Switching off: 1 the worker serves, 2 wanted, 3 prepared, 4 refused
static OFF: AtomicU32 = AtomicU32::new(0);
pub(super) fn serving() {
    OFF.store(1, Ordering::Release);
}
/// From then on the worker runs nothing more for others.
pub(super) fn switching_off() -> bool {
    OFF.load(Ordering::Acquire) > 1
}
/// The firmware prepares for switching off, for example its embedded
/// controller. While other threads still run, because it may take a while.
pub(crate) fn prepare_off() {
    if OFF.compare_exchange(1, 2, Ordering::AcqRel, Ordering::Relaxed).is_err() {
        return;
    }
    events::wake();
    let start = pit::real_ms_since_boot();
    while OFF.load(Ordering::Acquire) == 2 && pit::real_ms_since_boot().saturating_sub(start) < 4000 {
        scheduler::sleep_until(pit::get_ticks().wrapping_add(pit::TICK_HZ / 100));
    }
    crate::serial_println!(
        "kernel: firmware {} for power off",
        if OFF.load(Ordering::Acquire) == 3 { "prepared" } else { "did not prepare" }
    );
}
/// Clears what would wake the computer again and switches it off. Returns if
/// that is not possible. Interrupts are off and no other CPU runs.
pub(super) fn off() {
    if OFF.load(Ordering::Acquire) == 3 {
        unsafe { anyos_sleep_enter(5) };
    }
}

/// On the power worker
pub(super) fn work() {
    if OFF.load(Ordering::Acquire) == 2 {
        let done = unsafe { anyos_sleep_prepare(5) } != 0;
        OFF.store(if done { 3 } else { 4 }, Ordering::Release);
        // Nothing of the firmware runs after this.
        loop {
            scheduler::sleep_until(pit::get_ticks().wrapping_add(pit::TICK_HZ * 60));
        }
    }
    if !REQUESTED.swap(false, Ordering::AcqRel) {
        return;
    }
    let start = pit::real_ms_since_boot();
    crate::serial_println!("[sleep] going to sleep");
    WOKEN.store(false, Ordering::Release);
    ASLEEP.store(true, Ordering::Release);
    backlight::dark(true);
    frost::freeze(1);
    // Calls under way end first. Some never do, for example while a server
    // waits for a connection.
    let mut calm = 0;
    while calm < 5 && pit::real_ms_since_boot().saturating_sub(start) < 1000 {
        scheduler::sleep_until(pit::get_ticks().wrapping_add(pit::TICK_HZ / 50));
        // A graphics driver may wait for the firmware.
        super::methods::work();
        calm = if frost::moving() { 0 } else { calm + 1 };
    }
    // Before timers of applications stop: one of them may sleep in a call
    // that holds a file system. While they still write, this takes seconds.
    crate::fs::vfs::sync_all();
    if deep::sleep() {
        return woke(start);
    }
    frost::freeze(2);
    quiet::set(true);
    let mut checked = pit::real_ms_since_boot();
    while !WOKEN.load(Ordering::Acquire) {
        events::run();
        // The desktop shuts down in time if the battery runs out.
        let now = pit::real_ms_since_boot();
        if now.saturating_sub(checked) >= 60_000 {
            checked = now;
            super::sample(super::DYNAMIC.load(Ordering::Relaxed));
            if super::power_sources().is_some_and(|p| super::battery::exhausted(p)) {
                crate::serial_println!("[sleep] battery almost empty");
                break;
            }
        }
        if !WOKEN.load(Ordering::Acquire) {
            scheduler::sleep_until(pit::get_ticks().wrapping_add(pit::TICK_HZ * 5));
        }
    }
    quiet::set(false);
    woke(start);
}

fn woke(start: u64) {
    // The last reading may be old. Applications expect a current one.
    super::sample(super::DYNAMIC.load(Ordering::Relaxed));
    crate::arch::x86::power::read_firmware_limit();
    // What was pressed to wake it is not meant for an application.
    while keyboard::read_event().is_some() {}
    while mouse::read_event().is_some() {}
    let now = pit::real_ms_since_boot();
    ENDED.store(now, Ordering::Relaxed);
    // The uptime knows rests of less than a day only.
    crate::drivers::rtc::follow();
    ASLEEP.store(false, Ordering::Release);
    frost::freeze(0);
    backlight::dark(false);
    crate::serial_println!("[sleep] awake after {} ms", now.saturating_sub(start));
    events::push(WOKE, (now.saturating_sub(start) / 1000) as u32);
}
