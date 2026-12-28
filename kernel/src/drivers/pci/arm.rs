//! ARM64 access to the common PCI enumerator. Only a direct, coherent DMA
//! domain may bus-master. The initial storage path supports one root endpoint.
use crate::arch::hal::device::{read_register, write_register};
use super::{capability, config_access, dt, ecam, PciDevice};
use crate::arch::arm64::{gic, pte};
use crate::memory::{address::{PhysAddr, VirtAddr}, virtual_mem};
use crate::sync::spinlock::Spinlock;
use alloc::{boxed::Box, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, AtomicU8, Ordering};

static HOST: AtomicPtr<dt::Host> = AtomicPtr::new(core::ptr::null_mut());
static BUSES: [AtomicU64; 256] = [const { AtomicU64::new(0) }; 256];
static NEXT_VECTOR: AtomicU8 = AtomicU8::new(1);

fn host() -> Option<&'static dt::Host> {
    // The only writer publishes an immutable, permanent host at boot.
    unsafe { HOST.load(Ordering::Acquire).as_ref() }
}

pub(crate) fn init(root: Option<dt::Host>) {
    let Some(root) = root else {
        crate::serial_println!("[PCI] No usable generic ECAM host");
        return;
    };
    crate::serial_println!("[PCI] ECAM {:#x} buses {}..{} coherent={} direct={}",
        root.ecam, root.first, root.last, root.coherent, root.dma_supported);
    HOST.store(Box::into_raw(Box::new(root)), Ordering::Release);
    super::scan_all();
}

pub(crate) fn dma_coherent() -> bool {
    host().is_some_and(|h| h.coherent && h.dma_supported)
}

/// Reuse the low Device-nGnRnE block of boot.S. High PCI windows live in
/// their own TTBR1 aperture. Never give a page of normal RAM a Device alias.
pub(crate) fn map_mmio(phys: u64, pages: usize) -> Option<u64> {
    let end = phys.checked_add((pages as u64).checked_mul(4096)?)?;
    if pages == 0 || phys & 4095 != 0 { return None; }
    if end <= 0x4000_0000 { return Some(0xffff_0000_c000_0000 + phys); }
    if phys < 0x8000_0000 || end > 1 << 46 { return None; }
    const WINDOW: u64 = 0xffff_4000_0000_0000;
    let flags = pte::soft::UNCACHED | virtual_mem::PAGE_WRITABLE
        | virtual_mem::PAGE_NX | virtual_mem::PTE_BORROWED;
    for pa in (phys..end).step_by(4096) {
        if !virtual_mem::map_page(VirtAddr::new(WINDOW + pa), PhysAddr::new(pa), flags) {
            return None;
        }
    }
    Some(WINDOW + phys)
}

/// Only follow bridges whose secondary bus has already been configured.
pub(super) fn reachable(bus: u8, seen: &[PciDevice]) -> bool {
    let Some(h) = host() else { return false };
    bus == h.first || (bus > h.first && bus <= h.last && seen.iter().any(|p| {
        p.header_type & 0x7f == 1 && super::pci_config_read8(p.bus,p.device,p.function,0x19) == bus
    }))
}

pub(super) fn read32(bus: u8, device: u8, function: u8, offset: u8) -> u32 {
    super::config_access(bus, device, function, offset & !3, 4, None).unwrap_or(u32::MAX)
}

pub(super) fn write32(bus: u8, device: u8, function: u8, offset: u8, value: u32) {
    let _ = super::config_access(bus, device, function, offset & !3, 4, Some(value));
}

