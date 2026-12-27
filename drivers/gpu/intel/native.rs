// SPDX-License-Identifier: MIT
//! Native Gen6–9 and Gen11 PCI and DMA admission. Never probe BAR sizes on a lit panel,
//! reconfigure a DMA remapper, or enable bus mastering behind firmware's back.
use super::{
    blt::Encoding,
    cursor,
    execlists,
    legacy::{self, Hardware},
    trial,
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
use alloc::{string::String, sync::Arc, vec::Vec};
use core::sync::atomic::{fence, Ordering};

const MMIO: usize = 0x210000; // 2 MiB of registers followed by 16384 GGTT PTEs
const PAGE: usize = 4096;
pub(super) static FALLBACK: Spinlock<Option<&'static str>> = Spinlock::new(None);
/// Values behind a refused firmware picture, repeated where a photo catches them.
pub(super) static REPORT: Spinlock<Vec<String>> = Spinlock::new(Vec::new());
static PENDING: Spinlock<Option<Arc<Admission>>> = Spinlock::new(None);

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
    fn check(&self) -> Result<(), &'static str> {
        if pci::pci_config_read32(0, 2, 0, 0) != (u32::from(self.id) << 16 | 0x8086) {
            return Err("PCI identity changed");
        }
        let command = pci::pci_config_read16(0, 2, 0, 4);
        if command == u16::MAX || command & 6 != 6 {
            return Err("PCI memory or bus mastering unavailable");
        }
        let ggc = pci::pci_config_read16(0, 2, 0, 0x50);
        let ggtt = match Encoding::for_id(self.id) {
            Some(Encoding::Gen6_7) => matches!(ggc >> 8 & 3, 1 | 2),
            Some(Encoding::Wide) => ggc & (3 << 6) != 0,
            None => false,
        };
        if ggc == u16::MAX || !ggtt {
            return Err("no configured GGTT");
        }
        if !(0..4).all(|i| pci::pci_config_read32(0, 2, 0, 0x10 + 4 * i as u8) == self.bars[i]) {
            return Err("PCI BARs changed");
        }
        if !self.identity() {
            return Err("VT-d state changed");
        }
        Ok(())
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
    let Some(dev) = pci::devices().into_iter().find(|p| {
        p.vendor_id == 0x8086
            && p.class_code == 3
            && (p.bus, p.device, p.function) == (0, 2, 0)
            && Encoding::for_id(p.device_id).is_some()
    }) else {
        return;
    };
    #[cfg(feature = "intel-boot-guest-test")]
    framebuffer::take_emulated_intel();
    match admit(&dev, acpi) {
        Ok(admission) => {
            *FALLBACK.lock() = Some("GOP display not bound");
            *PENDING.lock() = Some(Arc::new(admission));
        }
        Err(reason) => {
            *FALLBACK.lock() = Some(reason);
            crate::serial_println!("Intel {:04x} BCS admission: {}", dev.device_id, reason)
        }
    }
}

fn admit(dev: &PciDevice, acpi: Option<&AcpiInfo>) -> Result<Admission, &'static str> {
    if framebuffer::info().and_then(|fb| fb.gop_owner) != Some((0, 2, 0)) {
        return Err("GOP owner missing or not Intel");
    }
    if !eligible(dev) {
        return Err("unexpected PCI BAR types");
    }
    let info = acpi.ok_or("no ACPI DMA inventory")?;
    if !info.dma_tables_complete || info.ivrs.is_some() {
        return Err("incomplete or incompatible DMA inventory");
    }
    let mut units = Vec::new();
    if let Some(result) = &info.dmar_registers {
        let registers = result.as_ref().map_err(|_| "invalid DMAR table")?;
        if !vtd::all_units_idle(registers, |base| {
            let unit = DeviceMapping::new(base, PAGE)?;
            let status = unsafe { ((unit.base() + 0x1c) as *const u32).read_volatile() };
            units.push(unit);
            Some(status)
        }) {
            return Err("VT-d active or inaccessible");
        }
    }
    let admission = Admission {
        id: dev.device_id,
        bars: dev.bars,
        units,
    };
    admission.check()?;
    Ok(admission)
}

