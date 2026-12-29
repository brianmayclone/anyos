//! Several message-signalled interrupts for one device (MSI-X). Every message
//! has its own vector and may go to its own processor.

use super::pci::{self, PciDevice};
use super::pci_msi;
use crate::memory::{address::PhysAddr, virtual_mem};
use alloc::vec::Vec;

const ENABLE: u32 = 1 << 15;
const MASK_ALL: u32 = 1 << 14;
const MASKED: u32 = 1;

pub(crate) struct Msix {
    device: PciDevice,
    control: u8,
    /// The message table of the device, mapped for good
    table: u64,
    entries: usize,
    /// Vector and processor of each message
    messages: Vec<(u8, u8)>,
}

impl Msix {
    /// Up to `wanted` messages, all to this processor. `None` if the device
    /// has no message table or no vector is left.
    pub(crate) fn new(device: &PciDevice, wanted: usize, handler: fn(u8)) -> Option<Self> {
        let cap = pci_msi::find_msix_cap(device)?;
        let index = usize::from(cap.table_bir);
        let low = *device.bars.get(index)?;
        if low & 1 != 0 {
            return None;
        }
        let high = if low & 6 == 4 { u64::from(*device.bars.get(index + 1)?) << 32 } else { 0 };
        let start = (high | u64::from(low & !15)) + u64::from(cap.table_offset);
        let entries = usize::from(cap.table_size);
        let skip = start & 4095;
        let pages = (skip as usize + entries * 16).div_ceil(4096);
        let base = virtual_mem::map_mmio(PhysAddr::new(start - skip), pages)?.as_u64();
        let mut messages = Vec::new();
        while messages.len() < wanted.min(entries) {
            let Some(vector) = pci_msi::alloc_vector() else { break };
            pci_msi::set_owner(vector, device);
            pci_msi::register_msi_handler(vector, handler);
            messages.push((vector, crate::arch::x86::apic::lapic_id()));
        }
        if messages.is_empty() {
            return None;
        }
        let msix = Self { device: device.clone(), control: cap.offset + 2, table: base + skip, entries, messages };
        msix.program();
        Some(msix)
    }

    pub(crate) fn vectors(&self) -> impl Iterator<Item = u8> + '_ {
        self.messages.iter().map(|m| m.0)
    }

    /// Choose a processor for each message.
    pub(crate) fn spread(&mut self, target: impl Fn(usize) -> Option<u8>) {
        for (i, message) in self.messages.iter_mut().enumerate() {
            if let Some(apic) = target(i) {
                message.1 = apic;
            }
        }
        self.program();
    }

    /// Write the table. It is lost when the computer sleeps.
    pub(crate) fn program(&self) {
        let d = &self.device;
        let access = |v| pci::config_access(d.bus, d.device, d.function, self.control, 2, v);
        let Some(control) = access(None) else { return };
        // Masked as a whole while the entries change. The device keeps what
        // happens meanwhile and sends it afterwards.
        access(Some(control | ENABLE | MASK_ALL));
        for i in 0..self.entries {
            let entry = (self.table + i as u64 * 16) as *mut u32;
            unsafe {
                if let Some((vector, apic)) = self.messages.get(i) {
                    entry.write_volatile(0xFEE0_0000 | u32::from(*apic) << 12);
                    entry.add(1).write_volatile(0);
                    entry.add(2).write_volatile(u32::from(*vector));
                    entry.add(3).write_volatile(0);
                } else {
                    entry.add(3).write_volatile(MASKED);
                }
            }
        }
        // No interrupt line beside the messages
        if let Some(command) = pci::config_access(d.bus, d.device, d.function, 4, 2, None) {
            pci::config_access(d.bus, d.device, d.function, 4, 2, Some(command | 1 << 10));
        }
        access(Some((control | ENABLE) & !MASK_ALL));
    }
}
