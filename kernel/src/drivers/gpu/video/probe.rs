//! One-shot native GPU boot, before external drivers and secondary CPUs.
//! Only the selected PCI function gets active initialization. The staging
//! entry does no GPU I/O, even if a supported device is present.
use super::{
    boot_layout::{self, Map, Mode},
    *,
};
use crate::{
    boot_info::BootInfo,
    drivers::{
        gpu::{amd_fb, nvidia_fb},
        pci,
    },
    memory::{address::PhysAddr, virtual_mem},
    sync::spinlock::Spinlock,
};
use alloc::vec::Vec;

static CHECKS: Spinlock<Vec<(u32, u32, u32)>> = Spinlock::new(Vec::new());
static STAGE: Spinlock<Option<[u32; 2]>> = Spinlock::new(None);
static WINDOW: Spinlock<Option<Window>> = Spinlock::new(None);

struct Window {
    map: Map,
    vfct: crate::arch::x86::acpi::Vfct,
    owner: Option<(u32, u32)>,
    pages: Vec<(u64, usize)>,
}

impl Window {
    fn owns(&self, p: &PciDevice) -> bool {
        let i = identify(p);
        self.owner == Some((i.pci_id, i.location))
    }
}

pub fn status(info: Info) -> u32 {
    CHECKS
        .lock()
        .iter()
        .find(|r| (r.0, r.1) == (info.pci_id, info.location))
        .map(|r| r.2)
        .unwrap_or(0)
}

pub fn staged() -> Option<[u32; 2]> {
    *STAGE.lock()
}

fn stage(name: &str, prepare: fn() -> u32) -> u32 {
    let before = dma::outstanding_pages();
    let mut result = prepare();
    let after = dma::outstanding_pages();
    if before != after {
        result |= FAULT;
    }
    crate::serial_println!(
        "GPU-STAGE {} checks={:08x} image={} staged={} released={}",
        name,
        result,
        result & IMAGE_OK != 0,
        result & DMA_STAGED != 0,
        before == after
    );
    result
}

