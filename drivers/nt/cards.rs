// SPDX-License-Identifier: MIT
//! Starts and stops the driver of a graphics card in the running system. The
//! desktop moves to it if the card shows it. A card without the desktop is
//! watched, because nobody would see that its driver hangs. Who may start is
//! decided by `libdevices`, see `attempts.rs` in libwindrivers.
use super::{
    choose, context, hardware_list, launch, packages, place, report, serves, unplugged, wddm, bound, Package, Place,
    PACKAGES, READY, REPORTS, REVISION, RUNNING,
};
use crate::{
    drivers::pci::{self, PciDevice},
    fs::vfs,
    sync::spinlock::Spinlock,
    task::scheduler,
};
use alloc::{string::String, vec::Vec};

/// Held while a graphics card changes its driver
pub(super) static DISPLAYS: crate::sync::mutex::Mutex<()> = crate::sync::mutex::Mutex::new(());
/// Longer than any driver needs to start and to draw its first pictures
const START_MS: u32 = 120_000;
/// A driver whose thread stands still for this long hangs.
const STILL_MS: u32 = 10_000;

/// Maker of the one card that has changed its driver under the desktop so far
const VIRTIO: u16 = 0x1af4;

/// The driver brings libraries for programs, so it is one with 3D.
fn is_full(package: &Package) -> bool {
    let folder = package.path.rsplit_once('/').map_or("", |(f, _)| f);
    let notes = vfs::read_file_to_vec(&alloc::format!("{}/install.conf", folder)).unwrap_or_default();
    notes.split(|b| *b == b'\n').any(|line| line.starts_with(b"user="))
}
/// Why no display driver can be used on this card, if so
fn unusable(p: &PciDevice, full: bool) -> Option<&'static str> {
    if crate::boot::NO_DISPLAY_DRIVERS.load(core::sync::atomic::Ordering::Relaxed) {
        return Some("stored, this start is without drivers of graphics cards");
    }
    if wddm::desktop::on(p) {
        // To show the desktop a driver with 3D needs the picture in the memory of
        // the card, which does not exist yet. Taking the desktop from a real card
        // was never proven, so only the card of virtual machines may do it.
        return (full || p.vendor_id != VIRTIO).then_some("stored, anyOS cannot show the desktop with this driver yet");
    }
    // The firmware's picture cannot come back once a driver had the card.
    // If nobody knows whose it is, only a desktop on another card proves that.
    let elsewhere = hardware_list().iter().any(|q| q.class_code == 3 && place(q) != place(p) && wddm::desktop::on(q));
    let firmware = crate::drivers::framebuffer::carries(place(p), elsewhere);
    (firmware || bound(p)).then_some("stored, this card shows the picture in another way")
}
pub(crate) fn usable(at: Place) -> u32 {
    const NONE: u32 = (-19i32) as u32;
    const KEPT: u32 = (-38i32) as u32;
    let Some(p) = hardware_list().into_iter().find(|p| place(p) == at && p.class_code == 3) else { return NONE };
    if !READY.load(core::sync::atomic::Ordering::Acquire) {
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
        Some(k) if unusable(&p, is_full(&k)).is_some() => KEPT,
        Some(_) => 0,
    }
}
/// The user does not want the driver any more.
pub(crate) fn stop(at: Place) -> u32 {
    let Some(p) = hardware_list().into_iter().find(|p| place(p) == at && p.class_code == 3) else {
        return (-19i32) as u32;
    };
    let _one = DISPLAYS.lock();
    if !serves(&p) {
        return 0;
    }
    if wddm::desktop::on(&p) {
        return_desktop(&p);
    } else {
        halt(&p);
    }
    REPORTS.lock().retain(|(other, _)| *other != at);
    REVISION.fetch_add(1, core::sync::atomic::Ordering::Release);
    0
}
/// Start the ordered driver of a graphics card now. If the card shows the
/// desktop, that moves to it, and back if no picture comes.
pub(super) fn start(p: &PciDevice) -> u32 {
    const NONE: u32 = (-19i32) as u32;
    const FAILED: u32 = (-5i32) as u32;
    const KEPT: u32 = (-38i32) as u32;
    wddm::take(true);
    let Some(package) = choose(p).filter(|k| k.class == "display") else { return NONE };
    if let Some(why) = unusable(p, is_full(&package)) {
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
    if !wddm::desktop::begin(p) {
        wddm::forget();
        report(p, "stored, anyOS cannot show the desktop with this driver yet".into());
        return KEPT;
    }
    if launch(package, p) && wddm::desktop::wait(p) {
        wddm::desktop::guard();
        return 0;
    }
    return_desktop(p);
    FAILED
}
static WATCHED: Spinlock<Vec<PciDevice>> = Spinlock::new(Vec::new());
/// Without it nobody would notice that the driver hangs, for example in the one
/// reset of a card that does not come back. So the driver ends if it cannot be watched.
pub(super) fn watch(p: &PciDevice) -> bool {
    WATCHED.lock().push(p.clone());
    let watched = scheduler::spawn_worker(watch_card, 60, "nt_card") != 0;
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
        let (mut last, mut still, mut waited, mut longest) = (None, 0, 0, 0);
        let why = loop {
            if !serves(&p) {
                break None;
            }
            context::pause(STEP);
            match wddm::beat(place(&p)) {
                // Not started yet
                None if last.is_none() => waited += STEP,
                now if now.is_some() && now != last => (last, still) = (now, 0),
                // None: it has stopped, but a thread is still in the driver.
                _ => still += STEP,
            }
            if still > longest && still >= 1000 {
                longest = still;
                crate::serial_println!("NT display: the driver was busy for {} ms", still);
            }
            if waited >= START_MS {
                break Some("stopped, the driver did not start in time");
            }
            if still >= STILL_MS {
                break Some("stopped, the driver does not answer");
            }
        };
        if let Some(why) = why {
            let _one = DISPLAYS.lock();
            if serves(&p) {
                crate::serial_println!("NT display: {}", why);
                halt(&p);
                report(&p, why.into());
            }
        }
    }
    scheduler::exit_current(0);
}
/// End the driver of a card without the desktop. If one of its threads does not
/// leave it, the card stays out of use, without access to the memory.
fn halt(p: &PciDevice) {
    let domain = RUNNING.lock().iter().find(|r| place(&r.device) == place(p)).and_then(|r| r.domain);
    if unplugged(p) {
        if !domain.is_none_or(context::end) {
            crate::serial_println!("NT display: a thread stays in the driver");
        }
        if !pci::reset(p, context::pause) {
            pci::bus_master(p, false);
        }
    }
}
/// The driver that got the desktop at `turn` has ended or hangs.
pub(super) fn desktop_lost(p: &PciDevice, turn: u32) {
    let _one = DISPLAYS.lock();
    // Meanwhile the user may have removed it, and installed another one.
    if wddm::desktop::turn() == turn {
        return_desktop(p);
    }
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
    for _ in 0..500 {
        if !resets() {
            break;
        }
        context::pause(10);
    }
    let mut free = !resets();
    let domain = RUNNING.lock().iter().find(|r| place(&r.device) == place(p)).and_then(|r| r.domain);
    if unplugged(p) {
        // Nobody may touch the card once the other driver has it.
        free &= domain.is_none_or(context::end);
        if !pci::reset(p, context::pause) {
            pci::bus_master(p, false);
        }
    }
    wddm::desktop::give_back(p, free);
    let why = why.filter(|w| w != "running" && w != "starting").unwrap_or_else(|| "no picture in time".into());
    report(p, alloc::format!("stopped, the former driver shows the desktop: {}", why));
}