struct Device {
    grant: Arc<Admission>,
    regs: DeviceMapping,
    ggtt64: Option<DeviceMapping>,
    ggtt_upper: Option<DeviceMapping>,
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
    /// The engine for copies has a single owner.
    fn take(dev: &PciDevice) -> Result<Self, &'static str> {
        if !eligible(dev) {
            return Err("not the eligible GOP adapter");
        }
        let pending = PENDING.lock().take();
        let grant =
            pending.ok_or_else(|| super::fallback_reason().unwrap_or("no DMA admission"))?;
        let logical = Encoding::for_id(dev.device_id) == Some(Encoding::Wide);
        Self::open(dev, grant, if logical { execlists::PAGES } else { 3 })
    }

    fn open(dev: &PciDevice, grant: Arc<Admission>, pages: usize) -> Result<Self, &'static str> {
        if dev.bars != grant.bars || dev.device_id != grant.id {
            return Err("adapter changed");
        }
        grant.check()?;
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
            return Err("invalid BAR geometry");
        }
        let regs = DeviceMapping::new(mmio, MMIO).ok_or("register mapping unavailable")?;
        if !mapped(regs.base(), mmio, MMIO) {
            return Err("MMIO mapping mismatch");
        }
        let ggtt64 = if logical {
            let addr = mmio + (8 << 20);
            let len = execlists::PTE_COUNT * 8;
            let table = DeviceMapping::new(addr, len).ok_or("GGTT mapping unavailable")?;
            if !mapped(table.base(), addr, len) {
                return Err("GGTT mapping mismatch");
            }
            Some(table)
        } else {
            None
        };
        let phys = physical::alloc_contiguous(pages)
            .ok_or("no contiguous DMA memory")?
            .as_u64();
        let mut dev = Self {
            grant,
            regs,
            ggtt64,
            ggtt_upper: None,
            pages,
            phys,
            cpu: 0,
            retained: false,
        };
        if phys == 0 || phys > (1u64 << 32) - pages as u64 * 4096 {
            return Err("DMA pages out of address range");
        }
        let ptr = physmap::phys_to_virt(PhysAddr::new(phys)).ok_or("DMA pages unmapped")?;
        if !mapped(ptr as u64, phys, pages * PAGE) {
            return Err("DMA mapping mismatch");
        }
        // Private contiguous pages with WB CPU mapping. The Gen6/7 PTEs
        // select coherent LLC. Clear all padding before GPU access.
        unsafe {
            core::ptr::write_bytes(ptr, 0, pages * PAGE);
        }
        fence(Ordering::SeqCst);
        dev.cpu = ptr as usize;
        Ok(dev)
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
    let io = Device::take(dev)
        .map_err(|why| {
            if (dev.bus, dev.device, dev.function) == (0, 2, 0) {
                *FALLBACK.lock() = Some(why);
            }
        })
        .ok()?;
    let lease = legacy::acquire(dev, fb, io);
    *FALLBACK.lock() = lease.is_none().then_some("legacy BCS lease unavailable");
    lease
}

impl Device {
    fn pte_ptr(&self, index: usize) -> *mut u64 {
        let bank = index / execlists::PTE_COUNT;
        let region = match bank {
            0 => self.ggtt64.as_ref(),
            1 => self.ggtt_upper.as_ref(),
            _ => None,
        }
        .expect("unmapped Intel GGTT bank");
        unsafe { (region.base() as *mut u64).add(index % execlists::PTE_COUNT) }
    }
}