pub(crate) fn init(boot: &BootInfo, mut acpi: Option<&mut crate::arch::x86::acpi::AcpiInfo>) {
    if !boot.validate() {
        return;
    }
    let choice = boot_layout::mode(&boot.boot_params);
    if choice == Mode::Stage {
        let amd = stage("amd", amd_fb::stage_vcn);
        let nv = stage("nvidia", nvidia_fb::stage_gsp);
        *STAGE.lock() = Some([amd, nv]);
        return;
    }
    if choice == Mode::Off {
        return;
    }
    if boot.memory_map_addr == 0 || !(1..1024).contains(&{ boot.memory_map_count }) {
        crate::serial_println!("GPU-INIT missing or truncated memory map");
        return;
    }
    let bits = crate::arch::x86::cpuid::cpuid(0x80000008, 0).0 & 255;
    let Some(map) = Map::from_boot(boot, unsafe { boot.memory_map() }, bits) else {
        crate::serial_println!("GPU-INIT invalid boot memory map, skipping native engines");
        return;
    };
    let devices = pci::devices();
    let radeon = |p: &PciDevice| {
        p.vendor_id == 0x1002 && amd_fb::compute::radeon::family(p.device_id).is_some()
    };
    let matching = |p: &&PciDevice| {
        p.class_code == 3
            && p.header_type & 0x7f == 0
            && match choice {
                Mode::Amd => radeon(p),
                Mode::Nvidia => {
                    p.vendor_id == 0x10de && nvidia_fb::identity::family(p.device_id).is_some()
                }
                _ => false,
            }
    };
    // A vendor menu entry selects a single physical function. Never start
    // every card on a multi-GPU system just because they share a PCI ID.
    let count = devices.iter().filter(matching).count();
    if choice != Mode::Normal && count != 1 {
        crate::serial_println!("GPU-INIT {:?} matches={} active=false", choice, count);
    }
    *WINDOW.lock() = Some(Window {
        map,
        vfct: acpi.as_deref_mut().and_then(|a| a.vfct.take()),
        owner: None,
        pages: Vec::new(),
    });
    for p in devices
        .iter()
        .filter(|d| d.class_code == 3 && d.header_type & 0x7f == 0)
    {
        let i = identify(p);
        let requested = matching(&p);
        // Inventory is independent of encoding. Never run the firmware
        // handoff on a card that only has a read-only discovery path.
        let hybrid = boot_layout::hybrid_inventory(
            choice, boot.gop_owner(), (p.vendor_id, p.device_id), p.bus,
        ) && devices.iter().any(|d| {
            (d.bus, d.device, d.function) == (0, 2, 0)
                && (d.vendor_id, d.device_id, d.class_code) == (0x8086, 0x9b41, 3)
        });
        let inventory = hybrid || requested
            && (i.backend == BACKEND_NONE || (choice == Mode::Nvidia && p.device_id != 0x2b85));
        if i.backend == BACKEND_NONE && !inventory {
            continue;
        }
        if choice != Mode::Normal && !requested {
            continue;
        }
        let active = requested && count == 1;
        if active && !inventory {
            if let Some(info) = acpi.as_deref() {
                super::handoff::diagnose(boot, info, p);
            }
        }
        if let Some(window) = WINDOW.lock().as_mut() {
            window.owner = Some((i.pci_id, i.location));
        }
        let mut flags = if requested { INIT_REQUESTED } else { 0 };
        let reg = if radeon(p) { 5 } else { 0 };
        if requested && !active {
            flags |= IN_USE;
        } else if page(p, reg, 0).is_none() {
            flags |= MMIO_UNAVAILABLE;
        } else if inventory && radeon(p) {
            flags |= amd_fb::probe_inventory(p);
        } else if i.backend == BACKEND_VCN {
            flags |= amd_fb::boot_video(p, active);
        } else {
            let chip = nvidia(p, requested || hybrid);
            if chip {
                flags |= CHIP_OK;
            } else {
                flags |= UNSUPPORTED;
            }
            if p.device_id == 0x2b85 {
                flags |= nvidia_fb::probe_gsp(p, chip, active && chip);
            } else if chip && inventory && (p.vendor_id, p.device_id) == (0x10de, 0x1d34) {
                flags |= nvidia_fb::gp108::check(i.pci_id);
            } else if !inventory {
                flags |= UNSUPPORTED;
            }
        }
        CHECKS.lock().push((i.pci_id, i.location, flags));
        crate::serial_println!(
            "GPU-INIT {:02x}:{:02x}.{} {:04x}:{:04x} requested={} chip={} image={} checks={:08x}",
            p.bus,
            p.device,
            p.function,
            p.vendor_id,
            p.device_id,
            requested,
            flags & CHIP_OK != 0,
            flags & IMAGE_OK != 0,
            flags
        );
    }
    // map_mmio pages are permanent. Drop only the lookup and boot map,
    // closing this boot-only interface before any new driver can run.
    *WINDOW.lock() = None;
}

// Check the live function and both halves of a 64-bit BAR. Never resize
// a live BAR or turn on memory decoding to perform a probe.
fn current(p: &PciDevice, bar: usize) -> bool {
    let read = |reg| pci::pci_config_read32(p.bus, p.device, p.function, reg);
    boot_layout::live_bar(p.vendor_id, p.device_id, &p.bars, bar, read)
}

/// Consume the temporary ACPI table only for the selected AMD adapter.
/// Extracting the ROM grants no access to VRAM. ATOM and the live memory
/// controllers still have to agree about the allocation.
pub(crate) fn vfct(p: &PciDevice) -> Result<Option<Vec<u8>>, u32> {
    let table = {
        let mut guard = WINDOW.lock();
        let window = guard.as_mut().ok_or(IN_USE)?;
        if !window.owns(p) || (p.vendor_id, p.device_id) != (0x1002, 0x13c0) {
            return Err(IN_USE);
        }
        window.vfct.take()
    };
    let Some(table) = table else { return Ok(None) };
    let mut bytes = table.map_err(|reason| {
        crate::serial_println!("AMD: {}", reason);
        FAULT
    })?;
    let sub = pci::pci_config_read32(p.bus, p.device, p.function, 0x2c);
    if sub == u32::MAX || !current(p, 5) {
        return Err(MMIO_UNAVAILABLE);
    }
    let selected = super::vfct::vbios(
        &bytes,
        [p.bus, p.device, p.function],
        identify(p).pci_id,
        sub,
    )
    .map_err(|why| {
        crate::serial_println!("AMD: rejected ACPI VFCT ({})", why);
        FAULT
    })?;
    let Some(range) = selected else {
        return Ok(None);
    };
    let n = range.len();
    bytes.copy_within(range, 0);
    bytes.truncate(n);
    crate::serial_println!("AMD: ACPI VFCT matched PCI function, {} ROM bytes", n);
    Ok(Some(bytes))
}

