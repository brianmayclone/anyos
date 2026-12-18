//! PCI DMA provider for one exclusively owned AMD-Vi unit. ACPI discovery
//! alone never transfers ownership. No writes on discovery or reservation.
//! See AMD IOMMU Specification 48882, device tables and command buffers.
#[cfg(feature = "amdvi-guest-test")]
#[path = "../../../../../tests/amdvi_guest.rs"]
pub(crate) mod edu;
pub(crate) mod isolation;
pub(crate) mod stop;
mod ivrs;
mod layout;
use super::{cpuid::cpuid, pit};
use crate::boot_info::{BootInfo, E820_TYPE_RESERVED};
use crate::drivers::pci::{self, PciDevice};
use crate::memory::{
    address::{PhysAddr, VirtAddr},
    physical, physmap, virtual_mem,
};
use core::sync::atomic::{fence, AtomicBool, Ordering};
pub(crate) use ivrs::{parse, Result, Scope};
use layout::{Layout, BASE, CMD, EVENT, FENCE, PAGE};

const CTRL: usize = 0x18;
const STATUS: usize = 0x2020;
const START: u64 = 1 | 4 | (1 << 10) | (1 << 12);
static OWNED: AtomicBool = AtomicBool::new(false);

// Reversible up to the first register write. Once published, even a
// timeout or successful payload retirement leaves this controller in use.
struct Permit;
impl Drop for Permit {
    fn drop(&mut self) {
        OWNED.store(false, Ordering::Release);
    }
}
struct Registers(usize);
impl Registers {
    fn read(&self, off: usize) -> u64 {
        unsafe { ((self.0 + off) as *const u64).read_volatile() }
    }
    fn write(&self, off: usize, val: u64) {
        unsafe { ((self.0 + off) as *mut u64).write_volatile(val) }
    }
    fn available(&self) -> bool {
        self.read(CTRL) == 0
            && self.read(STATUS) == 0
            && self.read(0x20) & 1 == 0
            && self.read(0) == 0
            && self.read(8) == 0
            && self.read(16) == 0
            && [0x2000, 0x2008, 0x2010, 0x2018]
                .iter()
                .all(|&off| self.read(off) == 0)
    }
}

fn config(bdf: u16, off: u8) -> u32 {
    pci::pci_config_read32((bdf >> 8) as u8, (bdf >> 3) as u8 & 31, bdf as u8 & 7, off)
}
fn idle(id: u16, identity: u32, revision: u8) -> bool {
    crate::boot_info::pci::Function::sample(id, false, |offset| Some(config(id, offset)))
        .is_ok_and(|f| f.id == identity && f.class_rev as u8 == revision
            && f.header & 127 == 0 && !f.armed())
}

pub(crate) struct Controller<'a> {
    scope: &'a Scope,
    permit: Permit,
    registers: Registers,
    limit: u64,
}

impl<'a> Controller<'a> {
    /// # Safety
    /// The caller owns the firmware handoff for the entire unit and has
    /// established coherent, unencrypted memory and ordinary untranslated
    /// legacy DMA. Firmware/SMM, ATS, peer DMA and interrupt remapping must
    /// not be in use. All requesters must be drained before changing CTRL.
    pub unsafe fn take(boot: &BootInfo, scope: &'a Scope) -> Result<Self> {
        Self::inspect(boot, scope)
    }

    /// Check the matching capability and read hardware state without any
    /// writes. Drop the transient exclusion guard before returning.
    /// # Safety
    /// The caller verified the boot map and the complete MMIO aperture.
    pub unsafe fn observe(boot: &BootInfo, scope: &'a Scope) -> Result<u32> {
        let controller = Self::inspect(boot, scope)?;
        Ok(controller.limit.trailing_zeros())
    }

