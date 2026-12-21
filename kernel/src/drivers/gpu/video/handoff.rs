//! Shared DMA admission for the GC 10.3.6 and GB202 owners.
//! PCI configuration reads never stop another driver or take the controller.
//! Only a platform owner that drained firmware DMA can create a Lease.
use super::boot_layout::{self, Map, Mode};
use crate::{
    arch::x86::{
        acpi::{AcpiInfo, McfgSegment},
        amdvi::{self, isolation, Result, Scope},
        cpuid::cpuid,
    },
    boot_info::{pci as firmware, BootInfo},
    drivers::{
        framebuffer,
        pci::{self, PciDevice},
    },
    memory::{address::PhysAddr, virtual_mem},
};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

fn id(p: &PciDevice) -> u16 {
    (p.bus as u16) << 8 | (p.device as u16) << 3 | p.function as u16
}
fn cfg(bdf: u16, off: u8) -> u32 {
    pci::pci_config_read32((bdf >> 8) as u8, (bdf >> 3) as u8 & 31, bdf as u8 & 7, off)
}
fn selected(boot: &BootInfo, p: &PciDevice) -> bool {
    let choice = boot_layout::mode(&boot.boot_params);
    p.class_code == 3
        && p.bus != 0
        && p.device == 0
        && p.function == 0
        && p.header_type & 127 == 0
        && matches!(
            (choice, p.vendor_id, p.device_id),
            (Mode::Amd, 0x1002, 0x13c0) | (Mode::Nvidia, 0x10de, 0x2b85)
        )
        && framebuffer::info().and_then(|fb| fb.gop_owner) == Some((p.bus, 0, 0))
}

#[derive(Clone, Copy)]
struct Function {
    bdf: u16,
    ptr: usize,
    identity: u32,
    class_rev: u32,
}
impl Function {
    fn open(m: &McfgSegment, map: &Map, bdf: u16) -> Result<Self> {
        let phys = isolation::ecam(m.base_address, m.end_bus, bdf)?;
        if !map.mmio(phys, 4096) {
            return Err("invalid ECAM aperture");
        }
        let addr = virtual_mem::map_mmio(PhysAddr::new(phys), 1).ok_or("no ECAM mapping")?;
        if virtual_mem::virt_to_phys(addr) != Some(phys) {
            return Err("ECAM mapping mismatch");
        }
        let f = Self {
            bdf,
            ptr: addr.as_u64() as usize,
            identity: cfg(bdf, 0),
            class_rev: cfg(bdf, 8),
        };
        if f.identity as u16 == 0xffff || f.identity == 0 || !f.current() {
            return Err("stale ECAM identity");
        }
        Ok(f)
    }
    fn read(self, off: u16) -> u32 {
        debug_assert!(off <= 4092 && off % 4 == 0);
        unsafe { ((self.ptr + off as usize) as *const u32).read_volatile() }
    }
    fn current(self) -> bool {
        self.read(0) == self.identity && self.read(8) == self.class_rev
    }
    fn link(self) -> Result<isolation::Link> {
        if !self.current() {
            return Err("PCIe device changed");
        }
        isolation::inspect(|n| self.read(n))
    }
}

struct Path {
    root: Function,
    gpu: Function,
    peers: [Option<Function>; 7],
}
impl Path {
    fn discover(boot: &BootInfo, acpi: &AcpiInfo, p: &PciDevice) -> Result<Self> {
        if !selected(boot, p) || acpi.dmar.is_some() || !acpi.mcfg_trusted {
            return Err("unconfirmed GPU owner or ECAM");
        }
        let [m] = acpi.mcfg_segments.as_slice() else {
            return Err("ambiguous MCFG");
        };
        if m.segment_group != 0 || m.start_bus != 0 {
            return Err("unsupported PCI segment");
        }
        let scope = scope(acpi)?;
        if !scope.covers(id(p)) {
            return Err("GPU outside IVHD scope");
        }
        let map = memory(boot)?;
        if !map.mmio(scope.unit.registers, 16384) {
            return Err("reserved AMD-Vi aperture");
        }
        let mut bridge = None;
        for d in pci::devices() {
            if d.class_code != 6 || d.subclass != 4 {
                continue;
            }
            let buses = cfg(id(&d), 0x18);
            if ((buses >> 8) as u8..=(buses >> 16) as u8).contains(&p.bus) {
                if d.bus != 0
                    || buses as u8 != 0
                    || buses >> 8 & 0xffff != u32::from(p.bus) * 257
                    || bridge.replace(id(&d)).is_some()
                {
                    return Err("non-direct PCIe path");
                }
            }
        }
        let root = Function::open(m, &map, bridge.ok_or("no direct root port")?)?;
        let gpu = Function::open(m, &map, id(p))?;
        if gpu.identity != u32::from(p.vendor_id) | (u32::from(p.device_id) << 16)
            || gpu.class_rev as u8 != p.revision_id
            || gpu.class_rev >> 24 != 3
        {
            return Err("GPU identity mismatch");
        }
        let mut peers = [None; 7];
        // Inspect all possible devfns, including ARI aliases beyond function 7.
        for f in 1..=255 {
            let bdf = id(p) | f;
            if cfg(bdf, 0) as u16 == 0xffff {
                continue;
            }
            if f > 7 || !scope.covers(bdf) || p.header_type & 0x80 == 0 {
                return Err("unknown peer requester");
            }
            peers[f as usize - 1] = Some(Function::open(m, &map, bdf)?);
        }
        Ok(Self { root, gpu, peers })
    }
    fn check(&self) -> Result<u8> {
        let bus = self.gpu.bdf >> 8;
        if self.root.read(0x18) & 0xffffff != u32::from(bus) * 0x10100 {
            return Err("bridge changed");
        }
        let mut mask = 0;
        for (i, p) in self.peers.iter().enumerate() {
            if p.is_some() {
                mask |= 2 << i;
            }
        }
        let blocked = isolation::blocked(self.root.link()?, self.gpu.link()?, mask)?;
        for p in self.peers.iter().flatten() {
            let other = p.link()?;
            if other.root || (blocked != 0 && (other.translations || other.busy)) {
                return Err("active PCIe sibling");
            }
        }
        Ok(blocked)
    }
}