pub(crate) fn page(p: &PciDevice, bar: usize, offset: usize) -> Option<*mut u32> {
    let base = boot_layout::register_page(p.vendor_id, p.device_id, &p.bars, bar, offset).or_else(
        || {
            if bar == 0 && p.vendor_id == 0x10de {
                let chip = nvidia_fb::identity::family(p.device_id)?;
                if chip.allows_page(offset) {
                    return boot_layout::nvidia_inventory_page(&p.bars, offset);
                }
            }
            if bar != 5 || p.vendor_id != 0x1002 {
                return None;
            }
            amd_fb::compute::radeon::family(p.device_id)?;
            boot_layout::radeon_inventory_page(&p.bars, offset)
        },
    )?;
    {
        let guard = WINDOW.lock();
        let w = guard.as_ref()?;
        if !w.owns(p) {
            return None;
        }
        if let Some(&(_, mapped)) = w.pages.iter().find(|(phys, _)| *phys == base) {
            return Some(mapped as *mut u32);
        }
        if !w.map.mmio(base, 4096) {
            return None;
        }
    }
    if !current(p, bar) {
        return None;
    }
    let virt = virtual_mem::map_mmio(PhysAddr::new(base), 1)?;
    if virtual_mem::virt_to_phys(virt) != Some(base) {
        return None;
    }
    WINDOW
        .lock()
        .as_mut()?
        .pages
        .push((base, virt.as_u64() as usize));
    Some(virt.as_u64() as *mut u32)
}

pub(crate) fn reserved_vram(p: &PciDevice, base: u64, bytes: u64) -> bool {
    (p.vendor_id, p.device_id) == (0x1002, 0x13c0)
        && WINDOW
            .lock()
            .as_ref()
            .is_some_and(|w| w.owns(p) && w.map.uma(base, bytes))
}

pub(crate) fn outside_scanout(p: &PciDevice, offset: u64, bytes: u64) -> bool {
    if (p.vendor_id, p.device_id) != (0x1002, 0x13c0) || !current(p, 0) {
        return false;
    }
    let Some(bar) = boot_layout::memory_bar(&p.bars, 0) else {
        return false;
    };
    let Some(conf) = page(p, 5, 0x3000) else {
        return false;
    };
    let mib = unsafe { conf.add(0x1e3).read_volatile() };
    (1..=65536).contains(&mib)
        && WINDOW.lock().as_ref().is_some_and(|w| {
            w.owns(p)
                && w.map
                    .outside_scanout(bar, (mib as u64) << 20, offset, bytes)
        })
}

static NV_MEMORY: Spinlock<Option<(u32, u32, u64)>> = Spinlock::new(None);

pub(crate) fn nvidia_memory(id: u32, location: u32) -> Option<u64> {
    (*NV_MEMORY.lock())
        .filter(|v| (v.0, v.1) == (id, location))
        .map(|v| v.2)
}

fn nvidia(p: &PciDevice, measure: bool) -> bool {
    let Some((chip, bytes)) = nvidia_fb::identity::inspect(p.device_id, |reg| {
        if reg != 0 && !measure {
            return None;
        }
        let base = page(p, 0, reg & !4095)?;
        Some(unsafe { base.add((reg & 4095) / 4).read_volatile() })
    }) else {
        return false;
    };
    if !current(p, 0) {
        return false;
    }
    if let Some(size) = bytes {
        let i = identify(p);
        *NV_MEMORY.lock() = Some((i.pci_id, i.location, size));
    }
    crate::serial_println!(
        "NVIDIA: {} confirmed, framebuffer MiB={:?}",
        chip.name,
        bytes.map(|b| b >> 20)
    );
    true
}
