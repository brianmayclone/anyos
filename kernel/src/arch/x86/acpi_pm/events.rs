// SPDX-License-Identifier: MIT
//! Events of the firmware on their way to the desktop: buttons, lid, power
//! adapter and special keys. `drivers/platform/acpi_events.h` recognizes them.
use super::watch;
use crate::{
    arch::x86::{ioapic, irq, pit},
    fs::vfs,
    sync::spinlock::Spinlock,
    task::scheduler,
};
use alloc::collections::VecDeque;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

/// Numbers of `acpi_events.h`. The desktop gets them unchanged.
pub(crate) const POWER_BUTTON: u32 = 1;
pub(crate) const SLEEP_BUTTON: u32 = 2;
pub(crate) const LID: u32 = 3;
const ADAPTER: u32 = 4;
const BATTERY: u32 = 5;
const BRIGHTNESS_UP: u32 = 6;
const BRIGHTNESS_DOWN: u32 = 7;
const WIRELESS: u32 = 9;
const UNKNOWN: u32 = 18;
/// Only for the kernel
const SPEEDS: u32 = 19;

extern "C" {
    fn anyos_sci() -> u32;
    fn anyos_run_work() -> u32;
    fn anyos_events_start() -> u32;
    fn anyos_events_summary() -> u32;
    fn anyos_lid_state() -> u32;
}

static WAITING: Spinlock<VecDeque<(u32, u32)>> = Spinlock::new(VecDeque::new());
/// The power sources changed: do not wait for the next sample.
static SAMPLE: AtomicBool = AtomicBool::new(false);
/// The firmware allows other speeds than before.
static LIMIT: AtomicBool = AtomicBool::new(false);
static PENDING: AtomicBool = AtomicBool::new(false);
static WORKER: AtomicU32 = AtomicU32::new(0);
static LID_STATE: AtomicU32 = AtomicU32::new(0);
/// The last brightness or radio key and its time. Some computers report one
/// press in two ways.
static LAST_KEY: Spinlock<(u32, u64)> = Spinlock::new((0, 0));
/// The same for the power button. Without this, the second report would count
/// as a press of its own after the first one has woken the computer.
static LAST_POWER: AtomicU64 = AtomicU64::new(0);
pub(crate) fn repeated(last: &AtomicU64, now: u64) -> bool {
    let now = now.max(1);
    let before = last.swap(now, Ordering::AcqRel);
    before != 0 && now.saturating_sub(before) < 100
}