/// Called under CONFIG_ACCESS. Map one bus on first use, including high ECAM.
pub(super) fn access(bus: u8, dev: u8, fun: u8, reg: u8, width: u8, value: Option<u32>) -> Option<u32> {
    let h = host()?;
    if !(h.first..=h.last).contains(&bus) { return None; }
    let cache = &BUSES[bus as usize];
    let mut base = cache.load(Ordering::Relaxed);
    if base == 0 {
        let pa = h.ecam.checked_add(u64::from(bus - h.first) * ecam::BUS_BYTES)?;
        base = map_mmio(pa, 256)?;
        cache.store(base, Ordering::Relaxed);
    }
    let addr = base + ecam::offset(dev,fun,u16::from(reg & !3))? + u64::from(reg & 3);
    // Exact-width transactions avoid acknowledging unrelated W1C bits.
    unsafe {
        match (width, value) {
            (1, None) => return Some(read_register(addr as *const u8).into()),
            (2, None) => return Some(read_register(addr as *const u16).into()),
            (4, None) => return Some(read_register(addr as *const u32)),
            (1, Some(v)) => write_register(addr as *mut u8, v as u8),
            (2, Some(v)) => write_register(addr as *mut u16, v as u16),
            (4, Some(v)) => write_register(addr as *mut u32, v),
            _ => return None,
        }
        core::arch::asm!("dsb oshst", options(nostack, preserves_flags));
    }
    Some(0)
}

#[derive(Clone, Copy)]
struct Window { rid: u16, index: usize, cpu: u64, size: u64 }
static WINDOWS: Spinlock<Vec<Window>> = Spinlock::new(Vec::new());

fn rid(p: &PciDevice) -> u16 {
    u16::from(p.bus) << 8 | u16::from(p.device) << 3 | u16::from(p.function)
}

fn window(p: &PciDevice, index: usize) -> Option<Window> {
    WINDOWS.lock().iter().find(|w| w.rid == rid(p) && w.index == index).copied()
}

pub(crate) fn bar_size(p: &PciDevice, index: usize) -> Option<u64> {
    Some(window(p,index)?.size)
}

pub(crate) fn bar_address(p: &PciDevice, index: usize) -> Option<u64> {
    Some(window(p,index)?.cpu)
}

pub(crate) fn map_registers(p: &PciDevice, phys: u64, pages: usize) -> Option<u64> {
    let w = window(p, 0)?;
    if phys != w.cpu || pages as u64 > w.size / 4096 { return None; }
    map_mmio(phys, pages)
}

fn config(p: &PciDevice, at: u8, width: u8, v: Option<u32>) -> Option<u32> {
    config_access(p.bus,p.device,p.function,at,width,v)
}

fn nvme(p: &PciDevice) -> bool {
    (p.class_code,p.subclass,p.prog_if,p.header_type & 0x7f) == (1,8,2,0)
}

fn xhci(p: &PciDevice) -> bool {
    (p.class_code,p.subclass,p.prog_if,p.header_type & 0x7f) == (12,3,48,0)
}

fn hda(p: &PciDevice) -> bool {
    (p.class_code,p.subclass,p.header_type & 0x7f) == (4,3,0)
}

pub(super) fn configure(devices: &mut [PciDevice]) {
    let Some(h) = host() else { return };
    for p in devices.iter_mut() {
        p.interrupt_line = h.irq(p.bus,p.device,p.function,p.interrupt_pin)
            .and_then(|id| id.try_into().ok()).unwrap_or(0xff);
    }
    // AAVMF can leave the boot NVMe controller bus mastering. Only the
    // initial scan after ExitBootServices may take ownership from firmware.
    // Later rescans must not stop queues owned by a running driver.
    static TAKEN: AtomicBool = AtomicBool::new(false);
    if h.take_storage && TAKEN.swap(true, Ordering::AcqRel) { return; }
    let direct = dma_coherent();
    if !h.take_storage && !direct { return; }
    // Allocate on an unassigned root bus only. Reserve every successful
    // endpoint across probes, including the MSI-X table BARs.
    let free = devices.iter().all(|p| p.header_type & 0x7f == 0 && p.bars.iter().all(|b| b & !15 == 0));
    let mut windows = Vec::new();
    for p in devices {
        if p.bus != h.first || !(nvme(p) || xhci(p) || hda(p)) { continue; }
        let Some(command) = config(p,4,2,None) else { continue };
        let firmware_disk = h.take_storage && nvme(p);
        if firmware_disk {
            // Access PCI_COMMAND at its own width, leaving PCI_STATUS alone.
            // Keep DMA, INTx and decoding disabled until the driver attaches.
            let disabled = (command & !7) | 0x400;
            if command == 0xffff || config(p,4,2,Some(disabled)).is_none()
                || config(p,4,2,None) != Some(disabled)
            {
                crate::serial_println!("[PCI] Cannot quiesce firmware NVMe RID {:#x}", rid(p));
                continue;
            }
            if !direct { continue; }
        } else if !direct || command & 4 != 0 || config(p,4,2,Some(command & !7)).is_none() {
            continue;
        }
        let original = p.bars;
        let start = windows.len();
        if assign(h,p,free,&mut windows).is_none() {
            windows.truncate(start);
            for (i,v) in original.into_iter().enumerate() {
                config(p,0x10 + i as u8 * 4,4,Some(v));
            }
            p.bars = original;
            crate::serial_println!("[PCI] No safe BAR layout for RID {:#x}",rid(p));
        }
        if !firmware_disk {
            config(p,4,2,Some(command));
        }
    }
    *WINDOWS.lock() = windows;
}

