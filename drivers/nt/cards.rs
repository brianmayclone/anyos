// SPDX-License-Identifier: MIT
//! Starts and stops the driver of a graphics card in the running system. The
//! desktop moves to it if the card shows it. A card without the desktop is
//! watched, because nobody would see that its driver hangs. Who may start is
//! decided by `libdevices`, see `attempts.rs` in libwindrivers.
use super::{
    choose, context, hardware_list, images, launch, packages, place, report, serves, unplugged, wddm, bound, DisplayPermit, Package, Place,
    PACKAGES, READY, REPORTS, REVISION, RUNNING,
};
use crate::{
    drivers::pci::{self, PciDevice},
    fs::vfs,
    sync::{
        mutex::{Mutex, MutexGuard},
        spinlock::Spinlock,
    },
    task::scheduler,
};
use alloc::{string::String, vec::Vec};
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// Held while a graphics card changes its driver
static DISPLAYS: Mutex<()> = Mutex::new(());
/// Cards whose driver stops them right now. That can take long, so it happens without
/// `DISPLAYS`: another card that hangs with the desktop must not wait for it.
static LEAVING: Spinlock<Vec<Place>> = Spinlock::new(Vec::new());
static RETIRED: Spinlock<Vec<PciDevice>> = Spinlock::new(Vec::new());
/// In a thread of its own, because the program that asked may end meanwhile.
extern "C" fn retire_card() {
    retire_next();
    scheduler::exit_current(0);
}
/// Called once for each card in `RETIRED`, no matter who takes which.
fn retire_next() {
    let job = RETIRED.lock().pop();
    if let Some(p) = job {
        retire(&p);
        forget_report(place(&p));
        LEAVING.lock().retain(|other| *other != place(&p));
    }
}
/// It was stopped on purpose, so nothing went wrong.
fn forget_report(at: Place) {
    REPORTS.lock().retain(|(other, _)| *other != at);
    REVISION.fetch_add(1, Ordering::Release);
}
/// `DISPLAYS` for a change of this card, once it is not stopping any more
pub(super) fn changes(at: Place) -> MutexGuard<'static, ()> {
    loop {
        let one = DISPLAYS.lock();
        if !LEAVING.lock().contains(&at) {
            return one;
        }
        drop(one);
        context::pause(10);
    }
}
/// Longer than any driver needs to start and to draw its first pictures
const START_MS: u32 = 120_000;
/// A driver whose thread stands still for this long hangs.
const STILL_MS: u32 = 10_000;
/// A driver may need this long to stop its card and to unload itself. That of a large
/// card took up to seven seconds although no program had used it. Whoever installs another
/// driver waits for this. One that is cut off leaves the card in the middle of something, so
/// the card is reset then: a real one drew right pictures with its next driver after that.
const LEAVE_MS: u32 = 12_000;