fn memory(boot: &BootInfo) -> Result<Map> {
    if !boot.validate()
        || boot.memory_map_addr == 0
        || !(1..1024).contains(&{ boot.memory_map_count })
    {
        return Err("unverified memory map");
    }
    Map::from_boot(
        boot,
        unsafe { boot.memory_map() },
        cpuid(0x80000008, 0).0 & 255,
    )
    .ok_or("invalid memory map")
}
fn scope(acpi: &AcpiInfo) -> Result<&Scope> {
    acpi.ivrs
        .as_ref()
        .ok_or("no IVRS")?
        .as_ref()
        .map_err(|e| *e)
}
/// The bootstrap processor still owns the original low handoff page.
/// An old loader, incomplete list or any changed identity fails closed.
fn inventory(boot: &BootInfo) -> Result<firmware::Status> {
    if boot.boot_mode != 1
        || boot._padding != firmware::TAG
        || boot as *const BootInfo as usize != 0x9000
    {
        return Err("no PCI handoff record");
    }
    let (b, d, f) = boot.gop_owner().ok_or("no GOP owner")?;
    let owner = u16::from_be_bytes([b, (d << 3) | f]);
    // SAFETY: the tagged loader appends this bounded structure within
    // the same identity-mapped, reserved 4 KiB page as the boot block.
    let record = unsafe { &*((0x9000 + firmware::OFFSET) as *const firmware::Inventory) };
    let devices = pci::devices();
    record.compare(owner, devices.len(), |bdf| {
        if !devices.iter().any(|p| id(p) == bdf) {
            return Err("firmware PCI requester missing");
        }
        firmware::Function::sample(bdf, false, |off| Some(cfg(bdf, off)))
    })
}

/// Before binding native PCI drivers, establish the firmware-to-kernel
/// inventory match. Neither a boot option nor a flush proves SMM release.
pub(crate) fn early(boot: &BootInfo, acpi: Option<&AcpiInfo>) {
    #[cfg(not(test))]
    crate::drivers::gpu::intel_fb::native::prepare(acpi);
    if !matches!(
        boot_layout::mode(&boot.boot_params),
        Mode::Amd | Mode::Nvidia
    ) {
        return;
    }
    let observed = inventory(boot);
    crate::serial_println!("[gpu-pci] UEFI inventory {:?}", observed);
    if !observed.as_ref().is_ok_and(|s| s.drained()) {
        crate::serial_println!("[gpu-pci] firmware DMA handoff withheld");
    }
    let Some(acpi) = acpi else {
        return;
    };
    if acpi.dmar.is_some() || acpi.ivrs.is_none() || observed.is_err() {
        return;
    }
    let result = scope(acpi).and_then(|scope| {
        if !memory(boot)?.mmio(scope.unit.registers, 16384) {
            return Err("invalid aperture");
        }
        unsafe { amdvi::Controller::observe(boot, scope) }
    });
    crate::serial_println!("[gpu-pci] AMD-Vi read-only address bits {:?}", result);
}

/// Read-only diagnostics for an explicitly selected physical boot adapter.
pub(super) fn diagnose(boot: &BootInfo, acpi: &AcpiInfo, p: &PciDevice) {
    if !selected(boot, p) || acpi.ivrs.is_none() {
        return;
    }
    let result = Path::discover(boot, acpi, p).and_then(|path| path.check());
    crate::serial_println!(
        "GPU-INIT AMD-Vi PCIe isolation {:?}, controller unclaimed",
        result
    );
}

