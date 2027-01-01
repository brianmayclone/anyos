//! Kernel stacks in an address range of their own.
//!
//! Each thread needs a kernel stack of 512 KiB or more. In the heap, the
//! stacks of many former threads kept that memory for good, and 656 MiB of
//! addresses limited the threads of all programs together.
//!
//! Every stack gets a slot of 4 MiB. It lies at the end of the slot, and at
//! least 2 MiB below it are never mapped, so an overflow hits a missing page
//! and not other data. When a thread has ended:
//!
//! 1. Its frames are free at once. Nobody uses the addresses any more, but
//!    processors may still remember them.
//! 2. The slot waits until all processors have forgotten the addresses. This
//!    is done for many slots together.
//! 3. Only then does the slot get new frames.
//!
//! A few stacks stay mapped for the next threads.

use crate::memory::address::PhysAddr;
use crate::memory::{physical, physmap};
use crate::sync::spinlock::Spinlock;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

const PAGE: usize = 4096;
/// Lowest address, PML4 entry 401, next to the window of `physmap::join`.
/// `context_switch.asm` knows this range as well.
const BASE: u64 = 0xFFFF_C880_0000_0000;
pub(super) const PML4_INDEX: usize = 401;
const SLOT_BYTES: u64 = 4 << 20;
const SLOTS: usize = 16384;
const NONE: u32 = u32::MAX;
const _: () = assert!(BASE == 0xFFFF_C880_0000_0000 && SLOTS as u64 * SLOT_BYTES == 0x10_0000_0000);
/// Largest stack: the pages of one page table.
const MAX_BYTES: usize = 2 << 20;

/// Size of the stacks that stay mapped, the one of threads of programs.
const WARM_BYTES: usize = 512 * 1024;
const MAX_WARM: u32 = 32;
/// Below this many free frames (64 MiB) no stack stays mapped.
const WARM_FREE_FRAMES: usize = 16384;
/// Slots that wait before all processors are interrupted for them.
const RETIRE_BATCH: u32 = 64;
/// Frames that stay free for others.
const RESERVE: usize = 256;

const PRESENT: u64 = 1 << 0;
const WRITABLE: u64 = 1 << 1;
const FRAME: u64 = 0x000F_FFFF_FFFF_F000;

/// End of the stack that an address belongs to. None for one outside this range.
pub fn end_of(address: u64) -> Option<u64> {
    let at = address.checked_sub(BASE).filter(|at| *at < SLOTS as u64 * SLOT_BYTES)?;
    Some(BASE + (at / SLOT_BYTES + 1) * SLOT_BYTES)
}

/// The table for the whole range, set before the first process exists.
static PDPT: AtomicU64 = AtomicU64::new(0);

/// Links of the lists below. A slot is in one list at most.
static NEXT: [AtomicU32; SLOTS] = [const { AtomicU32::new(NONE) }; SLOTS];

struct Slots {
    /// First slot that was never used.
    fresh: u32,
    /// Not mapped, and no processor remembers the addresses.
    free: u32,
    /// Not mapped, but processors may remember the addresses.
    retired: u32,
    retired_count: u32,
    /// Mapped stacks of `WARM_BYTES` without a thread.
    warm: u32,
    warm_count: u32,
}

static STATE: Spinlock<Slots> = Spinlock::new(Slots {
    fresh: 0,
    free: NONE,
    retired: NONE,
    retired_count: 0,
    warm: NONE,
    warm_count: 0,
});

fn push(list: &mut u32, slot: u32) {
    NEXT[slot as usize].store(*list, Ordering::Relaxed);
    *list = slot;
}

fn pop(list: &mut u32) -> Option<u32> {
    let slot = *list;
    if slot == NONE {
        return None;
    }
    *list = NEXT[slot as usize].load(Ordering::Relaxed);
    Some(slot)
}

/// `physmap::init` hands over the table of the range.
pub(super) fn init(pdpt: u64) {
    PDPT.store(pdpt, Ordering::Release);
}

/// Whether a stack may have this address: in the range above, or in the
/// upper 2 GiB, where the stacks of the start of the system are.
#[inline]
pub(crate) const fn plausible(addr: u64) -> bool {
    addr >= 0xFFFF_FFFF_8000_0000
        || (addr >= BASE && addr <= BASE + SLOTS as u64 * SLOT_BYTES)
}

/// The next table below `slot`. Expects the lock, tables are never freed.
unsafe fn table(slot: *mut u64) -> Option<*mut u64> {
    let entry = slot.read_volatile();
    if entry & PRESENT != 0 {
        return Some(physmap::phys_to_virt(PhysAddr::new(entry & FRAME))? as *mut u64);
    }
    let frame = physical::alloc_frame_with(physical::FrameAllocPolicy::Any)?;
    let Some(new) = physmap::phys_to_virt(frame) else {
        physical::free_frame(frame);
        return None;
    };
    core::ptr::write_bytes(new, 0, PAGE);
    slot.write_volatile(frame.as_u64() | PRESENT | WRITABLE);
    Some(new as *mut u64)
}

