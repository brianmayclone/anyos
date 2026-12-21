// SPDX-License-Identifier: MIT
//! Native Gen6–9 and Gen11 PCI and DMA admission. Never probe BAR sizes on a lit panel,
//! reconfigure a DMA remapper, or enable bus mastering behind firmware's back.
use super::{
    blt::Encoding,
    execlists,
    legacy::{self, Hardware},
};
use crate::{
    arch::x86::{acpi::AcpiInfo, pad_host::DeviceMapping, pit, vtd},
    drivers::{
        framebuffer::{self, FramebufferInfo},
        pci::{self, PciDevice},
    },
    memory::{
        address::{PhysAddr, VirtAddr},
        physical, physmap, virtual_mem,
    },
    sync::spinlock::Spinlock,
};
use alloc::vec::Vec;
use core::sync::atomic::{fence, Ordering};

const MMIO: usize = 0x210000; // 2 MiB of registers followed by 16384 GGTT PTEs
const PAGE: usize = 4096;
static PENDING: Spinlock<Option<Admission>> = Spinlock::new(None);

fn eligible(dev: &PciDevice) -> bool {
    dev.vendor_id == 0x8086
        && dev.class_code == 3
        && (dev.bus, dev.device, dev.function) == (0, 2, 0)
        && Encoding::for_id(dev.device_id).is_some()
        && dev.bars[0] & 15 == 4
        && dev.bars[2] & 15 == 12
        && framebuffer::info().and_then(|fb| fb.gop_owner) == Some((0, 2, 0))
}

struct Admission {
    id: u16,
    bars: [u32; 6],
    units: Vec<DeviceMapping>,
}

impl Admission {
    fn current(&self) -> bool {
        pci::pci_config_read32(0, 2, 0, 0) == (u32::from(self.id) << 16 | 0x8086)
            && pci::pci_config_read16(0, 2, 0, 4) & 6 == 6
            && match Encoding::for_id(self.id) {
                Some(Encoding::Gen6_7) => {
                    matches!(pci::pci_config_read16(0, 2, 0, 0x50) >> 8 & 3, 1 | 2)
                }
                Some(Encoding::Wide) => pci::pci_config_read16(0, 2, 0, 0x50) & (3 << 6) != 0,
                None => false,
            }
            && (0..4).all(|i| pci::pci_config_read32(0, 2, 0, 0x10 + 4 * i as u8) == self.bars[i])
            && self.identity()
    }
    fn identity(&self) -> bool {
        self.units.iter().all(|unit| {
            // GSTS. Reject live translation, interrupt remapping, or queued invalidation.
            let status = unsafe { ((unit.base() + 0x1c) as *const u32).read_volatile() };
            status & ((1 << 31) | (1 << 26) | (1 << 25)) == 0
        })
    }
}

/// Called once immediately after PCI scan while the validated ACPI table is available.
pub(crate) fn prepare(acpi: Option<&AcpiInfo>) {
    let Some(dev) = pci::devices().into_iter().find(eligible) else {
        return;
    };
    let Some(info) = acpi else { return };
    if !info.dma_tables_complete || info.ivrs.is_some() {
        return;
    }
    let mut units = Vec::new();
    if let Some(result) = &info.dmar_registers {
        let Ok(registers) = result else { return };
        if !vtd::all_units_idle(registers, |base| {
            let unit = DeviceMapping::new(base, PAGE)?;
            let status = unsafe { ((unit.base() + 0x1c) as *const u32).read_volatile() };
            units.push(unit);
            Some(status)
        }) {
            return;
        }
    }
    let admission = Admission {
        id: dev.device_id,
        bars: dev.bars,
        units,
    };
    if admission.current() {
        *PENDING.lock() = Some(admission);
    }
}

struct Device {
    grant: Admission,
    regs: DeviceMapping,
    ggtt64: Option<DeviceMapping>,
    pages: usize,
    phys: u64,
    cpu: usize,
    retained: bool,
}

fn mapped(base: u64, phys: u64, len: usize) -> bool {
    (0..len as u64).step_by(PAGE).all(|offset| {
        virtual_mem::virt_to_phys(VirtAddr::new(base + offset)) == Some(phys + offset)
    })
}