fn drained() -> Result<()> {
    for d in pci::devices() {
        let f = firmware::Function::sample(id(&d), false, |off| Some(cfg(id(&d), off)))?;
        if f.id != u32::from(d.vendor_id) | (u32::from(d.device_id) << 16)
            || f.header != d.header_type || f.class_rev as u8 != d.revision_id || f.armed()
        {
            return Err("controller still has active DMA");
        }
    }
    Ok(())
}

pub(crate) struct Lease {
    path: Path,
    domain: amdvi::Domain,
    blocked: u8,
    bytes: u64,
    lost: AtomicBool,
    frames: Vec<(u64, u64)>,
}

impl Lease {
    /// # Safety
    /// The caller has stopped and drained every bus master under this
    /// controller, excluded firmware/SMM, device hotplug and concurrent PCI
    /// access and satisfied Controller::take's memory and ownership contract.
    /// Keep all peers in the returned isolation group reserved until reset.
    pub unsafe fn take(boot: &BootInfo, acpi: &AcpiInfo, p: &PciDevice) -> Result<Self> {
        if !inventory(boot)?.drained() {
            return Err("firmware did not drain PCI DMA");
        }
        let bytes = match (p.vendor_id, p.device_id) {
            (0x1002, 0x13c0) => crate::drivers::gpu::amd_fb::compute::gfx1036::queue::BYTES as u64,
            (0x10de, 0x2b85) => 512 << 20,
            _ => return Err("unsupported boot GPU"),
        };
        let path = Path::discover(boot, acpi, p)?;
        let blocked = path.check()?;
        drained()?;
        let mut domain = amdvi::Controller::take(boot, scope(acpi)?)?.claim(p, bytes, 47, 4096)?;
        domain.block_peers(blocked)?;
        if path.check()? != blocked {
            return Err("PCIe group changed");
        }
        drained()?;
        domain.handoff()?;
        Ok(Self {
            path,
            domain,
            blocked,
            bytes,
            lost: AtomicBool::new(false),
            frames: Vec::new(),
        })
    }
    pub fn matches(&self, p: &PciDevice, bytes: u64) -> bool {
        let g = self.path.gpu;
        self.bytes == bytes
            && g.bdf == id(p)
            && g.identity == u32::from(p.vendor_id) | (u32::from(p.device_id) << 16)
            && g.class_rev as u8 == p.revision_id
            && self.domain.blocked()
            && !self.faulted()
    }
    pub fn base(&self) -> u64 {
        self.domain.base()
    }
    /// # Safety
    /// Only driver-owned coherent pages. Retain all pins until retire succeeds.
    pub unsafe fn map(&mut self, phys: u64, io: u64, len: usize, write: bool) -> bool {
        let Some(end) = phys.checked_add(len as u64) else {
            return false;
        };
        let slot = self.frames.partition_point(|&(start, _)| start < phys);
        if (slot > 0 && self.frames[slot - 1].1 > phys)
            || self.frames.get(slot).is_some_and(|x| x.0 < end)
            || self.frames.try_reserve(1).is_err()
            || self.faulted()
            || self.domain.map_at(phys, io, len as u64, write).is_err()
        {
            return false;
        }
        self.frames.insert(slot, (phys, end));
        true
    }
    /// # Safety
    /// After handoff. The owner has stopped both GPU engines
    /// and holds the device through publication and bus master enable.
    pub unsafe fn commit(&mut self) -> bool {
        if self.faulted() || self.path.check() != Ok(self.blocked) || self.domain.commit().is_err()
        {
            return false;
        }
        let g = self.path.gpu;
        if !g.current() || self.faulted() {
            self.quarantine();
            return false;
        }
        // Change only Command, never write back PCI Status W1C bits.
        let ctrl = (g.ptr + 4) as *mut u16;
        ctrl.write_volatile(ctrl.read_volatile() | 4);
        if ctrl.read_volatile() & 4 == 0 || self.faulted() {
            self.quarantine();
            return false;
        }
        true
    }
    pub fn faulted(&self) -> bool {
        if self.domain.failed() || !self.path.gpu.current() {
            self.quarantine();
        }
        self.lost.load(Ordering::Acquire)
    }
    pub fn quarantine(&self) {
        self.lost.store(true, Ordering::Release);
    }
    /// # Safety
    /// The GPU owner has already shut down engines and drained posted writes.
    pub unsafe fn retire(&mut self) -> bool {
        if !self.path.gpu.current() {
            self.quarantine();
            return false;
        }
        if self.domain.blocked() {
            return !self.faulted();
        }
        let ctrl = (self.path.gpu.ptr + 4) as *mut u16;
        ctrl.write_volatile(ctrl.read_volatile() & !4);
        if self.faulted() || self.path.check() != Ok(self.blocked) || self.domain.retire().is_err()
        {
            self.quarantine();
            return false;
        }
        true
    }
}
