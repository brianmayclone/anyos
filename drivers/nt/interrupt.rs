// SPDX-License-Identifier: MIT
//! MSI-X and MSI messages for driver threads. The interrupt itself only records the
//! message and wakes the thread. Messages are edge triggered, so nothing
//! has to be silenced at the device before that.
use crate::{
    arch::{hal::cpu_count, x86::{apic, pad_host::DeviceMapping, smp}},
    drivers::{pci, pci_msi},
    task::scheduler,
};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

#[derive(Default)]
pub(super) struct Line {
    pub(super) pending: AtomicU32,
    pub(super) thread: AtomicU32,
    /// When the first of the pending ones came
    pub(super) since: AtomicU64,
    /// All interrupts so far
    pub(super) count: AtomicU32,
}
impl Line {
    pub(super) fn wake(&self) {
        let tid = self.thread.load(Ordering::Acquire);
        if tid != 0 && !scheduler::try_wake_thread(tid) {
            scheduler::deferred_wake(tid);
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Message {
    pub(super) vector: u8,
    pub(super) address: u32,
}

/// Vector to line address, with the message number in the low bits.
static TARGETS: [AtomicUsize; 256] = [const { AtomicUsize::new(0) }; 256];
const _: () = assert!(core::mem::align_of::<Line>() >= 4);

fn handler(vector: u8) {
    let target = TARGETS[vector as usize].load(Ordering::Acquire);
    if target != 0 {
        let line = unsafe { &*((target & !3) as *const Line) };
        if line.pending.load(Ordering::Relaxed) == 0 {
            line.since.store(super::delay::now(), Ordering::Relaxed);
        }
        line.pending.fetch_or(1 << (target & 3), Ordering::AcqRel);
        line.count.fetch_add(1, Ordering::Relaxed);
        line.wake();
    }
}

/// Messages the device offers, as far as anyOS serves them
pub(super) fn available(p: &pci::PciDevice) -> usize {
    match pci_msi::find_msix_cap(p) {
        Some(cap) => usize::from(cap.table_size).min(4),
        None => usize::from(pci_msi::find_msi_cap(p).is_some()),
    }
}

/// Change one entry of the message table of a running device.
pub(super) fn route(p: &pci::PciDevice, entry: u32, to: Option<&Message>, masked: Option<bool>) -> bool {
    let Some(cap) = pci_msi::find_msix_cap(p).filter(|cap| entry < u32::from(cap.table_size)) else { return false };
    let Some(bar) = pci::bar(p, cap.table_bir.into()).filter(|bar| !bar.io) else { return false };
    let at = cap.table_offset as usize + entry as usize * 16;
    if at + 16 > bar.bytes {
        return false;
    }
    let Some(map) = DeviceMapping::new(bar.base + (at & !4095) as u64, 4096) else { return false };
    let entry = (map.base() + (at & 4095) as u64) as *mut u32;
    unsafe {
        if let Some(m) = to {
            let mask = entry.add(3).read_volatile();
            entry.add(3).write_volatile(1);
            entry.write_volatile(m.address);
            entry.add(1).write_volatile(0);
            entry.add(2).write_volatile(m.vector.into());
            entry.add(3).write_volatile(mask);
        }
        if let Some(masked) = masked {
            entry.add(3).write_volatile(masked.into());
        }
    }
    true
}

/// Where an entry of the message table sends now
pub(super) fn aims(p: &pci::PciDevice, entry: u32) -> Option<(u32, u32)> {
    let cap = pci_msi::find_msix_cap(p).filter(|cap| entry < u32::from(cap.table_size))?;
    let bar = pci::bar(p, cap.table_bir.into()).filter(|bar| !bar.io)?;
    let at = cap.table_offset as usize + entry as usize * 16;
    if at + 16 > bar.bytes {
        return None;
    }
    let map = DeviceMapping::new(bar.base + (at & !4095) as u64, 4096)?;
    let entry = (map.base() + (at & 4095) as u64) as *const u32;
    unsafe { Some((entry.read_volatile(), entry.add(2).read_volatile())) }
}

/// The driver has ended: the device sends no message any more, and its vectors are free
/// for others. How many there were
pub(super) fn end(p: &pci::PciDevice, line: &'static Line) -> usize {
    const ON: u32 = 0x8000;
    super::wddm::messages::end(p);
    let access = |at, v| pci::config_access(p.bus, p.device, p.function, at, 2, v);
    if let Some(cap) = pci_msi::find_msix_cap(p) {
        if let Some(control) = access(cap.offset + 2, None) {
            access(cap.offset + 2, Some(control & !ON));
        }
    }
    if let Some(cap) = pci_msi::find_msi_cap(p) {
        if let Some(control) = access(cap.offset + 2, None) {
            access(cap.offset + 2, Some(control & !1));
        }
    }
    let mut count = 0;
    for vector in 0..=255u8 {
        let target = &TARGETS[usize::from(vector)];
        if target.load(Ordering::Acquire) & !3 == line as *const Line as usize {
            target.store(0, Ordering::Release);
            pci_msi::free_vector(vector);
            count += 1;
        }
    }
    count
}

/// The processor that gets this message: the one where the driver was started
pub(super) fn processor(m: &Message) -> Option<usize> {
    (0..cpu_count()).find(|cpu| smp::lapic_id_for_cpu(*cpu).is_some_and(|id| u32::from(id) == m.address >> 12 & 0xff))
}

/// Devices without a message table send one message.
fn enable_single(p: &pci::PciDevice, line: &'static Line) -> Option<Vec<Message>> {
    let vector = pci_msi::enable_msi(p)?;
    TARGETS[vector as usize].store(line as *const Line as usize, Ordering::Release);
    pci_msi::register_msi_handler(vector, handler);
    let address = 0xfee0_0000 | u32::from(apic::lapic_id()) << 12;
    Some(alloc::vec![Message { vector, address }])
}
/// Enable up to four messages. The table stays mapped while the device runs.
pub(super) fn enable(
    p: &pci::PciDevice,
    line: &'static Line,
    wanted: usize,
) -> Option<(Vec<Message>, Option<DeviceMapping>)> {
    let Some(cap) = pci_msi::find_msix_cap(p) else {
        return enable_single(p, line).map(|messages| (messages, None));
    };
    let bar = pci::bar(p, cap.table_bir.into())?;
    let bytes = usize::from(cap.table_size) * 16;
    let start = cap.table_offset as usize;
    if bar.io || start.checked_add(bytes)? > bar.bytes {
        return None;
    }
    let first = start & !4095;
    let span = (start + bytes - first).next_multiple_of(4096);
    let map = DeviceMapping::new(bar.base + first as u64, span)?;
    let table = (map.base() + (start - first) as u64) as *mut u32;
    let access = |v| pci::config_access(p.bus, p.device, p.function, cap.offset + 2, 2, v);
    // Masked as a whole while the entries change.
    let control = access(None)? | 0xc000;
    access(Some(control))?;
    let mut messages = Vec::new();
    for i in 0..usize::from(cap.table_size) {
        let entry = unsafe { table.add(i * 4) };
        let mut active = false;
        if i < wanted.min(4) {
            if let Some(vector) = pci_msi::alloc_vector() {
                pci_msi::set_owner(vector, p);
                let address = 0xfee0_0000 | u32::from(apic::lapic_id()) << 12;
                TARGETS[vector as usize].store(line as *const Line as usize | i, Ordering::Release);
                pci_msi::register_msi_handler(vector, handler);
                unsafe {
                    entry.write_volatile(address);
                    entry.add(1).write_volatile(0);
                    entry.add(2).write_volatile(vector.into());
                }
                messages.push(Message { vector, address });
                active = true;
            }
        }
        unsafe { entry.add(3).write_volatile(u32::from(!active)) };
    }
    access(Some(control & !0x4000))?;
    Some((messages, Some(map)))
}