fn assign(h: &dt::Host, p: &mut PciDevice, free: bool, windows: &mut Vec<Window>) -> Option<()> {
    let start = windows.len();
    let mut i = 0;
    while i < 6 {
        let index = i;
        let low = p.bars[i];
        let at = 0x10 + i as u8 * 4;
        i += 1;
        if low & 1 != 0 { continue; }
        let wide = low & 6 == 4;
        if low & 6 != 0 && !wide { return None; }
        let high = if wide { i += 1; *p.bars.get(i-1)? } else { 0 };
        config(p,at,4,Some(!0))?;
        if wide { config(p,at+4,4,Some(!0))?; }
        let mask = config(p,at,4,None)? & !15;
        let upper = if wide { config(p,at+4,4,None)? } else { u32::MAX };
        config(p,at,4,Some(low))?;
        if wide { config(p,at+4,4,Some(high))?; }
        if mask == 0 && (!wide || upper == 0) { continue; }
        let size = (u64::from(upper) << 32 | u64::from(mask)).wrapping_neg();
        if !size.is_power_of_two() || size > 1 << 30 { return None; }
        let old = u64::from(high) << 32 | u64::from(low & !15);
        if old == 0 && !free { return None; }
        let (pci,cpu) = h.ranges.iter().filter(|r| !r.io && (!r.prefetch || low & 8 != 0))
            .find_map(|r| {
                let mut pci = if old != 0 { old } else { r.pci.max(4096).checked_next_multiple_of(size)? };
                loop {
                    let end = pci.checked_add(size)?;
                    if pci < r.pci || pci % size != 0 || end > r.pci.checked_add(r.size)?
                        || (!wide && end > 1 << 32) { return None; }
                    let cpu = r.cpu.checked_add(pci-r.pci)?;
                    let limit = cpu.checked_add(size)?;
                    if limit > 0x4000_0000 && cpu < 0x8000_0000 { return None; }
                    if let Some(w) = windows.iter().find(|w| cpu < w.cpu + w.size && w.cpu < limit) {
                        if old != 0 { return None; }
                        pci = pci.checked_add(w.cpu+w.size-cpu)?.checked_next_multiple_of(size)?;
                    } else { return Some((pci,cpu)); }
                }
            })?;
        let new = pci as u32 | (low & 15);
        config(p,at,4,Some(new))?;
        if wide { config(p,at+4,4,Some((pci>>32) as u32))?; }
        if config(p,at,4,None)? != new || wide && config(p,at+4,4,None)? != (pci>>32) as u32 { return None; }
        p.bars[index] = new;
        if wide { p.bars[index+1] = (pci>>32) as u32; }
        windows.push(Window { rid: rid(p), index, cpu, size });
        crate::serial_println!("[PCI] BAR{} bus={:#x} cpu={:#x} bytes={:#x}",index,pci,cpu,size);
    }
    windows.get(start).filter(|w| w.index == 0 && w.size >= 8192)?;
    Some(())
}