/// A driver that lost the picture twice within this time does not get a third start.
const AGAIN_MS: u64 = 60_000;
/// So many of these starts in one start of the computer
const AGAIN_MOST: u32 = 5;
/// Cards with a thread of an ended driver that did not come back. It may still use the
/// card some day, so no other driver gets it before the computer starts again.
static STUCK: Spinlock<Vec<Place>> = Spinlock::new(Vec::new());
pub(super) const HELD: &str = "stored, the last driver did not let go of this card, restart the computer";
pub(super) fn stuck(p: &PciDevice) -> bool {
    STUCK.lock().contains(&place(p))
}
/// No thread of an earlier driver of this card is left, also of one that crashed and that
/// nobody waited for.
pub(super) fn empty(p: &PciDevice) -> bool {
    while !stuck(p) {
        let Some(domain) = context::remains(place(p)) else { return true };
        emptied(p, Some(domain));
    }
    false
}
/// Wait for the threads of an ended driver. False if one stays.
fn emptied(p: &PciDevice, domain: Option<&'static context::Domain>) -> bool {
    if domain.is_none_or(context::end) {
        return true;
    }
    crate::serial_println!("NT display: a thread stays in the driver, the card stays out of use");
    STUCK.lock().push(place(p));
    pci::bus_master(p, false);
    false
}
/// Why no display driver can be used on this card, if so
fn unusable(p: &PciDevice) -> Option<&'static str> {
    if crate::boot::NO_DISPLAY_DRIVERS.load(Ordering::Relaxed) {
        return Some("stored, this start is without drivers of graphics cards");
    }
    if stuck(p) {
        return Some(HELD);
    }
    if wddm::desktop::on(p) {
        return (!wddm::may_start(p.vendor_id)).then_some("stored, anyOS cannot show the desktop with this driver yet");
    }
    // The firmware's picture cannot come back once a driver had the card.
    // If nobody knows whose it is, only a desktop on another card proves that.
    let elsewhere = hardware_list().iter().any(|q| q.class_code == 3 && place(q) != place(p) && wddm::desktop::on(q));
    let firmware = crate::drivers::framebuffer::carries(place(p), elsewhere);
    (firmware || bound(p)).then_some("stored, this card shows the picture in another way")
}
/// Name of a card that runs with the driver of its maker, and how much work of
/// programs it has done
pub(crate) fn at_work(at: Place) -> Option<(String, u64)> {
    let done = wddm::done(at)?;
    let text = super::status(at)?;
    Some((text.lines().next().unwrap_or_default().into(), done))
}
pub(crate) fn usable(at: Place) -> u32 {
    const NONE: u32 = (-19i32) as u32;
    const KEPT: u32 = (-38i32) as u32;
    let Some(p) = hardware_list().into_iter().find(|p| place(p) == at && p.class_code == 3) else { return NONE };
    if !READY.load(Ordering::Acquire) {
        return KEPT;
    }
    if serves(&p) {
        return 0;
    }
    // The package may be new.
    *PACKAGES.lock() = None;
    let package = packages().into_iter().find(|k| k.class == "display" && k.ids.contains(&(p.vendor_id, p.device_id)));
    match package {
        None => NONE,
        Some(_) if unusable(&p).is_some() => KEPT,
        Some(_) => 0,
    }
}
/// The device keeps its driver until the next start.
const LATER: u32 = (-95i32) as u32;
/// The user does not want the driver any more.
pub(crate) fn stop(at: Place) -> u32 {
    let Some(p) = hardware_list().into_iter().find(|p| place(p) == at && p.class_code == 3) else {
        return (-19i32) as u32;
    };
    // A driver in its start, or one that stops its card itself after a failed test, is not
    // ready. It gets its time, and the watch still ends one that hangs, so nothing is
    // locked or announced yet.
    if !wddm::desktop::on(&p) {
        context::within(START_MS + STILL_MS, || !serves(&p) || wddm::beat(at).is_some());
    }
    let one = changes(at);
    if !serves(&p) {
        return 0;
    }
    if !wddm::desktop::on(&p) {
        LEAVING.lock().push(at);
        RETIRED.lock().push(p.clone());
        drop(one);
        if scheduler::spawn_worker(retire_card, context::CARDS, "nt_card") == 0 {
            retire_next();
        }
        drop(changes(at));
        return 0;
    }
    // Without this driver the screen would stay dark until the next start.
    if wddm::desktop::from_firmware() {
        return LATER;
    }
    return_desktop(&p);
    forget_report(at);
    0
}
/// Start the ordered driver of a graphics card now. If the card shows the
/// desktop, that moves to it, and back if no picture comes.
pub(super) fn start(p: &PciDevice, boot: bool) -> u32 {
    const NONE: u32 = (-19i32) as u32;
    const FAILED: u32 = (-5i32) as u32;
    const KEPT: u32 = (-38i32) as u32;
    // The package may be another one than at the last start.
    *PACKAGES.lock() = None;
    wddm::take(true);
    let Some(package) = choose(p).filter(|k| k.class == "display") else { return NONE };
    if let Some(why) = unusable(p) {
        wddm::forget();
        report(p, why.into());
        return KEPT;
    }
    if !wddm::desktop::on(p) {
        if !launch(package, p) {
            return FAILED;
        }
        if !watch(p) {
            return FAILED;
        }
        // The order of another card must not come before this driver has read its own.
        while wddm::pending() && serves(p) {
            context::pause(10);
        }
        wddm::forget();
        return 0;
    }
    if BOOT.recovering() || (boot && !BOOT.open()) || serves(p) || !empty(p) {
        wddm::forget();
        return KEPT;
    }
    if !wddm::desktop::begin(p) {
        wddm::forget();
        report(p, "stored, anyOS cannot show the desktop with this driver yet".into());
        return KEPT;
    }
    let firmware = wddm::desktop::from_firmware();
    let started = if firmware { launch_firmware(package, p, boot) } else { launch_prepared(package, p) };
    if started && wddm::desktop::wait(p) {
        if firmware && (!boot || BOOT.picture()) {
            wddm::desktop::note_dark(None);
        }
        wddm::desktop::guard();
        return 0;
    }
    if firmware && boot && BOOT.recovering() {
        BOOT.failed();
        crate::serial_println!("NT display: no picture from the driver, standard display on next boot");
    }
    return_desktop(p);
    FAILED
}
static BOOT: wddm::desktop::handoff::Boot = wddm::desktop::handoff::Boot::new();