    unsafe fn inspect(boot: &BootInfo, scope: &'a Scope) -> Result<Self> {
        let u = scope.unit;
        let bits = cpuid(0x80000008, 0).0 & 255;
        if !(32..=52).contains(&bits)
            || u.registers + 0x4000 > 1 << bits
            || config(u.bdf, 0) as u16 != 0x1022
            || config(u.bdf, u.cap) & 0x700ff != 0x3000f
            || ((config(u.bdf, u.cap + 8) as u64) << 32 | (config(u.bdf, u.cap + 4) as u64 & !1))
                != u.registers
        {
            return Err("unconfirmed AMD-Vi register base");
        }
        let pa_bits = (config(u.bdf, u.cap + 0x10) >> 8) & 127;
        if !(32..=52).contains(&pa_bits) {
            return Err("invalid AMD-Vi physical address width");
        }
        for r in boot.memory_map() {
            if r.entry_type != E820_TYPE_RESERVED
                && r.base_addr < u.registers + 0x4000
                && r.base_addr.saturating_add(r.length) > u.registers
            {
                return Err("IVHD overlaps RAM");
            }
        }
        if OWNED
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err("AMD-Vi already claimed");
        }
        let permit = Permit;
        let addr = virtual_mem::map_mmio(PhysAddr::new(u.registers), 3).ok_or("cannot map IVHD")?;
        for off in [0, 4096, 8192] {
            if virtual_mem::virt_to_phys(VirtAddr::new(addr.as_u64() + off))
                != Some(u.registers + off)
            {
                return Err("IVHD mapping mismatch");
            }
        }
        let registers = Registers(addr.as_u64() as usize);
        if !registers.available() {
            return Err("AMD-Vi in use");
        }
        Ok(Self {
            scope,
            permit,
            registers,
            limit: 1 << bits.min(pa_bits),
        })
    }

    /// # Safety
    /// Endpoint and its entire isolation group are exclusively owned and
    /// quiescent, with no untranslated alias, ATS or outstanding transactions.
    pub unsafe fn claim(self, dev: &PciDevice, bytes: u64, bits: u8, align: u64) -> Result<Domain> {
        let id = (dev.bus as u16) << 8 | (dev.device as u16) << 3 | dev.function as u16;
        let identity = (dev.device_id as u32) << 16 | dev.vendor_id as u32;
        if dev.device >= 32
            || dev.function >= 8
            || dev.header_type & 127 != 0
            || !self.scope.covers(id)
            || !idle(id, identity, dev.revision_id)
        {
            return Err("unavailable AMD-Vi requester");
        }
        let layout = Layout::new(id, bytes, bits, align)?;
        let p = physical::alloc_contiguous(layout.pages).ok_or("no control pages")?;
        let mut d = Domain {
            permit: Some(self.permit),
            regs: self.registers,
            layout,
            phys: p.as_u64(),
            ptr: 0,
            identity,
            revision: dev.revision_id,
            limit: self.limit,
            state: State::Prepared,
            mapped: false,
            translation: 0,
            peers: 0,
        };
        if d.phys + layout.pages as u64 * PAGE > self.limit.min(physmap::limit()) {
            return Err("control address width");
        }
        d.ptr = physmap::phys_to_virt(p).ok_or("unmapped control pages")? as usize;
        layout.init(d.memory(), p.as_u64())?;
        Ok(d)
    }
}