/// Page table of the upper half of a slot. Expects the lock.
fn page_table(slot: u32) -> Option<*mut u64> {
    let pdpt = PDPT.load(Ordering::Acquire);
    if pdpt == 0 {
        return None;
    }
    // Two entries of the directory for each slot.
    let index = slot as usize * 2 + 1;
    // SAFETY: the tables of this range belong to this module, and the lock
    // serializes changes to them.
    unsafe {
        let pdpt = physmap::phys_to_virt(PhysAddr::new(pdpt))? as *mut u64;
        let directory = table(pdpt.add(index / 512))?;
        table(directory.add(index % 512))
    }
}

/// Take the frames of a stack back. The slot must not be in use any more.
/// Expects the lock.
fn unmap(slot: u32) {
    let Some(table) = page_table(slot) else { return };
    for index in 0..512 {
        // SAFETY: as in `page_table`. The entry goes before its frame.
        let entry = unsafe {
            let entry = table.add(index).read_volatile();
            table.add(index).write_volatile(0);
            entry
        };
        if entry & PRESENT != 0 {
            physical::free_frame(PhysAddr::new(entry & FRAME));
        }
    }
}

fn retire(state: &mut Slots, slot: u32) {
    unmap(slot);
    push(&mut state.retired, slot);
    state.retired_count += 1;
}

/// Give the stacks without a thread back, because memory is short.
pub(crate) fn release_warm() -> bool {
    let mut released = false;
    loop {
        // One at a time, others may wait for the lock.
        let mut state = STATE.lock();
        let Some(slot) = pop(&mut state.warm) else { return released };
        state.warm_count -= 1;
        retire(&mut state, slot);
        released = true;
    }
}

/// Make retired slots usable again. All processors have to answer, so the
/// caller must not hold a lock that another one waits for.
fn recycle() {
    let mut first = {
        let mut state = STATE.lock();
        state.retired_count = 0;
        core::mem::replace(&mut state.retired, NONE)
    };
    if first == NONE {
        return;
    }
    crate::arch::x86::smp::flush_shared_kernel_mappings();
    let mut state = STATE.lock();
    while let Some(slot) = pop(&mut first) {
        push(&mut state.free, slot);
    }
}

fn take_slot() -> Option<u32> {
    // With interrupts off the caller may hold any lock.
    let may_wait = crate::arch::hal::interrupts_enabled();
    if may_wait && STATE.lock().retired_count >= RETIRE_BATCH {
        recycle();
    }
    loop {
        let mut state = STATE.lock();
        if let Some(slot) = pop(&mut state.free) {
            return Some(slot);
        }
        if (state.fresh as usize) < SLOTS {
            state.fresh += 1;
            return Some(state.fresh - 1);
        }
        if !may_wait || state.retired == NONE {
            return None;
        }
        drop(state);
        recycle();
    }
}

fn map(slot: u32, pages: usize) -> bool {
    if physical::free_frames() < pages + RESERVE {
        return false;
    }
    let Some(table) = ({
        let _state = STATE.lock();
        page_table(slot)
    }) else {
        return false;
    };
    let mut frames = physical::UserFrames::new(pages as u64);
    for index in 512 - pages..512 {
        let Some(frame) = frames.take() else { return false };
        let Some(ptr) = physmap::phys_to_virt(frame) else {
            physical::free_frame(frame);
            return false;
        };
        // SAFETY: the frame is new, and the slot belongs to the caller. No
        // processor remembers its addresses.
        unsafe {
            core::ptr::write_bytes(ptr, 0, PAGE);
            table.add(index).write_volatile(frame.as_u64() | PRESENT | WRITABLE);
        }
    }
    // The first page of the stack names an overflow in the crash report.
    if pages < 512 {
        // SAFETY: as above.
        unsafe { table.add(511 - pages).write_volatile(crate::memory::virtual_mem::PTE_GUARD) };
    }
    true
}

/// A kernel stack. The lowest page is missing and catches an overflow.
pub(crate) struct KernelStack {
    slot: u32,
    size: usize,
}

impl KernelStack {
    /// `size` counts the missing page.
    pub(crate) fn alloc(size: usize) -> Option<Self> {
        if size % PAGE != 0 || size < 4 * PAGE || size > MAX_BYTES {
            return None;
        }
        if size == WARM_BYTES {
            let mut state = STATE.lock();
            if let Some(slot) = pop(&mut state.warm) {
                state.warm_count -= 1;
                return Some(Self { slot, size });
            }
        }
        loop {
            let slot = take_slot()?;
            if map(slot, size / PAGE - 1) {
                return Some(Self { slot, size });
            }
            // Processors may already remember the pages mapped so far.
            retire(&mut STATE.lock(), slot);
            if !release_warm() {
                return None;
            }
        }
    }

    pub(crate) fn as_ptr(&self) -> *mut u8 {
        (BASE + (self.slot as u64 + 1) * SLOT_BYTES - self.size as u64) as *mut u8
    }

    pub(crate) fn len(&self) -> usize {
        self.size
    }
}

impl Drop for KernelStack {
    fn drop(&mut self) {
        let mut state = STATE.lock();
        if self.size == WARM_BYTES
            && state.warm_count < MAX_WARM
            && physical::free_frames() > WARM_FREE_FRAMES
        {
            push(&mut state.warm, self.slot);
            state.warm_count += 1;
        } else {
            retire(&mut state, self.slot);
        }
    }
}
