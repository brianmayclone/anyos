// SPDX-License-Identifier: MIT
//! USB printer-class bulk OUT. A persistent low DMA page is exclusively
//! reserved during a transfer, which goes on if the program ends. Never hold the registry lock across I/O.
use crate::drivers::usb::{self, UsbDevice, UsbEndpoint};
use crate::memory::{address::PhysAddr, physical, physmap};
use alloc::vec::Vec;
use crate::sync::{finish::finish, mutex::Mutex};
use core::sync::atomic::{AtomicU8, Ordering::*};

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
/// The page for the transfer, 0 before the first. Only threads of the kernel
/// wait here, so the device is always done with it when the lock is free.
static PAGE: Mutex<u64> = Mutex::new(0);
static TOGGLES: [AtomicU8; 384] = [const { AtomicU8::new(0) }; 384];
pub fn write(id: u32, data: &[u8]) -> Option<usize> {
    if data.is_empty() || data.len() > 4096 {
        return None;
    }
    let mut own = Vec::new();
    own.try_reserve_exact(data.len()).ok()?;
    own.extend_from_slice(data);
    finish(move |_| transfer(id, &own)).flatten()
}
fn transfer(id: u32, data: &[u8]) -> Option<usize> {
    let mut page = PAGE.lock();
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

    if *page == 0 {
        *page = physical::alloc_frame_low()?.as_u64();
    }
    let phys = *page;
    let ptr: *mut u8 = physmap::phys_to_virt_or_identity(PhysAddr::new(phys));
    unsafe { core::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len()) };
    let mut toggle = slot.load(Relaxed);
    let result = usb::bulk_transfer(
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
