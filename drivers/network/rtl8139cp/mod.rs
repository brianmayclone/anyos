// SPDX-License-Identifier: MIT
//! Realtek 8139C+ PCI Ethernet, normal priority queue, legacy INTx.
//! The original 8139 uses a different, non-descriptor receive path.
mod layout;

use super::{rtl_ring::Rings, NetworkDriver};
use crate::arch::x86::port::{inb, inw, outb, outl, outw};
use crate::drivers::{
    hal::Driver,
    pci::{self, PciDevice},
};
use crate::memory::physical::FrameAllocPolicy;
use alloc::{boxed::Box, vec::Vec};
use core::sync::atomic::{AtomicU16, Ordering};

const NAME: &str = "Realtek RTL8139C+";
const CMD: u16 = 0x37;
const IMR: u16 = 0x3c;
const ISR: u16 = 0x3e;
const MEDIA: u16 = 0x58;
const CPLUS: u16 = 0xe0;
const LINK: u16 = 1 << 5;
const RX_OK: u16 = 1;
const ENABLE: u8 = 0x0c;
static PORT: AtomicU16 = AtomicU16::new(0);

struct Adapter {
    io: u16,
    bdf: (u8, u8, u8),
    original_command: u16,
    rings: core::mem::ManuallyDrop<Rings>,
    enabled: bool,
}

impl NetworkDriver for Adapter {
    fn name(&self) -> &str {
        NAME
    }
    fn driver_name(&self) -> &str {
        "8139cp"
    }
    fn place(&self) -> Option<(u8, u8, u8)> {
        Some(self.bdf)
    }
    fn get_mac(&self) -> [u8; 6] {
        core::array::from_fn(|i| unsafe { inb(self.io + i as u16) })
    }
    fn link_up(&self) -> bool {
        self.enabled && unsafe { inb(self.io + MEDIA) & 4 == 0 }
    }
    fn is_enabled(&self) -> bool {
        self.enabled
    }
    fn set_enabled(&mut self, enabled: bool) {
        if enabled != self.enabled {
            unsafe { outb(self.io + CMD, if enabled { ENABLE } else { 0 }) };
            self.enabled = enabled;
        }
    }
    fn transmit(&mut self, data: &[u8]) -> bool {
        if !self.enabled || !self.rings.transmit(data) {
            return false;
        }
        unsafe { outb(self.io + 0xd9, 1 << 6) };
        true
    }
    fn poll_rx_into(&mut self, out: &mut Vec<Vec<u8>>) {
        if self.enabled {
            self.rings.poll_with(out, layout::received);
        }
    }
}

impl Drop for Adapter {
    fn drop(&mut self) {
        // A replacement primary NIC must never free pages still reachable by DMA.
        PORT.store(0, Ordering::Release);
        let (bus, slot, function) = self.bdf;
        unsafe {
            outw(self.io + IMR, 0);
            outb(self.io + CMD, 0);
            outw(self.io + CPLUS, 0);
            outb(self.io + CMD, 0x10);
            let stopped = reset_complete(self.io);
            pci::pci_config_write32(
                bus,
                slot,
                function,
                4,
                u32::from(self.original_command & !4),
            );
            if !stopped || pci::pci_config_read16(bus, slot, function, 4) & 4 != 0 {
                crate::serial_println!("8139cp: failed to stop DMA, retaining DMA rings");
                // Leave the adapter quarantined until the next boot.
                return;
            }
            core::mem::ManuallyDrop::drop(&mut self.rings);
        }
    }
}

unsafe fn reset_complete(io: u16) -> bool {
    for _ in 0..100_000 {
        if inb(io + CMD) & 0x10 == 0 {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

fn interrupt(_: u8) {
    let io = PORT.load(Ordering::Acquire);
    if io == 0 {
        return;
    }
    unsafe {
        let causes = inw(io + ISR);
        if causes == 0 || causes == 0xffff {
            return;
        }
        outw(io + ISR, causes);
        if causes & LINK != 0 {
            crate::serial_verbose_println!(
                "  RTL8139C+: link status changed: {}",
                if inb(io + MEDIA) & 4 == 0 {
                    "UP"
                } else {
                    "DOWN"
                }
            );
        }
        if causes & RX_OK != 0 && super::serves("8139cp") {
            crate::net::poll_primary_rx();
        }
    }
}

pub fn probe(dev: &PciDevice) -> Option<Box<dyn Driver>> {
    let io = layout::io_base(dev.vendor_id, dev.device_id, dev.revision_id, dev.bars[0])?;
    if PORT.load(Ordering::Acquire) != 0 {
        return None;
    }
    let rings = Rings::allocate_with(FrameAllocPolicy::LowIdentity)?;
    let (rx, tx) = rings.bases();
    let command = pci::pci_config_read16(dev.bus, dev.device, dev.function, 4);
    let mut adapter = Box::new(Adapter {
        bdf: (dev.bus, dev.device, dev.function),
        original_command: command,
        io,
        rings: core::mem::ManuallyDrop::new(rings),
        enabled: false,
    });
    pci::pci_config_write32(
        dev.bus,
        dev.device,
        dev.function,
        4,
        u32::from((command | 1) & !4),
    );
    unsafe {
        outw(io + IMR, 0);
        outb(io + CMD, 0x10);
        if !reset_complete(io) {
            return None;
        }
        let mac = adapter.get_mac();
        if mac == [0; 6] || mac[0] & 1 != 0 {
            return None;
        }
        crate::serial_verbose_println!(
            "  RTL8139C+: MAC = {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
            mac[0],
            mac[1],
            mac[2],
            mac[3],
            mac[4],
            mac[5]
        );
        // Switching to C+ mode invalidates the descriptor base registers.
        outw(io + CPLUS, 3);
        if inw(io + CPLUS) & 3 != 3 {
            return None;
        }
        for (reg, base) in [(0x28, 0u64), (0xe4, rx), (0x20, tx)] {
            outl(io + reg, base as u32);
            outl(io + reg + 4, (base >> 32) as u32);
        }
        outw(io + ISR, 0xffff);
        pci::enable_bus_master(dev);
        adapter.set_enabled(true);
        outl(io + 0x40, (3 << 24) | (6 << 8));
        // Own unicast and broadcast only. No checksum or VLAN offloads.
        outl(io + 0x44, (5 << 13) | (4 << 8) | 0x0a);
    }
    PORT.store(io, Ordering::Release);
    super::register(adapter);
    let irq = dev.interrupt_line;
    if (1..16).contains(&irq) && crate::arch::x86::irq::register_irq(irq, interrupt) {
        if crate::arch::x86::apic::is_initialized() {
            crate::arch::x86::ioapic::unmask_irq(irq);
        } else {
            crate::arch::x86::pic::unmask(irq);
        }
        unsafe { outw(io + IMR, LINK | RX_OK) };
    }
    super::create_hal_driver(NAME)
}