#[derive(PartialEq, Eq)]
enum State {
    Prepared,
    Blocked,
    Quarantined,
    Active,
    Retired,
}
pub(crate) struct Domain {
    permit: Option<Permit>,
    regs: Registers,
    layout: Layout,
    phys: u64,
    ptr: usize,
    identity: u32,
    revision: u8,
    limit: u64,
    state: State,
    mapped: bool,
    translation: u64,
    peers: u8,
}
impl Domain {
    fn memory(&mut self) -> &mut [u64] {
        debug_assert!(self.state == State::Prepared);
        unsafe { core::slice::from_raw_parts_mut(self.ptr as *mut u64, self.layout.pages * 512) }
    }
    pub fn base(&self) -> u64 {
        BASE
    }
    /// # Safety
    /// Map only exclusively pinned, coherent RAM. Keep all pins through
    /// successful retirement or a separately confirmed platform reset.
    pub unsafe fn map_at(&mut self, phys: u64, iova: u64, len: u64, writable: bool) -> Result<()> {
        if self.state != State::Blocked
            || self.failed()
            || phys.checked_add(len).is_none_or(|v| v > self.limit)
        {
            return Err("unavailable DMA range");
        }
        let control = self.phys;
        // The controller can already write the ring and event pages. Only
        // borrow leaves, which remain unreachable until DTE publication.
        let leaves = core::slice::from_raw_parts_mut(
            (self.ptr + layout::LEAF * 4096) as *mut u64,
            (self.layout.pages - layout::LEAF) * 512,
        );
        self.layout
            .map_leaves(leaves, control, phys, iova, len, writable)?;
        self.mapped = true;
        Ok(())
    }
    fn error(&self) -> bool {
        self.regs.read(STATUS) & 0x1b != 0x18
            || self.regs.read(0x2018) != 0
            || self.regs.read(CTRL) & START != START
    }
    pub fn failed(&self) -> bool {
        self.state == State::Quarantined
            || (matches!(self.state, State::Blocked | State::Active) && self.error())
    }
    pub fn blocked(&self) -> bool {
        self.state == State::Blocked
    }
    pub fn block_peers(&mut self, mask: u8) -> Result<()> {
        if self.state != State::Prepared || self.peers != 0 {
            return Err("already published");
        }
        self.layout.block_peers(self.memory(), mask)?;
        self.peers = mask;
        Ok(())
    }
    pub fn faulted(&mut self) -> bool {
        if self.failed() {
            self.quarantine();
        }
        self.state == State::Quarantined
    }
    pub fn quarantine(&mut self) {
        self.state = State::Quarantined;
    }
    fn addr(&self, page: usize) -> u64 {
        self.phys + page as u64 * PAGE
    }
    fn flush(&self, cookie: u64) -> Result<()> {
        let prefix = u64::from(self.peers.count_ones()) * 16;
        let tail = prefix + (cookie - 1) * 48;
        if cookie == 1 {
            // A companion cannot retain a cached identity DTE. Its
            // invalidation is ordered before the first completion word.
            let mut slot = (self.ptr + CMD * 4096) as *mut u64;
            for f in 1..8 {
                if self.peers & (1 << f) != 0 {
                    unsafe {
                        slot.write_volatile((2 << 60) | u64::from(self.layout.id | f));
                        slot.add(1).write_volatile(0);
                        slot = slot.add(2);
                    }
                }
            }
        }
        let cmd = layout::commands(self.layout.id, self.addr(FENCE), cookie);
        unsafe {
            let buf = (self.ptr + CMD * 4096 + tail as usize) as *mut u64;
            for (i, w) in cmd.iter().enumerate() {
                buf.add(i).write_volatile(*w);
            }
        }
        fence(Ordering::SeqCst);
        self.regs.write(0x2008, tail + 48);
        let start = pit::rdtsc();
        let budget = (pit::tsc_hz() / 4).max(10_000_000);
        for _ in 0..1_000_000 {
            let done = unsafe { ((self.ptr + FENCE * 4096) as *const u64).read_volatile() };
            if done == cookie && self.regs.read(0x2000) == tail + 48 {
                fence(Ordering::SeqCst);
                if self.error() {
                    return Err("AMD-Vi event");
                }
                return Ok(());
            }
            if pit::rdtsc().wrapping_sub(start) > budget {
                break;
            }
            core::hint::spin_loop();
        }
        Err("AMD-Vi invalidation timeout")
    }
    /// # Safety
    /// Maintain the platform-wide handoff and requester quiescence through
    /// completion. Any failure after publication requires retaining all pins.
    pub unsafe fn handoff(&mut self) -> Result<()> {
        if self.state != State::Prepared
            || !self.regs.available()
            || !idle(self.layout.id, self.identity, self.revision)
        {
            return Err("AMD-Vi not ready");
        }
        let dte = self.layout.id as usize * 4;
        self.translation = self.memory()[dte];
        self.memory()[dte] = 1;
        core::mem::forget(self.permit.take());
        self.quarantine();
        fence(Ordering::SeqCst);
        let r = &self.regs;
        for (off, value) in [
            (0, self.phys | 511),
            (8, self.addr(CMD) | (8 << 56)),
            (16, self.addr(EVENT) | (8 << 56)),
        ] {
            r.write(off, value);
            if r.read(off) != value {
                return Err("AMD-Vi register readback");
            }
        }
        r.write(CTRL, START);
        self.flush(1)?;
        self.state = State::Blocked;
        Ok(())
    }
    /// # Safety
    /// The requester is still quiescent and its isolation group is held.
    /// No other DTE is changed. Other independent drivers can now be active.
    pub unsafe fn commit(&mut self) -> Result<()> {
        if self.state != State::Blocked
            || !self.mapped
            || self.faulted()
            || !idle(self.layout.id, self.identity, self.revision)
        {
            return Err("DMA publication not ready");
        }
        self.quarantine();
        fence(Ordering::SeqCst);
        ((self.ptr + self.layout.id as usize * 32) as *mut u64).write_volatile(self.translation);
        self.flush(2)?;
        self.state = State::Active;
        Ok(())
    }
    /// # Safety
    /// The owner has stopped DMA, drained posted writes and disabled mastering.
    /// On success only payload pins may be released. The DTE now blocks the
    /// requester. The live controller owns control pages until platform reset.
    pub unsafe fn retire(&mut self) -> Result<()> {
        if self.state != State::Active
            || self.faulted()
            || !idle(self.layout.id, self.identity, self.revision)
        {
            return Err("DMA not quiescent");
        }
        self.quarantine();
        ((self.ptr + self.layout.id as usize * 32) as *mut u64).write_volatile(1);
        self.flush(3)?;
        self.state = State::Retired;
        Ok(())
    }
}
impl Drop for Domain {
    fn drop(&mut self) {
        if self.state == State::Prepared {
            for i in 0..self.layout.pages {
                physical::free_frame(PhysAddr::new(self.addr(i)));
            }
        }
    }
}