impl Device {
    fn take(dev: &PciDevice) -> Option<Self> {
        if !eligible(dev) {
            return None;
        }
        let grant = PENDING.lock().take()?;
        if dev.bars != grant.bars || dev.device_id != grant.id || !grant.current() {
            return None;
        }
        let mmio = (u64::from(dev.bars[1]) << 32) | u64::from(dev.bars[0] & !15);
        let gmadr = (u64::from(dev.bars[3]) << 32) | u64::from(dev.bars[2] & !15);
        let logical = Encoding::for_id(dev.device_id) == Some(Encoding::Wide);
        let bar_size = if logical { 16 << 20 } else { 4 << 20 };
        if mmio == 0
            || mmio & (bar_size - 1) != 0
            || mmio >= 1 << 47
            || gmadr == 0
            || gmadr >= 1 << 47
            || gmadr & 0x3ffffff != 0
            || (mmio < gmadr + (64 << 20) && gmadr < mmio + bar_size)
        {
            return None;
        }
        let regs = DeviceMapping::new(mmio, MMIO)?;
        if !mapped(regs.base(), mmio, MMIO) {
            return None;
        }
        let ggtt64 = if logical {
            let addr = mmio + (8 << 20);
            let len = execlists::PTE_COUNT * 8;
            let table = DeviceMapping::new(addr, len)?;
            if !mapped(table.base(), addr, len) {
                return None;
            }
            Some(table)
        } else {
            None
        };
        let pages = if logical { execlists::PAGES } else { 3 };
        let phys = physical::alloc_contiguous(pages)?.as_u64();
        let mut dev = Self {
            grant,
            regs,
            ggtt64,
            pages,
            phys,
            cpu: 0,
            retained: false,
        };
        if phys == 0 || phys > (1u64 << 32) - pages as u64 * 4096 {
            return None;
        }
        let ptr = physmap::phys_to_virt(PhysAddr::new(phys))?;
        if !mapped(ptr as u64, phys, pages * PAGE) {
            return None;
        }
        // Private contiguous pages with WB CPU mapping. The Gen6/7 PTEs
        // select coherent LLC. Clear all padding before GPU access.
        unsafe {
            core::ptr::write_bytes(ptr, 0, pages * PAGE);
        }
        fence(Ordering::SeqCst);
        dev.cpu = ptr as usize;
        Some(dev)
    }
}

impl Hardware for Device {
    fn read(&self, reg: u32) -> u32 {
        if reg as usize >= MMIO || reg & 3 != 0 {
            return u32::MAX;
        }
        unsafe { ((self.regs.base() + u64::from(reg)) as *const u32).read_volatile() }
    }
    fn write(&mut self, reg: u32, value: u32) {
        if reg as usize >= MMIO || reg & 3 != 0 {
            return;
        }
        unsafe {
            ((self.regs.base() + u64::from(reg)) as *mut u32).write_volatile(value);
        }
    }
    fn micros(&self) -> u64 {
        pit::elapsed_100ns() / 10
    }
    fn physical(&self) -> u64 {
        self.phys
    }
    fn valid(&self) -> bool {
        self.grant.identity()
    }
    fn command(&mut self, i: usize, value: u32) {
        assert!(i < PAGE / 4);
        unsafe {
            (self.cpu as *mut u32).add(i).write_volatile(value);
        }
    }
    fn scratch(&self, i: usize) -> u32 {
        assert!(i < PAGE / 4);
        let value = unsafe { ((self.cpu + 2 * PAGE) as *const u32).add(i).read_volatile() };
        fence(Ordering::Acquire);
        value
    }
    fn retain_pages(&mut self) {
        self.retained = true;
    }
}
impl Drop for Device {
    fn drop(&mut self) {
        if !self.retained {
            for i in 0..self.pages as u64 {
                physical::free_frame(PhysAddr::new(self.phys + i * 4096));
            }
        }
    }
}

pub(super) fn acquire(dev: &PciDevice, fb: &FramebufferInfo) -> Option<impl super::bcs::Lease> {
    legacy::acquire(dev, fb, Device::take(dev)?)
}

impl execlists::LogicalIo for Device {
    fn pte(&self, index: usize) -> u64 {
        assert!(index < execlists::PTE_COUNT);
        let table = self.ggtt64.as_ref().unwrap();
        unsafe { (table.base() as *const u64).add(index).read_volatile() }
    }
    fn map(&mut self, index: usize, value: u64) {
        assert!(index < execlists::PTE_COUNT);
        let table = self.ggtt64.as_ref().unwrap();
        unsafe { (table.base() as *mut u64).add(index).write_volatile(value) }
    }
    fn store(&mut self, page: usize, i: usize, value: u32) {
        assert!(page < self.pages && i < PAGE / 4);
        unsafe {
            (self.cpu as *mut u32)
                .add(page * 1024 + i)
                .write_volatile(value);
        }
    }
    fn load(&self, page: usize, i: usize) -> u32 {
        assert!(page < self.pages && i < PAGE / 4);
        unsafe {
            (self.cpu as *const u32)
                .add(page * 1024 + i)
                .read_volatile()
        }
    }
}

pub(super) fn logical(
    dev: &PciDevice,
    fb: &FramebufferInfo,
) -> Option<alloc::boxed::Box<dyn super::super::firmware::Blitter>> {
    if Encoding::for_id(dev.device_id) != Some(Encoding::Wide) {
        return None;
    }
    let blitter = Device::take(dev).and_then(|io| execlists::probe(dev, fb, io));
    crate::serial_println!(
        "Intel {:04x} BCS execlists: {}",
        dev.device_id,
        if blitter.is_some() {
            "fill, copy and CSB verified"
        } else {
            "unavailable, keeping CPU rendering"
        },
    );
    blitter
}
