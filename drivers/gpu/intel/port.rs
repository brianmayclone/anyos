// SPDX-License-Identifier: MIT
//! Native AUX access for the integrated GPU backing the firmware scanout.
use super::{
    displayport::Aux,
    intel_aux::{self, Registers},
};
use crate::{
    drivers::pci::{self, PciDevice},
    memory::{
        address::{PhysAddr, VirtAddr},
        virtual_mem,
    },
};
use alloc::boxed::Box;
use core::sync::atomic::{AtomicBool, Ordering};

static LEASE: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy)]
pub struct Ports {
    status: usize,
    display: usize,
}

fn pages(phys: u64, count: usize) -> Option<usize> {
    let v = virtual_mem::map_mmio(PhysAddr::new(phys), count)?.as_u64();
    for i in 0..count {
        let offset = i as u64 * 4096;
        if virtual_mem::virt_to_phys(VirtAddr::new(v + offset)) != Some(phys + offset) {
            return None;
        }
    }
    Some(v as usize)
}

impl Ports {
    pub fn map(dev: &PciDevice, owner: Option<(u8, u8, u8)>) -> Option<Self> {
        let bdf = (dev.bus, dev.device, dev.function);
        if bdf != (0, 2, 0)
            || owner != Some(bdf)
            || dev.vendor_id != 0x8086
            || dev.class_code != 3
            || !intel_aux::supported(dev.device_id)
            || pci::pci_config_read16(0, 2, 0, 4) & 2 == 0
            || dev.bars[0] & 15 != 4
        {
            return None;
        }
        let base = (u64::from(dev.bars[1]) << 32) | u64::from(dev.bars[0] & !15);
        // GTTMMADR is naturally aligned to at least 16 MiB on these parts.
        if base == 0 || base >= 1 << 47 || base & 0xffffff != 0 {
            return None;
        }
        Some(Self {
            status: pages(base + 0x44000, 2)?,
            display: pages(base + 0x60000, 5)?,
        })
    }

    pub fn open(self) -> Option<Box<dyn Aux>> {
        LEASE
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .ok()?;
        let Some(port) = intel_aux::Channel::active(Reserved(self)) else {
            crate::serial_println!(
                "[DP] Intel AUX skipped: no unique powered Type-C SST route with stable HPD"
            );
            return None;
        };
        let (tc, tunnel) = port.path();
        crate::serial_println!(
            "[DP] Intel TC{} firmware route: {}",
            tc,
            if tunnel {
                "tunneled AUX"
            } else {
                "DP Alt Mode"
            }
        );
        Some(Box::new(port))
    }
}

struct Reserved(Ports);

impl Drop for Reserved {
    fn drop(&mut self) {
        LEASE.store(false, Ordering::Release);
    }
}

impl Reserved {
    fn address(&self, reg: u32) -> Option<*mut u32> {
        if reg & 3 != 0 {
            return None;
        }
        let address = match reg {
            0x44000..=0x45fff => self.0.status + (reg - 0x44000) as usize,
            0x60000..=0x64fff => self.0.display + (reg - 0x60000) as usize,
            _ => return None,
        };
        Some(address as *mut u32)
    }
}

impl Registers for Reserved {
    fn read(&self, reg: u32) -> u32 {
        // Only aligned words in the two permanent, verified MMIO ranges.
        self.address(reg)
            .map(|p| unsafe { p.read_volatile() })
            .unwrap_or(u32::MAX)
    }

    fn write(&mut self, reg: u32, value: u32) {
        // Further restrict writes to TC1..4 AUX_CTL and AUX_DATA1..5.
        if (0x64300..0x64700).contains(&reg) && (0x10..=0x24).contains(&(reg & 255)) {
            if let Some(p) = self.address(reg) {
                unsafe {
                    p.write_volatile(value);
                }
            }
        }
    }

    fn micros(&self) -> u64 {
        crate::arch::x86::pit::elapsed_100ns() / 10
    }
}
