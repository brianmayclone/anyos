//! GICv3 physical LPIs for QEMU virt. One ITS and one collection routed
//! to redistributor zero. Device/event mappings last for the kernel lifetime.
use super::{gicd_read, gicr_read, gicr_write, is_initialized, pci, GICD_TYPER, GICR_BASE, MMIO_VIRT_BASE};
use super::super::generic_timer::elapsed;
use crate::memory::{address::PhysAddr, physical, physmap};
use crate::sync::spinlock::Spinlock;
use core::ptr::write_volatile;
use crate::arch::hal::device::{read_register, write_register};

const VALID: u64 = 1 << 63;
const SHAREABLE: u64 = 1 << 10;
const CACHEABLE: u64 = (7 << 59) | SHAREABLE;
const LPI_CACHEABLE: u64 = (7 << 7) | SHAREABLE;
const CBASER: usize = 0x80;
const CWRITER: usize = 0x88;
const CREADR: usize = 0x90;
const BASER: usize = 0x100;
const TRANSLATER: u64 = 0x10040;
const PAGE: usize = 4096;

fn wait(mut ready: impl FnMut() -> bool) -> Option<()> {
    let start = elapsed(1_000_000);
    while !ready() {
        if elapsed(1_000_000).wrapping_sub(start) > 100_000 {
            return None;
        }
        core::hint::spin_loop();
    }
    Some(())
}

fn clean(addr: usize, len: usize) {
    unsafe {
        let ctr: usize;
        core::arch::asm!("mrs {}, ctr_el0", out(reg) ctr, options(nostack));
        let line = 4usize << ((ctr >> 16) & 15);
        for p in ((addr & !(line - 1))..addr + len).step_by(line) {
            core::arch::asm!("dc cvac, {}", in(reg) p, options(nostack));
        }
        core::arch::asm!("dsb sy", options(nostack));
    }
}

struct Table {
    pa: u64,
    va: usize,
    pages: usize,
}

impl Table {
    fn new(bytes: usize, align: usize) -> Option<Self> {
        let pages = bytes.div_ceil(PAGE);
        let count = pages + align / PAGE - 1;
        let base = physical::alloc_contiguous(count)?.as_u64();
        let pa = (base + align as u64 - 1) & !(align as u64 - 1);
        let end = pa + (pages * PAGE) as u64;
        for i in 0..count {
            let frame = base + (i * PAGE) as u64;
            if frame < pa || frame >= end {
                physical::free_frame(PhysAddr::new(frame));
            }
        }
        let mut table = Self { pa, va: 0, pages };
        if end > (1 << 48) {
            return None;
        }
        physmap::phys_to_virt(PhysAddr::new(end - 1))?;
        table.va = physmap::phys_to_virt(PhysAddr::new(pa))? as usize;
        unsafe { core::ptr::write_bytes(table.va as *mut u8, 0, pages * PAGE); }
        clean(table.va, pages * PAGE);
        Some(table)
    }

    // Once hardware can reference a table even a timeout must not free it.
    fn pin(self) -> u64 {
        let pa = self.pa;
        core::mem::forget(self);
        pa
    }
}

impl Drop for Table {
    fn drop(&mut self) {
        for i in 0..self.pages {
            physical::free_frame(PhysAddr::new(self.pa + (i * PAGE) as u64));
        }
    }
}

struct Its {
    base: usize,
    target: u64,
    queue: usize,
    writer: usize,
    properties: usize,
    device_count: u32,
    itt_bytes: usize,
    devices: [u32; pci::LPI_COUNT],
    used: usize,
}

enum State {
    Cold,
    Active(Its),
    Failed,
}

static ITS: Spinlock<State> = Spinlock::new(State::Cold);

fn read64(reg: usize) -> u64 {
    unsafe { read_register(reg as *const u64) }
}

fn write64(reg: usize, value: u64) {
    unsafe { write_register(reg as *mut u64, value); }
}

// Negotiate a flat Device or Collection table. BASER page size can be
// read-only, hence probe it while Valid is clear before allocating.
fn prepare(base: usize, kind: u64, entries: usize) -> Option<(usize, Table, u64)> {
    for index in 0..8 {
        let reg = base + BASER + index * 8;
        let old = read64(reg);
        if (old >> 56) & 7 != kind {
            continue;
        }
        let entry = ((old >> 48) & 31) as usize + 1;
        write64(reg, 2 << 8);
        let size = (read64(reg) >> 8) & 3;
        if size == 3 {
            return None;
        }
        let page = PAGE << (2 * size);
        let count = (entries * entry).div_ceil(page);
        if count > 256 {
            return None;
        }
        let table = Table::new(count * page, page)?;
        let attr = VALID | CACHEABLE | (size << 8) | (count as u64 - 1);
        return Some((reg, table, attr));
    }
    None
}