pub(crate) fn wake() {
    anyos_power_wake();
}
pub(super) fn worker() -> u32 {
    WORKER.load(Ordering::Acquire)
}
/// Does the power worker carry out requests?
pub(crate) fn ready() -> bool {
    READY.load(Ordering::Acquire)
}
static READY: AtomicBool = AtomicBool::new(false);
#[no_mangle]
extern "C" fn anyos_power_wake() {
    PENDING.store(true, Ordering::Release);
    let tid = WORKER.load(Ordering::Acquire);
    if tid != 0 && !scheduler::try_wake_thread(tid) {
        scheduler::deferred_wake(tid);
    }
}
fn interrupt(_: u8) {
    watch::WATCH.interrupt(unsafe { anyos_sci() } != 0);
}
#[no_mangle]
extern "C" fn anyos_connect_sci() {
    let line = super::get_fadt().map_or(9, |f| f.sci_interrupt);
    if line >= 16 || !irq::register_irq(line as u8, interrupt) {
        crate::serial_println!("[ACPI] event interrupt {} is not usable", line);
        return;
    }
    ioapic::level_if_default(line as u8);
    ioapic::unmask_irq(line as u8);
}
#[no_mangle]
extern "C" fn anyos_ec_query() -> u32 {
    let answer = super::acpi_ec::query(&mut super::EcPorts);
    watch::WATCH.answer(answer, pit::real_ms_since_boot());
    match answer {
        super::acpi_ec::Answer::Event(number) => number.into(),
        _ => 0,
    }
}
#[no_mangle]
extern "C" fn anyos_firmware_key(scancode: u32) {
    for release in [0, 0x80] {
        crate::drivers::input::keyboard::handle_key(scancode as u8 | release, scancode & 0x100 != 0);
    }
}
#[no_mangle]
pub(crate) extern "C" fn anyos_power_event(kind: u32, value: u32) {
    if kind == POWER_BUTTON && repeated(&LAST_POWER, pit::elapsed_100ns() / 10_000) {
        return;
    }
    let wakes = match kind {
        POWER_BUTTON | SLEEP_BUTTON => true,
        LID => value != 0,
        ADAPTER | BATTERY | UNKNOWN | SPEEDS => false,
        _ => true,
    };
    if wakes && super::sleep::wake() && kind != LID {
        return;
    }
    // Firmware may report the button that woke the computer only afterwards.
    if matches!(kind, POWER_BUTTON | SLEEP_BUTTON) && super::sleep::just_ended() {
        return;
    }
    match kind {
        ADAPTER | BATTERY => return SAMPLE.store(true, Ordering::Release),
        SPEEDS => return LIMIT.store(true, Ordering::Release),
        BRIGHTNESS_UP | BRIGHTNESS_DOWN | WIRELESS => {
            let now = pit::elapsed_100ns() / 10_000;
            let before = core::mem::replace(&mut *LAST_KEY.lock(), (kind, now));
            if before.0 == kind && now.wrapping_sub(before.1) < 40 {
                return;
            }
        }
        LID => LID_STATE.store(value + 1, Ordering::Release),
        POWER_BUTTON if nobody_listens() || nobody_sees() => {
            static ONCE: AtomicBool = AtomicBool::new(false);
            if !ONCE.swap(true, Ordering::AcqRel) && scheduler::spawn(turn_off, 100, "power-button") == 0 {
                ONCE.store(false, Ordering::Release);
            }
            return;
        }
        UNKNOWN => crate::serial_verbose_println!("[ACPI] key {:#x} has no meaning here", value),
        _ => {}
    }
    push(kind, value);
}

/// The desktop decides what a button does. Without one for a minute, because
/// it never started or did not come back, the button still has to work.
fn nobody_listens() -> bool {
    use crate::syscall::handlers::{COMPOSITOR_TID, DESKTOP_GONE_MS};
    let now = pit::real_ms_since_boot();
    alone(COMPOSITOR_TID.load(Ordering::Acquire), DESKTOP_GONE_MS.load(Ordering::Acquire), now)
}
/// The menu that the desktop opens is of no use on a dark screen.
fn nobody_sees() -> bool {
    #[cfg(not(test))]
    return crate::drivers::nt::button_turns_off();
    #[cfg(test)]
    false
}
pub(crate) fn alone(desktop: u32, gone: u64, now: u64) -> bool {
    desktop == 0 && now.saturating_sub(gone) >= 60_000
}
/// Needs a thread of its own: the power worker prepares the firmware for it.
extern "C" fn turn_off() {
    crate::serial_println!("[ACPI] power button without a desktop or a picture");
    crate::syscall::handlers::sys_shutdown(0);
}
pub(crate) fn push(kind: u32, value: u32) {
    {
        let mut waiting = WAITING.lock();
        if waiting.len() < 32 {
            waiting.push_back((kind, value));
        }
    }
    crate::syscall::handlers::wake_compositor_if_blocked();
}
/// Next event for the desktop
pub(crate) fn take() -> Option<(u32, u32)> {
    WAITING.lock().pop_front()
}
/// 0 without a lid, 1 closed, 2 open
pub(crate) fn lid() -> u32 {
    LID_STATE.load(Ordering::Acquire)
}

