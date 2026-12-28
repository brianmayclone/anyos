//! Opt-in Intel VT-d DMA remapping for a single boot-time DMA owner.
//! Neither VMX nor a specific CPUID vendor is required. Firmware advertises
//! the remapping hardware through DMAR. No device assignment to guests here.

mod layout;
pub(crate) use layout::{all_units_idle, enumerate_registers, parse, Access, Result, Unit, LIVE};
use layout::{Capabilities, Tables, BASE, PAGES};

use super::{acpi::AcpiInfo, cpuid::cpuid, pad_host::DeviceMapping, pit};
use crate::boot_info::{BootInfo, E820_TYPE_RESERVED};
use crate::drivers::pci::{self, PciDevice};
use crate::memory::{address::PhysAddr, physical, physmap, virtual_mem, FRAME_SIZE};
use core::sync::atomic::{fence, Ordering};

const GCMD: usize = 0x18;
const GSTS: usize = 0x1c;
const RTADDR: usize = 0x20;
const CCMD: usize = 0x28;
const PMEN: usize = 0x64;
const TE: u32 = 1 << 31;
const SRTP: u32 = 1 << 30;
const CFI: u32 = 1 << 23;
const INV: u64 = 1 << 63;

/// None means ordinary boot. An explicit request must never silently become
/// ordinary DMA, including on machines without ACPI or VT-d hardware.
pub(crate) type Request = Option<Result<Unit>>;

pub(crate) fn e1000_request(boot: &BootInfo, acpi: Option<&AcpiInfo>) -> Request {
    let params = boot.boot_params;
    let params = params.split(|b| *b == 0).next()?;
    if !params
        .split(u8::is_ascii_whitespace)
        .any(|p| p == b"vtd=e1000")
    {
        return None;
    }
    let unit = acpi.and_then(|a| a.dmar).unwrap_or(Err("no DMAR"));
    Some(unit.and_then(|u| {
        // A corrupt register base must not be used to write into system RAM.
        let bits = cpuid(0x8000_0008, 0).0 & 255;
        if !(32..=52).contains(&bits) || u.registers >= 1u64 << bits {
            return Err("unaddressable DRHD registers");
        }
        for region in unsafe { boot.memory_map() } {
            if region.entry_type != E820_TYPE_RESERVED
                && region.base_addr < u.registers + 4096
                && region.base_addr.saturating_add(region.length) > u.registers
            {
                return Err("DRHD overlaps system memory");
            }
        }
        Ok(u)
    }))
}

/// The present status of the unit whose registers are mapped here
pub(crate) fn status(mapping: &DeviceMapping) -> u32 {
    layout::status(&Registers(mapping.base() as usize))
}

/// Firmware may leave a unit on that protected the computer while it started.
/// Its tables describe nothing that the drivers here use, so it is switched
/// off before the first of them. Later nobody but the owner may do that.
pub(crate) fn take_from_firmware(acpi: Option<&AcpiInfo>) {
    let Some(result) = acpi.and_then(|a| a.dmar_registers.as_ref()) else { return };
    let registers = match result {
        Ok(registers) => registers,
        Err(why) => {
            crate::serial_println!("[vt-d] table not usable: {}", why);
            return;
        }
    };
    for &base in registers {
        let Some(mapping) = DeviceMapping::new(base, FRAME_SIZE) else {
            crate::serial_println!("[vt-d] unit {:#x} lies in used memory", base);
            continue;
        };
        let (before, after) = layout::release(&Registers(mapping.base() as usize));
        crate::serial_println!("[vt-d] unit {:#x} status {:#x}, now {:#x}", base, before, after);
    }
}

struct Registers(usize);

impl layout::Window for Registers {
    fn read(&self, offset: usize) -> u32 {
        self.read32(offset)
    }
    fn write(&self, offset: usize, value: u32) {
        self.write32(offset, value)
    }
    fn wait(&self, ready: impl Fn() -> bool) -> bool {
        Registers::wait(self, ready)
    }
}

impl Registers {
    fn read32(&self, off: usize) -> u32 {
        unsafe { ((self.0 + off) as *const u32).read_volatile() }
    }

    fn write32(&self, off: usize, value: u32) {
        unsafe { ((self.0 + off) as *mut u32).write_volatile(value) }
    }

    fn read64(&self, off: usize) -> u64 {
        unsafe { ((self.0 + off) as *const u64).read_volatile() }
    }

    fn write64(&self, off: usize, value: u64) {
        unsafe { ((self.0 + off) as *mut u64).write_volatile(value) }
    }

    fn wait(&self, ready: impl Fn() -> bool) -> bool {
        // BSP, before timer interrupts. Bound both elapsed cycles and probes.
        let start = pit::rdtsc();
        let budget = (pit::tsc_hz() / 4).max(10_000_000);
        for _ in 0..1_000_000 {
            if ready() {
                return true;
            }
            if pit::rdtsc().wrapping_sub(start) > budget {
                break;
            }
            core::hint::spin_loop();
        }
        false
    }

    fn invalidate(&self, offset: usize, request: u64, actual_shift: u32) -> bool {
        self.write64(offset, INV | request);
        self.wait(|| self.read64(offset) & INV == 0)
            && (self.read64(offset) >> actual_shift) & 3 == 1
    }
}

/// Prepared before the scheduler starts. Only boot devices directly on
/// bus 0 are supported. Do not guess requester aliases through bridges.
pub(crate) struct Controller {
    regs: Registers,
    unit: Unit,
    caps: Capabilities,
    cache_line: usize,
    requester: u8,
    present: [bool; 256],
}

