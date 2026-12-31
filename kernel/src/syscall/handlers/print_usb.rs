// SPDX-License-Identifier: MIT
//! USB printer-class bulk OUT. A persistent low DMA page is exclusively
//! reserved during a transfer. Never hold the registry lock across I/O.
use crate::drivers::usb::{self, UsbDevice, UsbEndpoint};
use crate::task::scheduler::{current_tid, has_ended};
use crate::memory::{address::PhysAddr, physical, physmap};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, AtomicU64, AtomicU8, Ordering::*};

fn endpoint(d: &UsbDevice) -> Option<UsbEndpoint> {
    let mut matching = d.interfaces.iter().filter(|i| {
        i.alternate == 0 && i.class == 7 && i.subclass == 1 && matches!(i.protocol, 1 | 2)
    });
    let i = matching.next()?;
    if matching.next().is_some() {
        return None;
    }
    i.endpoints
        .iter()
        .find(|e| {
            (1..=15).contains(&e.address)
                && e.attributes & 3 == 2
                && matches!(e.max_packet_size, 8 | 16 | 32 | 64 | 512 | 1024)
        })
        .copied()
}
fn key(d: &UsbDevice) -> u32 {
    ((d.vendor_id as u32) << 16) | d.product_id as u32
}
pub fn list() -> Vec<u8> {
    let mut bytes = Vec::new();
    for d in usb::devices()
        .iter()
        .filter(|d| endpoint(d).is_some())
        .take(32)
    {
        bytes.extend_from_slice(&key(d).to_le_bytes());
    }
    bytes
}
/// Thread that prints, 0 if nobody does
static BUSY: AtomicU32 = AtomicU32::new(0);
static PAGE: AtomicU64 = AtomicU64::new(0);
/// For 128 addresses at each kind of controller, of which xHCI is the last
const PLACES: usize = (usb::ControllerType::Xhci as usize + 1) * 128;
static TOGGLES: [AtomicU8; PLACES] = [const { AtomicU8::new(0) }; PLACES];
/// How much the printer took. Less than all of it, also zero, if it takes a
/// rest: the caller offers what is left again.
pub fn write(id: u32, data: &[u8]) -> Option<usize> {
    if data.is_empty() || data.len() > 4096 {
        return None;
    }
    let me = current_tid();
    let before = BUSY.load(Acquire);
    // A program can be ended while it prints. Numbers are used again.
    if before != 0 && before != me && !has_ended(before)
        || BUSY.compare_exchange(before, me, AcqRel, Relaxed).is_err()
    {
        return None;
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            BUSY.store(0, Release);
        }
    }
    let _guard = Guard;
    if before != 0 {
        // The controller may still read the page of the ended one.
        PAGE.store(0, Relaxed);
    }
    let devices = usb::devices();
    let mut printers = devices
        .iter()
        .filter(|d| key(d) == id && endpoint(d).is_some());
    let dev = printers.next()?;
    if printers.next().is_some() || dev.address >= 128 {
        return None;
    }
    let ep = endpoint(dev)?;
    let slot = TOGGLES.get(dev.controller as usize * 128 + dev.address as usize)?;

    let mut phys = PAGE.load(Relaxed);
    if phys == 0 {
        phys = physical::alloc_frame_low()?.as_u64();
        PAGE.store(phys, Relaxed);
    }
    let ptr: *mut u8 = physmap::phys_to_virt_or_identity(PhysAddr::new(phys));
    unsafe { core::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len()) };
    let mut toggle = slot.load(Relaxed);
    let result = usb::offer(
        dev.address,
        dev.controller,
        dev.speed,
        ep.address,
        ep.max_packet_size,
        &mut toggle,
        phys,
        data.len(),
    );
    slot.store(toggle, Relaxed);
    unsafe { core::ptr::write_bytes(ptr, 0, data.len()) };
    result.ok()
}
