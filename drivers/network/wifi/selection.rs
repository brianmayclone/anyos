// SPDX-License-Identifier: MIT
//! Boot-time choice of a built-in Wi-Fi driver. An administrator may request
//! one test, or every start once that has connected, without removing or
//! changing any installed Windows package.
#[path = "lasting.rs"]
mod lasting;
#[path = "trial.rs"]
mod trial;
use crate::drivers::{
    module::kept,
    pci::{self, PciDevice},
};
use crate::{
    arch::hal::timer_current_ticks,
    sync::{mutex::Mutex, spinlock::Spinlock},
    task::scheduler,
};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};
use lasting::State;
use trial::Adapter;

fn save(bytes: &[u8]) -> bool {
    kept::save(FOLDER, FILE, bytes)
}
fn save_always(bytes: &[u8]) -> bool {
    kept::save(FOLDER, ALWAYS, bytes)
}

const FOLDER: &str = "/System/Drivers/dev";
const FILE: &str = "/System/Drivers/dev/wifi-once";
const ALWAYS: &str = "/System/Drivers/dev/wifi-always";
static CHANGE: Mutex<()> = Mutex::new(());
static ACTIVE: Spinlock<Option<Adapter>> = Spinlock::new(None);

fn identity(p: &PciDevice) -> Option<Adapter> {
    if (p.class_code, p.subclass) != (2, 0x80) {
        return None;
    }
    let [vendor, product] = p.subsystem?;
    Some(Adapter {
        at: [p.bus, p.device, p.function],
        revision: p.revision_id,
        ids: [p.vendor_id, p.device_id, vendor, product],
    })
}

fn candidate(p: &PciDevice) -> Option<Adapter> {
    let card = identity(p)?;
    (super::iwl_wifi::can_try(p) || super::wlan::can_try(p)).then_some(card)
}

fn temporary_system() -> bool {
    crate::boot::SETUP_MODE.load(core::sync::atomic::Ordering::Relaxed)
        || crate::fs::vfs::has_overlay()
}

pub(crate) fn begin(params: &str) {
    if temporary_system() {
        return;
    }
    let bytes = kept::read(FOLDER, FILE).unwrap_or_default();
    let allowed = !params
        .split_whitespace()
        .any(|arg| matches!(arg, "setup" | "nogui" | "nodrivers"));
    let chosen = trial::take(
        &bytes,
        || save(&[]),
        allowed,
        pci::devices().iter().filter_map(candidate),
    );
    *ACTIVE.lock() = chosen;
    // A start that was to be a test is none of the usual ones.
    if !bytes.is_empty() {
        return;
    }
    let Some(always) = kept::read(FOLDER, ALWAYS) else { return };
    let cards = pci::devices().iter().filter_map(candidate).collect::<Vec<_>>();
    let chosen = lasting::begin(&always, allowed, cards.iter().copied(), save_always);
    // Without the watch no start would ever count as successful.
    if chosen.is_some() && follow() {
        *ACTIVE.lock() = chosen;
    } else if cards.iter().any(|c| lasting::state(&always, *c) == Some(State::Trying)) {
        crate::serial_println!("WLAN: the built-in driver did not work at the last start, back to the usual one");
    }
}

// ---- at every start ----

static WATCH: Mutex<lasting::Watch> = Mutex::new(lasting::Watch::new());
static FOLLOWED: AtomicBool = AtomicBool::new(false);

fn follow() -> bool {
    if FOLLOWED.swap(true, Ordering::AcqRel) {
        return true;
    }
    let started = scheduler::spawn_worker(watch, 40, "wifi_watch") != 0;
    FOLLOWED.store(started, Ordering::Release);
    started
}
extern "C" fn watch() {
    loop {
        look(false);
        let hz = crate::arch::hal::timer_frequency_hz() as u32;
        scheduler::sleep_until(timer_current_ticks().wrapping_add(hz));
    }
}
/// The built-in driver has the radio of this card under control.
fn runs(card: Adapter) -> bool {
    pci::devices()
        .iter()
        .filter(|p| identity(p) == Some(card))
        .any(|p| super::iwl_wifi::runs(p) || super::wlan::runs(p))
}
fn look(leaving: bool) {
    let Some(card) = *ACTIVE.lock() else { return };
    let now = u64::from(timer_current_ticks()) * 1000 / crate::arch::hal::timer_frequency_hz();
    let mut watch = WATCH.lock();
    let Some(new) = watch.look(runs(card), now as u32, leaving) else { return };
    let _guard = CHANGE.lock();
    let bytes = kept::read(FOLDER, ALWAYS).unwrap_or_default();
    if let Some(record) = lasting::note(&bytes, card, new) {
        let saved = save_always(&record);
        crate::serial_println!("WLAN: built-in driver at every start: {:?}, saved: {}", new, saved);
    }
}
/// An orderly shutdown soon after the start is no failure.
pub(crate) fn leaving() {
    if FOLLOWED.load(Ordering::Acquire) {
        look(true);
    }
}

/// What the next start does with this adapter. 0: not switched on, 1: on,
/// 2: on, but this start has not proved itself yet, 3: off after a failure
pub(crate) fn always(at: [u8; 3], enable: Option<bool>) -> i32 {
    if temporary_system() {
        return 0;
    }
    let Some(card) = pci::devices()
        .iter()
        .find(|p| [p.bus, p.device, p.function] == at)
        .and_then(candidate)
    else {
        return if enable.is_some() { -19 } else { 0 };
    };
    let _guard = CHANGE.lock();
    let Ok(bytes) = kept::find(FOLDER, ALWAYS) else {
        return -5;
    };
    match enable {
        None => bytes.and_then(|b| lasting::state(&b, card)).map_or(0, |state| state as i32),
        // Only a driver that is connected now has shown that it works here.
        Some(true) if *ACTIVE.lock() != Some(card) || !runs(card) || !super::wifi_linked() => -16,
        Some(true) => {
            if !save_always(&lasting::record(card, State::Ready)) || !follow() {
                let _ = save_always(&[]);
                return -5;
            }
            State::Ready as i32
        }
        Some(false) if save_always(&[]) => 0,
        Some(false) => -5,
    }
}

pub(crate) fn selected(p: &PciDevice) -> bool {
    permitted(p, false)
}

/// The explicit trial takes precedence over any automatic or boot-menu choice.
pub(crate) fn permitted(p: &PciDevice, otherwise: bool) -> bool {
    trial::permitted(*ACTIVE.lock(), identity(p), otherwise)
}

/// 0: unsupported, 1: available, 2: requested, 3: selected this boot.
/// Never overwrite a pending choice for another card.
pub(crate) fn change(at: [u8; 3], enable: Option<bool>) -> i32 {
    if temporary_system() {
        return 0;
    }
    let Some(card) = pci::devices()
        .iter()
        .find(|p| [p.bus, p.device, p.function] == at)
        .and_then(candidate)
    else {
        return 0;
    };
    let _guard = CHANGE.lock();
    let Ok(request) = kept::find(FOLDER, FILE) else {
        return -5;
    };
    let pending = request.as_deref().unwrap_or_default();
    let record = card.record();
    if let Some(enable) = enable {
        if !pending.is_empty() && pending != record {
            return -16;
        }
        if !save(if enable { &record } else { &[] }) {
            // A failed barrier can still leave the request in the cache.
            if enable {
                let _ = save(&[]);
            }
            return -5;
        }
    }
    if enable.unwrap_or(pending == record) {
        2
    } else if *ACTIVE.lock() == Some(card) {
        3
    } else {
        1
    }
}