impl Its {
    fn init(base: usize) -> Option<Self> {
        let dist = unsafe { gicd_read(GICD_TYPER) };
        let redist = read64(GICR_BASE + 8);
        if dist & (1 << 17) == 0 || (dist >> 19) & 31 < 13 || redist & 1 == 0 {
            return None;
        }
        let typer = read64(base + 8);
        let ctl = unsafe { read_register(base as *const u32) };
        let rctl = unsafe { gicr_read(0, 0) };
        if typer & 1 == 0
            || (typer >> 8) & 31 < 7
            || rctl & 1 != 0
            || ctl & 1 != 0
            || ctl & (1 << 31) == 0
        {
            return None;
        }
        let device_count = 1u32 << (((typer >> 13) & 31) + 1).min(16);
        let target = if typer & (1 << 19) != 0 {
            (GICR_BASE - MMIO_VIRT_BASE) as u64
        } else {
            ((redist >> 8) & 0xffff) << 16
        };
        let dev = prepare(base, 1, device_count as usize)?;
        let collection = prepare(base, 4, 1)?;
        let queue = Table::new(PAGE, PAGE)?;
        // IDbits=13 covers 14-bit INTIDs. Properties omit INTIDs 0..8191,
        // whereas the pending bitmap includes them and needs 64 KiB alignment.
        let props = Table::new(8192, PAGE)?;
        let pending = Table::new(PAGE, 65536)?;
        let mut its = Self {
            base, target, queue: queue.va, writer: 0, properties: props.va, device_count,
            itt_bytes: 256 * (((typer >> 4) & 15) as usize + 1),
            devices: [0; pci::LPI_COUNT], used: 0,
        };
        for (reg, table, attr) in [dev, collection, (base + CBASER, queue, VALID | CACHEABLE)] {
            let value = table.pin() | attr;
            write64(reg, value);
            let mask = VALID | 0x0000_ffff_ffff_f3ff;
            if read64(reg) & mask != value & mask {
                return None;
            }
        }
        write64(base + CWRITER, 0);
        write64(GICR_BASE + 0x70, props.pin() | LPI_CACHEABLE | 13);
        write64(GICR_BASE + 0x78, pending.pin() | LPI_CACHEABLE | (1 << 62));
        unsafe {
            core::arch::asm!("dsb sy", options(nostack));
            gicr_write(0, 0, rctl | 1);
            wait(|| gicr_read(0, 0) & 9 == 1)?;
            write_register(base as *mut u32, ctl | 1);
            wait(|| read_register(base as *const u32) & 1 != 0)?;
        }
        its.command([0x09, 0, VALID | target, 0])?; // MAPC collection 0
        its.sync()?;
        Some(its)
    }

    fn command(&mut self, words: [u64; 4]) -> Option<()> {
        let slot = self.queue + self.writer;
        unsafe { write_volatile(slot as *mut [u64; 4], words); }
        clean(slot, 32);
        self.writer = (self.writer + 32) % PAGE;
        write64(self.base + CWRITER, self.writer as u64);
        wait(|| {
            let reader = read64(self.base + CREADR);
            reader & 1 != 0 || reader == self.writer as u64
        })?;
        (read64(self.base + CREADR) & 1 == 0).then_some(())
    }

    fn sync(&mut self) -> Option<()> {
        self.command([0x05, 0, self.target, 0])
    }

    fn map(&mut self, device: u32, event: u32) -> Option<()> {
        let dev = (device as u64) << 32;
        if event == 0 {
            let itt = Table::new(self.itt_bytes, PAGE)?;
            self.command([dev | 0x08, 7, VALID | itt.pin(), 0])?; // MAPD, 256 events
        }
        let intid = pci::LPI_BASE + self.used as u32;
        let prop = self.properties + self.used;
        unsafe { write_volatile(prop as *mut u8, 0xa3); } // priority, Group 1, enabled
        clean(prop, 1);
        self.command([dev | 0x0a, event as u64 | ((intid as u64) << 32), 0, 0])?; // MAPTI
        self.command([dev | 0x0c, event as u64, 0, 0])?; // INV
        self.sync()
    }
}

/// Return the physical MSI doorbell and per-device event data. Program the
/// PCI capability only after this call succeeds. Event zero is valid.
pub fn allocate_msi(its_base: u64, device_id: u32, handler: fn(u8), vector: u8) -> Option<(u64, u32)> {
    if !is_initialized() || !(0x10000..=0x3ffe_0000).contains(&its_base)
        || its_base & 0xffff != 0 || device_id > 0xffff {
        return None;
    }
    let base = MMIO_VIRT_BASE + its_base as usize;
    let mut slot = ITS.lock();
    if matches!(*slot, State::Cold) {
        if !physmap::is_ready() {
            return None;
        }
        // Never repeat a partial setup over tables that hardware may own.
        *slot = State::Failed;
        *slot = State::Active(Its::init(base)?);
    }
    let State::Active(its) = &mut *slot else {
        return None;
    };
    if its.base != base || device_id >= its.device_count || its.used >= pci::LPI_COUNT {
        return None;
    }
    let event = its.devices[..its.used].iter().filter(|&&id| id == device_id).count() as u32;
    if its.map(device_id, event).is_none() {
        // Never reuse an interrupt ID after a possibly incomplete mapping.
        *slot = State::Failed;
        return None;
    }
    pci::publish(its.used, handler, vector);
    its.devices[its.used] = device_id;
    its.used += 1;
    Some((its_base + TRANSLATER, event))
}
