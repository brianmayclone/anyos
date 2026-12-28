// SPDX-License-Identifier: MIT
//! Boot-time choice of a built-in Wi-Fi driver. An administrator may request
//! one test without removing or changing any installed Windows package.
#[path = "trial.rs"]
mod trial;
use crate::drivers::{
    module::kept,
    pci::{self, PciDevice},
};
use crate::sync::{mutex::Mutex, spinlock::Spinlock};
use trial::Adapter;

fn save(bytes: &[u8]) -> bool {
    use crate::fs::{file::FileFlags, vfs};
    if !kept::write(FOLDER, FILE, bytes) {
        return false;
    }
    // Readback can hit the block cache. Require the error-reporting file
    // barrier, including the exFAT directory and the hardware write cache.
    let _internal = vfs::enter::Internal::begin();
    let Ok(fd) = vfs::open(FILE, FileFlags::READ_WRITE) else {
        return false;
    };
    let synced = vfs::fsync(fd).is_ok();
    vfs::close(fd).is_ok() && synced
}

const FOLDER: &str = "/System/Drivers/dev";
const FILE: &str = "/System/Drivers/dev/wifi-once";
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
    let Some(bytes) = kept::read(FOLDER, FILE) else {
        return;
    };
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