pub(crate) fn finish_boot() -> bool {
    BOOT.finish_after(|| {
        // Allow for PCIe reset and the first-picture wait. Even a stuck
        // driver or a lost service cannot hold sign-in indefinitely.
        context::within(wddm::desktop::FIRST_MS + 2_000, || !BOOT.in_progress());
    })
}
pub(crate) fn boot_package() -> bool {
    if !READY.load(Ordering::Acquire) || crate::boot::NO_DISPLAY_DRIVERS.load(Ordering::Relaxed) {
        return false;
    }
    let devices = hardware_list();
    packages().iter().any(|k| k.class == "display" && devices.iter().any(|p| {
        p.class_code == 3 && k.ids.contains(&(p.vendor_id, p.device_id)) && wddm::desktop::on(p)
    }))
}
pub(crate) fn dark() -> bool {
    wddm::desktop::dark()
}
pub(crate) fn shows(at: Place) -> bool {
    hardware_list().iter().any(|p| p.class_code == 3 && place(p) == at && wddm::desktop::on(p))
}

/// DISPLAYS serializes ownership. Do not lose the old picture to a
/// missing driver file, unresolved import or failed worker allocation.
fn launch_firmware(package: Package, p: &PciDevice, boot: bool) -> bool {
    let permit = alloc::sync::Arc::new(wddm::desktop::handoff::Permit::new(boot.then_some(&BOOT)));
    if !super::launch_with(package, p, Some(permit.clone())) {
        return false;
    }
    let prepared = context::within(20_000, || permit.ready() || !serves(p)) && permit.ready();
    let allow = if !prepared || (boot && !BOOT.open()) {
        crate::serial_println!("NT display: cannot prepare firmware handoff");
        false
    } else if !wddm::desktop::record_dark(p) {
        crate::serial_println!("NT display: recovery record not secured");
        false
    } else if boot && !BOOT.begin() {
        // Login won the race. No reset, no entry, no dark screen.
        wddm::desktop::note_dark(None);
        false
    } else if wddm::desktop::firmware_flr(p) == Some(false) {
        STUCK.lock().push(place(p));
        false
    } else {
        true
    };
    decide(p, &permit, allow && (!boot || BOOT.waiting()))
}
/// Loading can take long on a busy computer. The time for the first picture begins after
/// it, and a driver that was given up never touches the card that another one has again.
fn launch_prepared(package: Package, p: &PciDevice) -> bool {
    let permit = alloc::sync::Arc::new(wddm::desktop::handoff::Permit::new(None));
    if !super::launch_with(package, p, Some(permit.clone())) {
        return false;
    }
    let prepared = context::within(20_000, || permit.ready() || !serves(p)) && permit.ready();
    if !prepared {
        crate::serial_println!("NT display: the driver was not loaded in time");
    }
    decide(p, &permit, prepared)
}
/// Let the loaded driver begin, or end its thread before the first instruction.
fn decide(p: &PciDevice, permit: &DisplayPermit, allow: bool) -> bool {
    permit.release(allow);
    if !allow {
        // A job is either still queued or in RUNNING under the same lock.
        // Never let an old worker release the restored firmware binding.
        let queued = {
            let mut jobs = super::JOBS.lock();
            let mine = jobs.iter().position(|(_, _, job)| {
                job.as_ref().is_some_and(|j| alloc::sync::Arc::ptr_eq(j, permit))
            });
            mine.map(|i| jobs.remove(i))
        };
        if queued.is_some() {
            crate::drivers::hal::unregister_pci_binding(p);
        } else {
            context::within(1000, || !serves(p));
        }
    }
    allow
}
static WATCHED: Spinlock<Vec<PciDevice>> = Spinlock::new(Vec::new());
/// Without it nobody would notice that the driver hangs, for example in the one
/// reset of a card that does not come back. So the driver ends if it cannot be watched.
pub(super) fn watch(p: &PciDevice) -> bool {
    WATCHED.lock().push(p.clone());
    let watched = scheduler::spawn_worker(watch_card, context::WATCHERS, "nt_card") != 0;
    if !watched {
        WATCHED.lock().retain(|w| place(w) != place(p));
        halt(p);
    }
    watched
}
/// Stays with the driver of a card without the desktop. One that hangs is
/// stopped, so that everybody sees that it failed.
extern "C" fn watch_card() {
    const STEP: u32 = 250;
    let job = WATCHED.lock().pop();
    if let Some(p) = job {
        // The start that is watched. Another driver on the card has its own watch.
        let mut mine = None;
        let mut ended = || {
            let now = domain(&p);
            mine = mine.or(now);
            !serves(&p) || matches!((mine, now), (Some(a), Some(b)) if !core::ptr::eq(a, b)) || mine.is_some() && now.is_none()
        };
        let (mut last, mut still, mut waited, mut longest) = (None, 0, 0, 0);
        let (mut reset, mut resetting) = (0, 0);
        let (mut routine, mut inside) = (0, 0);
        let why = loop {
            if ended() {
                break None;
            }
            let passed = context::step(STEP);
            match wddm::beat(place(&p)) {
                // Not started yet
                None if last.is_none() => waited += passed,
                now if now.is_some() && now != last => (last, still) = (now, 0),
                // None: it has stopped, but a thread is still in the driver.
                _ => still += passed,
            }
            // Also while it starts, when there is no beat yet
            let now = wddm::reset_of(place(&p));
            resetting = if now != 0 && now == reset { resetting + passed } else { 0 };
            reset = now;
            let now = wddm::routine_of(place(&p));
            inside = if now != 0 && now == routine { inside + passed } else { 0 };
            routine = now;
            if still > longest && still >= 1000 {
                longest = still;
                crate::serial_println!("NT display: the driver was busy for {} ms", still);
            }
            if waited >= START_MS {
                break Some("stopped, the driver did not start in time");
            }
            if still >= STILL_MS || resetting >= STILL_MS || inside >= STILL_MS {
                break Some("stopped, the driver does not answer");
            }
        };
        if let Some(why) = why {
            let _one = changes(place(&p));
            if !ended() {
                crate::serial_println!("NT display: {}", why);
                halt(&p);
                report(&p, why.into());
            }
        }
    }
    scheduler::exit_current(0);
}
fn domain(p: &PciDevice) -> Option<&'static context::Domain> {
    RUNNING.lock().iter().find(|r| place(&r.device) == place(p)).and_then(|r| r.domain)
}
/// End a driver that works, so that it can start again. It stops its card itself.
/// Only one that does not manage that is cut off.
fn retire(p: &PciDevice) {
    let domain = domain(p);
    if !wddm::leave(place(p), LEAVE_MS) {
        // It has just ended by itself. Its last thread is done, or it resets the card now.
        if !serves(p) || domain.is_some_and(|d| d.dead()) && context::within(5000, || !serves(p)) {
            emptied(p, domain);
            *PACKAGES.lock() = None;
            return;
        }
        return cut_off(p);
    }
    // Its last thread resets the card. Nobody may use it before that.
    if !context::within(5000, || !serves(p)) {
        return halt(p);
    }
    emptied(p, domain);
    *PACKAGES.lock() = None;
}
/// Its driver does not stop this card.
pub(super) fn cut_off(p: &PciDevice) {
    crate::serial_println!("NT display: the driver did not stop its card, it is cut off");
    halt(p);
}
/// End the driver of a card without the desktop. If one of its threads does not
/// leave it, the card stays out of use, without access to the memory.
fn halt(p: &PciDevice) {
    let domain = domain(p);
    if let Some(domain) = domain {
        domain.mark.breaks();
    }
    if unplugged(p) {
        let empty = emptied(p, domain);
        let reset = pci::reset(p, context::pause);
        if !reset || !empty {
            pci::bus_master(p, false);
        }
        if let Some(domain) = domain {
            images::ended(domain, p, reset);
        }
    }
}
/// The driver that got the desktop at `turn` has ended or hangs.
pub(super) fn desktop_lost(p: &PciDevice, turn: u32) {
    let _one = DISPLAYS.lock();
    // Meanwhile the user may have removed it, and installed another one.
    if wddm::desktop::turn() == turn && !wddm::leaving() {
        return_desktop(p);
    }
}
/// The picture of the firmware is gone for good, so the driver gets one more start on the
/// card, which was reset. True if it shows the desktop again.
fn once_more(p: &PciDevice) -> bool {
    static LAST: AtomicU64 = AtomicU64::new(0);
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let now = crate::arch::x86::pit::real_ms_since_boot().max(1);
    let last = LAST.swap(now, Ordering::AcqRel);
    let soon = last != 0 && now.saturating_sub(last) < AGAIN_MS;
    if soon || COUNT.fetch_add(1, Ordering::AcqRel) >= AGAIN_MOST || !wddm::again(place(p)) {
        return false;
    }
    crate::serial_println!("NT display: the driver starts once more, nothing else can show a picture");
    *PACKAGES.lock() = None;
    let Some(package) = choose(p).filter(|k| k.class == "display") else {
        wddm::forget();
        return false;
    };
    wddm::desktop::begin_again();
    if launch_prepared(package, p) && wddm::desktop::wait(p) {
        wddm::desktop::note_dark(None);
        wddm::desktop::guard();
        return true;
    }
    wddm::forget();
    // This time there is no other start, however long it took.
    LAST.store(crate::arch::x86::pit::real_ms_since_boot().max(1), Ordering::Release);
    return_desktop(p);
    true
}
/// The card with the desktop goes back to the driver of anyOS. The caller holds
/// `DISPLAYS`.
pub(super) fn return_desktop(p: &PciDevice) {
    if !wddm::desktop::leave() {
        return;
    }
    let why = REPORTS.lock().iter().find(|(at, _)| *at == place(p)).map(|(_, text)| text.clone());
    // A driver that ends by itself resets the card. Not under the next one.
    let resets = || RUNNING.lock().iter().any(|r| r.leaving && place(&r.device) == place(p));
    let mut free = context::within(5000, || !resets());
    let domain = domain(p);
    if unplugged(p) {
        // Nobody may touch the card once the other driver has it.
        let empty = emptied(p, domain);
        free &= empty;
        let kept = wddm::desktop::untouched(p);
        let reset = !kept && !stuck(p) && pci::reset(p, context::pause);
        let touched = wddm::desktop::touched(p);
        if !stuck(p) && (!kept || touched) && (!reset || !empty) {
            pci::bus_master(p, false);
        }
        if let Some(domain) = domain {
            images::ended(domain, p, reset);
        }
    }
    let untouched = wddm::desktop::untouched(p);
    if wddm::desktop::from_firmware() && (!untouched || wddm::desktop::unsure(p)) {
        // Before the next try, which may take half a minute: somebody may press the power
        // button meanwhile, and the next start must not go dark again.
        wddm::desktop::note_dark(Some(p));
        if free && !untouched && !stuck(p) && !BOOT.recovering() && once_more(p) {
            return;
        }
    }
    // Without a reset the card may still know memory of this driver, so the next one waits
    // for the next start of the computer.
    if untouched && wddm::desktop::touched(p) && !stuck(p) {
        STUCK.lock().push(place(p));
    }
    let back = wddm::desktop::give_back(p, free);
    let why = why.filter(|w| w != "running" && w != "starting").unwrap_or_else(|| "no picture in time".into());
    let status = if back { "the former driver shows the desktop" } else { "no picture, standard display on next boot" };
    report(p, alloc::format!("stopped, {}: {}", status, why));
}
