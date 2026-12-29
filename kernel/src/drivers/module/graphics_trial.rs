//! One local i915 boot. No installation, load at runtime or change to a visit.
#[path = "../../../../drivers/gpu/intel/module_trial.rs"]
mod trial;

use super::{kept, live};
use crate::{
    crypto::sha256::sha256,
    drivers::pci,
    fs::{file::FileType, vfs},
    sync::{mutex::Mutex, spinlock::Spinlock},
};
use alloc::{string::String, vec::Vec};
use trial::{Card, Request};

pub(super) const NAME: &str = "i915";
const FOLDER: &str = "/System/Drivers/dev";
const FILE: &str = "/System/Drivers/dev/i915-once";
const MODULE: &str = "/System/Drivers/modules/i915.mod";
const NO_DEVICE: i32 = -19;
static CHANGE: Mutex<()> = Mutex::new(());
static ACTIVE: Spinlock<Option<Card>> = Spinlock::new(None);

fn temporary() -> bool {
    crate::boot::SETUP_MODE.load(core::sync::atomic::Ordering::Relaxed) || vfs::has_overlay()
}

fn visiting() -> bool {
    #[cfg(feature = "driver-visit")]
    return super::visit::state().is_some();
    #[cfg(not(feature = "driver-visit"))]
    false
}

fn current() -> Option<Card> {
    let devices = pci::devices();
    trial::candidate(
        devices
            .iter()
            .filter(|p| p.class_code == 3 && p.vendor_id == 0x8086)
            .map(|p| {
                let [vendor, product] = p.subsystem?;
                Some(Card {
                    at: [p.bus, p.device, p.function],
                    revision: p.revision_id,
                    ids: [p.vendor_id, p.device_id, vendor, product],
                })
            }),
    )
}

fn conflict(names: Option<&[String]>) -> bool {
    let Some(names) = names else { return true };
    names
        .iter()
        .any(|name| matches!(name.as_str(), "i915" | "amdgpu" | "nvidia" | "nouveau"))
        || live::alive(NAME)
}

fn present() -> bool {
    vfs::lstat(MODULE)
        .is_ok_and(|s| !s.is_symlink && s.file_type == FileType::Regular && s.size > 0)
}

fn image() -> Option<(Vec<u8>, [u8; 32])> {
    if !present() {
        return None;
    }
    let bytes = super::read(NAME).ok()?;
    let digest = sha256(&bytes);
    Some((bytes, digest))
}

fn pending() -> Result<Option<Request>, i32> {
    let bytes = kept::find(FOLDER, FILE)
        .map_err(|_| live::EIO)?
        .unwrap_or_default();
    if bytes.is_empty() {
        return Ok(None);
    }
    Request::parse(&bytes).map(Some).ok_or(live::EIO)
}

/// Query the single slot, including a request whose card has since disappeared.
pub(crate) fn status() -> Result<Option<([u8; 3], u8, u64)>, i32> {
    if temporary() {
        return Ok(None);
    }
    let _guard = CHANGE.lock();
    if let Some(request) = pending()? {
        return Ok(Some((request.card.at, 2, request.number)));
    }
    if let Some(card) = *ACTIVE.lock() {
        return Ok(Some((card.at, 3, 0)));
    }
    let Some(card) = current() else {
        return Ok(None);
    };
    Ok(
        (!visiting() && present() && !conflict(super::configuration().as_deref()))
            .then_some((card.at, 1, 0)),
    )
}

pub(crate) fn change(at: [u8; 3], cancel: Option<u64>) -> Result<(), i32> {
    if temporary() {
        return Err(NO_DEVICE);
    }
    let _guard = CHANGE.lock();
    let stored = pending()?;
    if let Some(number) = cancel {
        if !stored.is_some_and(|request| request.can_cancel(at, number)) {
            return Err(live::EBUSY);
        }
        return kept::save(FOLDER, FILE, &[]).then_some(()).ok_or(live::EIO);
    }
    if stored.is_some()
        || ACTIVE.lock().is_some()
        || visiting()
        || conflict(super::configuration().as_deref())
    {
        return Err(live::EBUSY);
    }
    let card = current().filter(|card| card.at == at).ok_or(NO_DEVICE)?;
    let (_, module) = image().ok_or(NO_DEVICE)?;
    let mut random = [0; 8];
    crate::random::fill_random(&mut random);
    let number = u64::from_le_bytes(random);
    if number == 0 {
        return Err(live::EIO);
    }
    let request = Request {
        card,
        number,
        module,
    };
    if !kept::save(FOLDER, FILE, &request.record()) {
        let _ = kept::save(FOLDER, FILE, &[]);
        return Err(live::EIO);
    }
    Ok(())
}

/// On a persistent boot even a conflicting menu choice spends the request.
pub(super) fn begin(params: &str, names: Option<&[String]>, visit_test: bool) -> Option<Vec<u8>> {
    if temporary() || params.split_whitespace().any(|p| p == "setup") {
        return None;
    }
    let bytes = kept::read(FOLDER, FILE)?;
    let (card, file) = trial::take(
        &bytes,
        || kept::save(FOLDER, FILE, &[]),
        !visit_test && trial::allowed(params, visiting()) && !conflict(names),
        current,
        image,
    )?;
    *ACTIVE.lock() = Some(card);
    Some(file)
}