pub(crate) enum ActivationError {
    BeforePublish(&'static str),
    AfterPublish(&'static str),
}

impl Controller {
    pub fn prepare(request: Result<Unit>, device: &PciDevice) -> Result<Self> {
        let (bus, dev, func) = (device.bus, device.device, device.function);
        let cmd = pci::pci_config_read16(bus, dev, func, 4);
        pci::pci_config_write32(bus, dev, func, 4, u32::from(cmd & !4));
        if pci::pci_config_read16(bus, dev, func, 4) & 4 != 0 {
            return Err("could not disable bus mastering");
        }
        let unit = request?;
        if bus != 0 || func != 0 || device.header_type != 0 {
            return Err("requires a single-function endpoint on bus 0");
        }
        if !unit.covers((dev << 3) | func) {
            return Err("E1000 requester outside DRHD scope");
        }
        let mut present = [false; 256];
        for p in pci::devices() {
            if p.bus != 0 || p.header_type & 0x7f != 0 {
                return Err("PCI bridges and secondary buses unsupported");
            }
            present[((p.device << 3) | p.function) as usize] = true;
        }

        let addr =
            virtual_mem::map_mmio(PhysAddr::new(unit.registers), 1).ok_or("cannot map DRHD")?;
        if virtual_mem::virt_to_phys(addr) != Some(unit.registers) {
            return Err("DRHD mapping mismatch");
        }
        let regs = Registers(addr.as_u64() as usize);
        let cap = regs.read64(8);
        let caps = Capabilities::new(regs.read32(0), cap, regs.read64(16))?;
        if u64::from(unit.host_bits) > 30 + 9 * caps.aw {
            return Err("pass-through address width too small");
        }
        // Never disable another owner's translation, protected-memory regions,
        // interrupt remapping, or queued invalidation.
        if regs.read32(GSTS) & !CFI != 0
            || regs.read64(RTADDR) != 0
            || regs.read64(CCMD) & INV != 0
            || regs.read64(caps.iotlb) & INV != 0
            || (cap & 0x60 != 0 && regs.read32(PMEN) & 0x8000_0001 != 0)
        {
            return Err("remapping hardware in use");
        }
        let (_, ebx, _, edx) = cpuid(1, 0);
        let cache_line = ((ebx >> 8) & 255) as usize * 8;
        if caps.flush_tables && (edx & (1 << 19) == 0 || !cache_line.is_power_of_two()) {
            return Err("noncoherent remapper without CLFLUSH");
        }
        Ok(Self {
            regs,
            unit,
            caps,
            cache_line,
            requester: (dev << 3) | func,
            present,
        })
    }

    /// Install one immutable second-stage domain. Page i maps at BASE+i*4096.
    ///
    /// # Safety
    /// Pages are exclusively owned DMA frames. Keep them pinned for
    /// the lifetime of the hardware, including on an uncertain command timeout.
    /// The requester must remain quiescent until this returns success.
    pub unsafe fn activate(
        self,
        pages: impl Iterator<Item = (u64, Access)>,
    ) -> core::result::Result<u64, ActivationError> {
        use ActivationError::{AfterPublish, BeforePublish};
        let phys =
            physical::alloc_contiguous(PAGES).ok_or(BeforePublish("no memory for VT-d tables"))?;
        let root = phys.as_u64();
        let ptr = physmap::phys_to_virt_or_identity(phys);
        ptr.write_bytes(0, PAGES * FRAME_SIZE);
        let tables = &mut *ptr.cast::<Tables>();
        let count = match tables.populate(
            root,
            self.unit,
            self.caps,
            self.requester,
            &self.present,
            pages,
        ) {
            Ok(count) => count,
            Err(e) => {
                for i in 0..PAGES {
                    physical::free_frame(PhysAddr::new(root + (i * FRAME_SIZE) as u64));
                }
                return Err(BeforePublish(e));
            }
        };
        if self.caps.flush_tables {
            for i in (0..PAGES * FRAME_SIZE).step_by(self.cache_line) {
                core::arch::asm!("clflush [{}]", in(reg) ptr.add(i), options(nostack, preserves_flags));
            }
        }
        fence(Ordering::SeqCst);

        // These pages are permanently pinned once their address is published.
        // Global invalidations also perform a required write-buffer flush.
        let r = &self.regs;
        let preserve = r.read32(GSTS) & CFI;
        r.write64(RTADDR, root);
        r.write32(GCMD, preserve | SRTP);
        if !r.wait(|| r.read32(GSTS) & SRTP != 0) || r.read64(RTADDR) != root {
            return Err(AfterPublish("root pointer not acknowledged"));
        }
        if !r.invalidate(CCMD, 1 << 61, 59) {
            return Err(AfterPublish("context cache invalidation failed"));
        }
        if !r.invalidate(self.caps.iotlb, (1 << 60) | self.caps.drain, 57) {
            return Err(AfterPublish("IOTLB invalidation failed"));
        }
        r.write32(GCMD, preserve | TE);
        if !r.wait(|| r.read32(GSTS) & TE != 0) {
            return Err(AfterPublish("translation enable not acknowledged"));
        }
        crate::serial_println!(
            "[vt-d] active 00:{:02x}.{} domain=2 levels={} pages={} iova={:#x} root={:#x}",
            self.requester >> 3,
            self.requester & 7,
            self.caps.aw + 2,
            count,
            BASE,
            root
        );
        Ok(BASE)
    }
}