/// Firmware that stops the computer must not do so at every start. After two
/// starts that did not last, one runs without events.
const STARTS: &str = "/System/acpi.starts";
fn safe_to_start() -> bool {
    let failed = vfs::read_file_to_vec(STARTS).map_or(0, |b| b.len());
    if failed >= 2 {
        let _ = vfs::delete(STARTS);
        return false;
    }
    let Ok(fd) = vfs::open(STARTS, crate::fs::file::FileFlags::CREATE_WRITE) else {
        return true; // installer media
    };
    let _ = vfs::write(fd, &b"xx"[..failed + 1]);
    let _ = vfs::close(fd);
    vfs::sync_all();
    true
}
/// True if the firmware has a namespace that stays loaded for events.
pub(crate) fn wanted() -> bool {
    super::get_fadt().is_some_and(|f| f.pm1a_cnt_blk != 0) && !OFF.load(Ordering::Relaxed)
}
/// Set by `acpi=basic` at the boot prompt
pub(crate) static OFF: AtomicBool = AtomicBool::new(false);

/// Methods of the firmware may use the registers of the computer.
static METHODS: AtomicBool = AtomicBool::new(false);
pub(crate) fn methods() -> bool {
    METHODS.load(Ordering::Acquire)
}

/// Called by the power worker before it connects the embedded controller. That
/// runs `_REG` once, which tells the controller about the system. On some
/// notebooks it writes to registers, so they have to be within reach by then.
pub(super) fn allow_methods() {
    if !wanted() {
        return;
    }
    if !safe_to_start() {
        crate::serial_println!("[ACPI] events left out once after two failed starts");
        return;
    }
    METHODS.store(true, Ordering::Release);
}

/// Called by the power worker once the namespace belongs to it.
pub(super) fn start() -> bool {
    WORKER.store(scheduler::current_tid(), Ordering::Release);
    READY.store(true, Ordering::Release);
    if !methods() {
        return false;
    }
    let started = unsafe { anyos_events_start() } != 0;
    let (found, lid) = unsafe { (anyos_events_summary(), anyos_lid_state()) };
    LID_STATE.store(lid, Ordering::Release);
    super::backlight::start();
    if started && found >> 4 & 1 != 0 {
        crate::boot::repeat_legacy_input();
    }
    crate::serial_println!(
        "[ACPI] events {}: lid={} keys={} Intel={} WMI={} own={} controller={} brightness levels={}",
        if started { "on" } else { "unavailable" },
        ["none", "closed", "open"][lid.min(2) as usize],
        ["none", "ThinkPad", "IdeaPad", "both"][(found >> 1 & 3) as usize],
        ["none", "event filter", "buttons", "both"][(found >> 5 & 3) as usize],
        found >> 7 & 1,
        found >> 16 & 1,
        found >> 4 & 1,
        found >> 8 & 0xff,
    );
    started
}
/// Carry out what the firmware and the desktop asked for.
pub(super) fn run() {
    PENDING.store(false, Ordering::Release);
    unsafe { anyos_run_work() };
    watch::round();
    super::methods::work();
    super::backlight::work();
}
/// Run what came in and sleep until something new happens or `ms` are over.
/// Returns early when the power sources have changed.
pub(super) fn wait(ms: u32) {
    let end = pit::get_ticks().wrapping_add(pit::TICK_HZ * ms / 1000);
    loop {
        run();
        super::sleep::work();
        if LIMIT.swap(false, Ordering::AcqRel) {
            crate::arch::x86::power::read_firmware_limit();
        }
        if SAMPLE.swap(false, Ordering::AcqRel) {
            // Controllers report a change a little before their values.
            scheduler::sleep_until(pit::get_ticks().wrapping_add(pit::TICK_HZ / 4));
            return;
        }
        if end.wrapping_sub(pit::get_ticks()) as i32 <= 0 {
            return;
        }
        if !PENDING.load(Ordering::Acquire) {
            scheduler::sleep_until(end);
        }
    }
}
/// An orderly restart soon after the start is no failure.
pub(crate) fn leaving() {
    let _ = vfs::delete(STARTS);
}
/// This start has lasted.
pub(super) fn settled() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if pit::elapsed_100ns() > 30 * 10_000_000 && !DONE.swap(true, Ordering::AcqRel) {
        let _internal = vfs::enter::Internal::begin();
        let _ = vfs::delete(STARTS);
    }
}
