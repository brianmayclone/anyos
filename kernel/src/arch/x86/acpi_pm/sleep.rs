// SPDX-License-Identifier: MIT
//! Sleep with the memory and devices powered: applications stand still, the
//! display is dark and the CPU stays in its deepest idle state. Every computer
//! can do this. The power worker carries it out.
use super::{backlight, events};
use crate::{
    arch::x86::{pit, power::quiet},
    drivers::input::{keyboard, mouse},
    task::scheduler::{self, frost},
};
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Desktop only: the computer woke up. The value is its rest in seconds.
const WOKE: u32 = 33;

static REQUESTED: AtomicBool = AtomicBool::new(false);
static ASLEEP: AtomicBool = AtomicBool::new(false);
static WOKEN: AtomicBool = AtomicBool::new(false);
/// Uptime in ms when the last rest ended
static ENDED: AtomicU64 = AtomicU64::new(0);

/// Settings of the user: actions in the first word, minutes in the second.
/// The desktop and the settings give them their meaning.
pub(crate) static POLICY: [core::sync::atomic::AtomicU32; 2] =
    [const { core::sync::atomic::AtomicU32::new(0) }; 2];

pub(crate) fn request() -> bool {
    if !events::ready() || ASLEEP.load(Ordering::Acquire) {
        return false;
    }
    // The key that ended the last rest must not start another one.
    if ENDED.load(Ordering::Relaxed) != 0
        && pit::real_ms_since_boot().saturating_sub(ENDED.load(Ordering::Relaxed)) < 1000
    {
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

/// On the power worker
pub(super) fn work() {
    if !REQUESTED.swap(false, Ordering::AcqRel) {
        return;
    }
    let start = pit::real_ms_since_boot();
    crate::serial_println!("[sleep] going to sleep");
    crate::fs::vfs::sync_all();
    WOKEN.store(false, Ordering::Release);
    ASLEEP.store(true, Ordering::Release);
    backlight::dark(true);
    frost::freeze(1);
    scheduler::sleep_until(pit::get_ticks().wrapping_add(pit::TICK_HZ / 4));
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
    // The last reading may be old. Applications expect a current one.
    super::sample(super::DYNAMIC.load(Ordering::Relaxed));
    // What was pressed to wake it is not meant for an application.
    while keyboard::read_event().is_some() {}
    while mouse::read_event().is_some() {}
    let now = pit::real_ms_since_boot();
    ENDED.store(now, Ordering::Relaxed);
    ASLEEP.store(false, Ordering::Release);
    frost::freeze(0);
    backlight::dark(false);
    crate::serial_println!("[sleep] awake after {} ms", now.saturating_sub(start));
    events::push(WOKE, (now.saturating_sub(start) / 1000) as u32);
}
