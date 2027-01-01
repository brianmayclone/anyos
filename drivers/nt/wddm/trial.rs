// SPDX-License-Identifier: MIT
//! A display driver starts only on an order for this one start. The order is
//! gone before the driver is loaded, so a crash cannot repeat itself.
use super::abi::{self, Order};
use crate::{
    drivers::pci::PciDevice,
    fs::vfs,
    sync::spinlock::Spinlock,
};
use core::sync::atomic::{AtomicBool, Ordering};

const FILE: &str = "/System/Drivers/nt.display";
static LOOK: AtomicBool = AtomicBool::new(false);
/// The card that is tested in this start, by an order from before it
static TESTED: Spinlock<Option<(u8, u8, u8)>> = Spinlock::new(None);
static TRACE: AtomicBool = AtomicBool::new(false);
/// The card whose order asks for the second test picture
static SECOND: Spinlock<Option<(u8, u8, u8)>> = Spinlock::new(None);
/// The card whose order needs a monitor for a test picture
static NEEDS: Spinlock<Option<(u8, u8, u8)>> = Spinlock::new(None);
static ORDER: Spinlock<Option<Order>> = Spinlock::new(None);
/// The last one that was carried out, for one more start of the same file
static LAST: Spinlock<Option<Order>> = Spinlock::new(None);

/// Whether this kernel starts the drivers of such a card
pub fn may_start(vendor: u16) -> bool {
    abi::may_start(vendor, cfg!(feature = "display-real-card-test"))
}
/// The driver of this card may start once more. False if another one has run since.
pub fn again(at: (u8, u8, u8)) -> bool {
    let last = LAST.lock().take().filter(|o| o.place == at);
    let found = last.is_some();
    if found {
        *ORDER.lock() = last;
    }
    found
}

/// Read the order and remove it. Without a safe removal nothing starts. `live`
/// in the running system: only an order from now counts there, and none of those
/// when the computer starts.
pub fn take(live: bool) {
    *SECOND.lock() = None;
    *NEEDS.lock() = None;
    let Ok(text) = vfs::read_file_to_vec(FILE) else { return };
    let removed = vfs::delete(FILE).is_ok();
    vfs::sync_all();
    let order = core::str::from_utf8(&text).ok().and_then(abi::order).filter(|o| o.live == live);
    if !removed || order.is_none() {
        crate::serial_println!("NT display: order for a start ignored");
        return;
    }
    if !order.as_ref().is_some_and(|o| may_start(o.device.0)) {
        crate::serial_println!("NT display: drivers of real cards are only stored, order ignored");
        return;
    }
    // The user chose a start without such drivers. The test does not wait.
    if crate::boot::NO_DISPLAY_DRIVERS.load(Ordering::Relaxed) {
        crate::serial_println!("NT display: this start is without drivers of graphics cards");
        return;
    }
    LOOK.store(order.as_ref().is_some_and(|o| o.look), Ordering::Relaxed);
    TRACE.store(order.as_ref().is_some_and(|o| o.trace), Ordering::Relaxed);
    *SECOND.lock() = order.as_ref().filter(|o| o.second).map(|o| o.place);
    *NEEDS.lock() = order.as_ref().filter(|o| o.first || o.second).map(|o| o.place);
    *ORDER.lock() = order;
}

/// The order was there when the computer started.
pub fn testing() {
    *TESTED.lock() = ORDER.lock().as_ref().map(|o| o.place);
}
pub fn tested(at: (u8, u8, u8)) -> bool {
    *TESTED.lock() == Some(at)
}

/// The order is not carried out.
pub fn forget() {
    *ORDER.lock() = None;
}

/// This start only looks at the card.
pub fn looks() -> bool {
    LOOK.load(Ordering::Relaxed)
}
/// This start of the card shows the second test picture.
pub fn second(at: (u8, u8, u8)) -> bool {
    *SECOND.lock() == Some(at)
}
/// This start of the card needs a monitor for a test picture.
pub fn needs(at: (u8, u8, u8)) -> bool {
    *NEEDS.lock() == Some(at)
}
/// This start names all calls of the driver.
pub fn traces() -> bool {
    TRACE.load(Ordering::Relaxed)
}

pub fn allows(p: &PciDevice) -> bool {
    ORDER.lock().as_ref().is_some_and(|o| {
        o.place == (p.bus, p.device, p.function)
            && o.device == (p.vendor_id, p.device_id)
            && p.subsystem == Some([o.subsystem.1, o.subsystem.0])
            && o.revision == p.revision_id
    })
}

/// The driver has not read its order yet.
pub fn pending() -> bool {
    ORDER.lock().is_some()
}

/// The file is the one that the order names. The order ends here.
pub fn verified(file: &[u8]) -> bool {
    let order = ORDER.lock().take();
    let same = order.as_ref().is_some_and(|o| o.hash == crate::crypto::sha256::sha256(file));
    *LAST.lock() = order.filter(|_| same);
    same
}
