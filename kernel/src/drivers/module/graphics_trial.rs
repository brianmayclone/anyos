//! The supplied i915 module for one local boot or, once that has shown the desktop,
//! for every boot. No installation, load at runtime or change to a visit.
#[path = "../../../../drivers/gpu/intel/module_lasting.rs"]
mod lasting;
#[path = "../../../../drivers/gpu/intel/module_trial.rs"]
mod trial;

use super::{kept, live, services, store};
use crate::{
    crypto::sha256::sha256,
    drivers::{gpu, pci},
    fs::{file::FileType, vfs},
    sync::{mutex::Mutex, spinlock::Spinlock},
};
use alloc::{string::String, vec::Vec};
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
pub(crate) use lasting::State;
use lasting::Lasting;
use trial::{Card, Request};

pub(super) const NAME: &str = "i915";
const FOLDER: &str = "/System/Drivers/dev";
const FILE: &str = "/System/Drivers/dev/i915-once";
const ALWAYS: &str = "/System/Drivers/dev/i915-always";
const MODULE: &str = "/System/Drivers/modules/i915.mod";
const NO_DEVICE: i32 = -19;
static CHANGE: Mutex<()> = Mutex::new(());
/// The card this boot runs with the module, and the checksum of that module
static ACTIVE: Spinlock<Option<(Card, [u8; 32])>> = Spinlock::new(None);
/// When somebody signed in at the screen, 0 for not yet
static SEEN: AtomicU32 = AtomicU32::new(0);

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
    if let Some((card, _)) = *ACTIVE.lock() {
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

fn number() -> Result<u64, i32> {
    let mut random = [0; 8];
    crate::random::fill_random(&mut random);
    Some(u64::from_le_bytes(random)).filter(|n| *n != 0).ok_or(live::EIO)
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
    let request = Request { card, number: number()?, module };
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
    let allowed = !visit_test && trial::allowed(params, visiting()) && !conflict(names);
    let once = kept::read(FOLDER, FILE).unwrap_or_default();
    let image = || image().map(|(file, digest)| ((file, digest), digest));
    let (card, (file, digest)) = match trial::take(&once, || kept::save(FOLDER, FILE, &[]), allowed, current, image) {
        Some(found) => found,
        // A start that was to be a trial is none of the usual ones.
        None if !once.is_empty() => return None,
        None => {
            let bytes = kept::read(FOLDER, ALWAYS)?;
            let save = |bytes: &[u8]| {
                match Lasting::parse(bytes).map(|kept| kept.state) {
                    Some(State::Failed) => crate::serial_println!("Module {}: the last start with it did not get as far as a sign-in, switched off", NAME),
                    Some(State::Changed) => crate::serial_println!("Module {}: another card or module than before, switched off", NAME),
                    _ => {}
                }
                kept::save(FOLDER, ALWAYS, bytes)
            };
            let (request, found) = lasting::begin(&bytes, allowed, current, image, save)?;
            if !services::thread(watch, &NUMBER) {
                return None;
            }
            NUMBER.store(request.number, Relaxed);
            (request.card, found)
        }
    };
    *ACTIVE.lock() = Some((card, digest));
    Some(file)
}

// ---- at every start ----

/// The request behind this boot, 0 for none
static NUMBER: AtomicU64 = AtomicU64::new(0);

/// Whether this boot uses the module because every one does.
pub(super) fn every_start() -> bool {
    NUMBER.load(Relaxed) != 0
}

/// Somebody has signed in at the screen, not through the network.
pub(crate) fn signed_in() {
    let _ = SEEN.compare_exchange(0, store::now().max(1), Relaxed, Relaxed);
}

/// Whether the module shows the desktop and the card has not failed.
fn shows() -> bool {
    let Some((card, _)) = *ACTIVE.lock() else { return false };
    let at = (card.at[0], card.at[1], card.at[2]);
    gpu::picture::driver().is_some_and(|(shown, _)| shown == at)
        && !gpu::firmware::lost(at)
        && matches!(live::outcome(NAME), Some(("running", _)))
}

fn sound(leaving: bool) -> bool {
    let since = match SEEN.load(Relaxed) {
        0 => None,
        at => Some(store::now().wrapping_sub(at)),
    };
    lasting::sound(since, shows(), leaving)
}

/// The caller holds `CHANGE`.
fn prove() {
    let bytes = kept::read(FOLDER, ALWAYS).unwrap_or_default();
    if let Some(record) = lasting::proved(&bytes, NUMBER.load(Relaxed)) {
        if !kept::save(FOLDER, ALWAYS, &record) {
            crate::serial_println!("Module {}: the disk cannot be written, the next start leaves it out", NAME);
        }
    }
}

fn watch(_: usize) {
    while !sound(false) {
        services::ak_sleep_us(1_000_000);
    }
    let _guard = CHANGE.lock();
    prove();
    crate::serial_println!("Module {}: it shows the desktop, the next start uses it again", NAME);
}

/// An orderly shutdown soon after the sign-in is no failure.
pub(crate) fn leaving() {
    if NUMBER.load(Relaxed) != 0 && sound(true) {
        if let Some(_guard) = CHANGE.try_lock() {
            prove();
        }
    }
}

/// What the next start will do. None if it was never switched on.
pub(crate) fn always() -> Result<Option<([u8; 3], State)>, i32> {
    if temporary() {
        return Ok(None);
    }
    let bytes = kept::find(FOLDER, ALWAYS).map_err(|_| live::EIO)?.unwrap_or_default();
    if bytes.is_empty() {
        return Ok(None);
    }
    let kept = Lasting::parse(&bytes).ok_or(live::EIO)?;
    Ok(Some((kept.request.card.at, kept.state)))
}

/// On is possible only while the module shows the desktop of this boot. So this
/// very card and module have worked at least once.
pub(crate) fn set_always(at: Option<[u8; 3]>) -> Result<(), i32> {
    if temporary() {
        return Err(NO_DEVICE);
    }
    let _guard = CHANGE.lock();
    let Some(at) = at else {
        return kept::save(FOLDER, ALWAYS, &[]).then_some(()).ok_or(live::EIO);
    };
    let (card, module) = (*ACTIVE.lock()).filter(|(card, _)| card.at == at).ok_or(NO_DEVICE)?;
    if visiting() || !shows() {
        return Err(live::EBUSY);
    }
    let request = Request { card, number: number()?, module };
    let record = Lasting { request, state: State::Ready }.record();
    if !kept::save(FOLDER, ALWAYS, &record) {
        let _ = kept::save(FOLDER, ALWAYS, &[]);
        return Err(live::EIO);
    }
    Ok(())
}