impl execlists::LogicalIo for Device {
    fn flush(&self, page: usize) {
        assert!(page < self.pages);
        fence(Ordering::SeqCst);
        for line in (0..PAGE).step_by(64) {
            let at = self.cpu + page * PAGE + line;
            unsafe {
                core::arch::asm!("clflush [{}]", in(reg) at, options(nostack, preserves_flags));
            }
        }
        fence(Ordering::SeqCst);
    }
    fn extend_ggtt(&mut self) -> bool {
        // Only the admitted 64-bit GGTT layout places the table at BAR0+8 MiB.
        // Recheck hardware ownership and configured table size before extending.
        if self.ggtt64.is_none()
            || self.ggtt_upper.is_some()
            || Encoding::for_id(self.grant.id) != Some(Encoding::Wide)
            || self.grant.check().is_err()
        {
            return false;
        }
        let len = execlists::PTE_COUNT * 8;
        let mmio = (u64::from(self.grant.bars[1]) << 32) | u64::from(self.grant.bars[0] & !15);
        let addr = mmio + (8 << 20) + len as u64;
        let Some(table) = DeviceMapping::new(addr, len) else {
            return false;
        };
        if !mapped(table.base(), addr, len) {
            return false;
        }
        self.ggtt_upper = Some(table);
        true
    }
    fn pte(&self, index: usize) -> u64 {
        unsafe { self.pte_ptr(index).read_volatile() }
    }
    fn map(&mut self, index: usize, value: u64) {
        unsafe { self.pte_ptr(index).write_volatile(value) }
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

/// Holds the number of starts that did not get through, see `trial`.
const NOTE: &str = "/System/etc/gpu-start";
/// How long the system has to run before an attempt counts as a success.
const PROVEN: u32 = 20; // seconds

fn note(text: &[u8]) -> bool {
    use crate::fs::{file::FileFlags, vfs};
    let Ok(fd) = vfs::open(NOTE, FileFlags::CREATE_WRITE) else {
        return false;
    };
    let written = vfs::write(fd, text).is_ok_and(|n| n == text.len());
    let closed = vfs::close(fd).is_ok();
    vfs::sync_all();
    written && closed && vfs::read_file_to_vec(NOTE).is_ok_and(|found| found == text)
}

extern "C" fn proven() {
    let ticks = PROVEN * crate::arch::hal::timer_frequency_hz() as u32;
    let until = crate::arch::hal::timer_current_ticks().wrapping_add(ticks);
    crate::task::scheduler::sleep_until(until);
    let _ = crate::fs::vfs::delete(NOTE);
    crate::fs::vfs::sync_all();
    let state = super::fallback_reason().unwrap_or("running");
    crate::serial_println!("Intel 2D acceleration after {} s: {}", PROVEN, state);
    let lines = core::mem::take(&mut *REPORT.lock());
    lines.iter().for_each(|line| crate::serial_println!("{}", line));
    crate::task::scheduler::exit_current(0);
}

/// Starts the blitter of Gen8 to Gen11. Runs after the disks are mounted and
/// before the first process, so the picture has no other user yet.
pub(crate) fn start(params: &str) {
    let Some(dev) = pci::devices().into_iter().find(|p| {
        (p.bus, p.device, p.function) == (0, 2, 0)
            && Encoding::for_id(p.device_id).is_some()
    }) else {
        return;
    };
    let Some(fb) = framebuffer::info() else { return };
    if fb.gop_owner != Some((0, 2, 0)) || PENDING.lock().is_none() {
        return;
    }
    let refuse = |why: &'static str| {
        *FALLBACK.lock() = Some(why);
        crate::serial_println!("Intel {:04x} 2D acceleration: {}", dev.device_id, why);
    };
    let wish = trial::wish(params);
    if wish == trial::Wish::Nothing {
        return refuse("only starts from its entry in the start menu");
    }
    if crate::drivers::module::power::covers((0, 2, 0)) {
        return refuse("another driver has the card");
    }
    let last = crate::fs::vfs::read_file_to_vec(NOTE).ok();
    let Some(attempt) = trial::next(last.as_deref()) else {
        return refuse("off after failed starts, delete /System/etc/gpu-start to try again");
    };
    if !note(&[b'0' + attempt, b'\n']) {
        return refuse("the disk cannot note the attempt");
    }
    if wish == trial::Wish::Pointer {
        let grant = PENDING.lock().clone();
        let found = grant
            .ok_or("no DMA admission")
            .and_then(|grant| Device::open(&dev, grant, cursor::PAGES))
            .and_then(|io| cursor::probe(&dev, fb, io));
        let state = match found {
            Ok(p) => match crate::drivers::gpu::with_gpu(|gpu| gpu.attach_pointer(p)) {
                Some(true) => "running",
                _ => "no display",
            },
            Err(why) => why,
        };
        crate::serial_println!("Intel {:04x} hardware pointer: {}", dev.device_id, state);
    }
    let test = wish == trial::Wish::Test;
    let mut blitter = if Encoding::for_id(dev.device_id) == Some(Encoding::Wide) {
        logical(&dev, fb, test)
    } else {
        acquire(&dev, fb).and_then(|lease| super::bcs::probe(&dev, fb, lease))
    };
    if let Some(b) = blitter.as_deref_mut().filter(|_| test) {
        let at = |x: u32| (fb.addr + u64::from(4 * x)) as *mut u32;
        let right = trial::first_copy(
            b,
            |x| {
                fence(Ordering::SeqCst); // write-combined pixels go out first
                unsafe { at(x).read_volatile() }
            },
            |x, pixel| unsafe { at(x).write_volatile(pixel) },
        );
        crate::serial_println!("Intel first copy on the screen: {}", if right { "correct" } else { "wrong" });
        if !right {
            blitter = None;
            refuse("the first copy did not reach the screen");
        }
    }
    if let Some(blitter) = blitter {
        let taken = crate::drivers::gpu::with_gpu(|gpu| gpu.attach_blitter(blitter));
        if taken != Some(true) {
            refuse("no display to accelerate");
        }
        #[cfg(feature = "intel-boot-guest-test")]
        crate::drivers::gpu::with_gpu(|gpu| {
            // A visible pattern, more jobs than a failing model completes.
            let done = (0..60).take_while(|i| gpu.accel_fill_rect(900 + i, 700, 1, 40, 0xff00_80ff)).count();
            let copied = gpu.accel_copy_rect(900, 700, 900, 650, 60, 40);
            let pixel = |x: u32, y: u32| unsafe {
                ((fb.addr + u64::from(y * fb.pitch + x * 4)) as *const u32).read_volatile()
            };
            let right = (900..960)
                .flat_map(|x| (650..690).chain(700..740).map(move |y| (x, y)))
                .filter(|&(x, y)| pixel(x, y) == 0xff00_80ff)
                .count();
            let around = [(899, 700), (960, 700), (900, 699), (900, 740), (899, 650), (960, 689)];
            let spilled = around.iter().filter(|&&(x, y)| pixel(x, y) == 0xff00_80ff).count();
            crate::serial_println!(
                "Intel test pattern: {} fills, copied {}, {} of 4800 pixels, {} outside",
                done, copied, right, spilled
            );
        });
    }
    crate::task::scheduler::spawn(proven, 50, "gpu_proven");
}

fn logical(
    dev: &PciDevice,
    fb: &FramebufferInfo,
    test: bool,
) -> Option<alloc::boxed::Box<dyn super::super::firmware::Blitter>> {
    if Encoding::for_id(dev.device_id) != Some(Encoding::Wide) {
        return None;
    }
    match Device::take(dev).and_then(|io| execlists::probe(dev, fb, io, test)) {
        Ok(blitter) => {
            *FALLBACK.lock() = None;
            crate::serial_println!(
                "Intel {:04x} BCS execlists: fill, copy and CSB verified",
                dev.device_id
            );
            Some(blitter)
        }
        Err(reason) => {
            if (dev.bus, dev.device, dev.function) == (0, 2, 0) {
                *FALLBACK.lock() = Some(reason);
            }
            crate::serial_println!(
                "Intel {:04x} BCS execlists: {}, keeping CPU rendering",
                dev.device_id,
                reason
            );
            None
        }
    }
}