fn msix(p: &PciDevice, its: u64, id: u32, handler: fn(u8), vector: u8) -> Option<()> {
    let cap = capability(p, 0x11)?;
    if cap > 0xf4 { return None; }
    let ctl = config(p,cap+2,2,None)?;
    let table = config(p,cap+4,4,None)?;
    let w = window(p,(table & 7) as usize)?;
    let offset = u64::from(table & !7);
    let entries = (ctl & 2047) as usize + 1;
    if offset + entries as u64 * 16 > w.size { return None; }
    let start = w.cpu.checked_add(offset)?;
    let skip = start as usize & 4095;
    let base = map_mmio(start & !4095,(skip+16*entries).div_ceil(4096))? + skip as u64;
    let (doorbell,data) = gic::allocate_msi(its,id,handler,vector)?;
    config(p,cap+2,2,Some(ctl | 0xc000))?;
    unsafe {
        let first = base as *mut u32;
        for i in 0..entries { write_register(first.add(4*i+3), 1); }
        write_register(first, doorbell as u32);
        write_register(first.add(1), (doorbell >> 32) as u32);
        write_register(first.add(2), data);
        core::arch::asm!("dsb oshst", options(nostack,preserves_flags));
        write_register(first.add(3), 0);
        read_register(first.add(3));
    }
    config(p,cap+2,2,Some((ctl | 0x8000) & !0x4000))?;
    if config(p,cap+2,2,None)? & 0xc000 == 0x8000 { return Some(()); }
    config(p,cap+2,2,Some(ctl & !0x8000))?;
    None
}

fn msi(p: &PciDevice, its: u64, id: u32, handler: fn(u8), vector: u8) -> Option<()> {
    let cap = capability(p,5)?;
    if cap > 0xe8 { return None; }
    let ctl = config(p,cap+2,2,None)? & !0x71;
    let wide = ctl & 0x80 != 0;
    let (doorbell,data) = gic::allocate_msi(its,id,handler,vector)?;
    if !wide && doorbell > u32::MAX as u64 || data > 65535 { return None; }
    config(p,cap+2,2,Some(ctl))?;
    config(p,cap+4,4,Some(doorbell as u32))?;
    if wide { config(p,cap+8,4,Some((doorbell>>32) as u32))?; }
    let at = if wide { cap+12 } else { cap+8 };
    config(p,at,2,Some(data))?;
    if ctl & 0x100 != 0 {
        let mask = config(p,at+4,4,None)?;
        config(p,at+4,4,Some(mask & !1))?;
    }
    config(p,cap+2,2,Some(ctl | 1))?;
    (config(p,cap+2,2,None)? & 1 != 0).then_some(())
}

/// One logical vector per controller. The bool distinguishes MSI-X because
/// NVMe forbids INTMS and INTMC when an MSI-X table is enabled.
pub(crate) fn enable_irq(p: &PciDevice, handler: fn(u8)) -> Option<(u8,bool)> {
    let h = host()?;
    let vector = NEXT_VECTOR.fetch_update(Ordering::Relaxed,Ordering::Relaxed,|v| v.checked_add(1)).ok()?;
    let command = config(p,4,2,None)?;
    config(p,4,2,Some(command | 0x400))?;
    if let Some((its,id)) = h.msi(rid(p)) {
        if msix(p,its,id,handler,vector).is_some() {
            crate::serial_println!("[PCI] MSI-X via ITS device={} vector={}",id,vector);
            return Some((vector,true));
        }
        if msi(p,its,id,handler,vector).is_some() {
            crate::serial_println!("[PCI] MSI via ITS device={} vector={}",id,vector);
            return Some((vector,false));
        }
    }
    let intid = h.irq(p.bus,p.device,p.function,p.interrupt_pin)?;
    if !gic::register_intx(intid,handler,vector) { return None; }
    config(p,4,2,Some(command & !0x400))?;
    crate::serial_println!("[PCI] INTx INTID={} vector={}",intid,vector);
    Some((vector,false))
}

#[cfg(feature="kunit")]
pub(crate) static SUITE: crate::kunit::TestSuite = crate::kunit::TestSuite {
    name: "pci_ecam",
    cases: &[
        crate::kunit::TestCase { name: "ranges", run: dt::test_ranges },
        crate::kunit::TestCase { name: "interrupt_map", run: dt::test_interrupt_map },
    ],
};
