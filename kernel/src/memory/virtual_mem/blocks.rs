// SPDX-License-Identifier: MIT
//! 2 MiB pages for private anonymous memory of programs.
//!
//! One entry of a page directory maps such a block. It saves 512 page faults
//! and most TLB misses. Only a block that is mapped completely, writable and
//! used by one program can be one. Readers of single entries see the 4 KiB
//! entry that the block stands for. Whoever changes less than the block splits
//! it first: into a table with 512 entries for the same frames. That table is
//! set aside when the block is made, so splitting cannot fail.
//!
//! A block is never executable. Some Intel processors stop with a machine
//! check when code is fetched through a page whose size has just changed. In
//! memory that may hold code the first fetch splits the block instead.

use super::*;
use crate::memory::vma;

/// Marks the entry of a block, in contrast to the maps of the kernel itself.
const BLOCK: u64 = 1 << 59;
/// The program may run code from here.
const CODE: u64 = 1 << 60;
const ACCESSED: u64 = 1 << 5;
const DIRTY: u64 = 1 << 6;

pub(crate) const SIZE: u64 = 1 << 21;
pub(crate) const PAGES: usize = ENTRIES_PER_TABLE;

/// Tables set aside, one for each block, linked through their first entry.
/// Changed under PAGE_TABLE_LOCK only.
static TABLES: AtomicU64 = AtomicU64::new(0);

#[inline(always)]
pub(super) fn is_block(pde: u64) -> bool {
    pde & (PAGE_PRESENT | PAGE_HUGE | BLOCK) == PAGE_PRESENT | PAGE_HUGE | BLOCK
}

/// The 4 KiB entry for one page of a block.
#[inline]
pub(super) fn leaf(pde: u64, index: usize) -> u64 {
    let mut flags = pde & !(ADDR_MASK | PAGE_HUGE | BLOCK | CODE);
    if pde & CODE != 0 {
        flags &= !PAGE_NX;
    }
    (pde & ADDR_MASK_2M) + (index * FRAME_SIZE) as u64 | flags
}

fn table(frame: u64) -> *mut u64 {
    physmap::phys_to_virt(PhysAddr::new(frame)).expect("page table outside RAM").cast()
}

fn set_aside(frame: PhysAddr) {
    // SAFETY: nobody else uses this frame, and the lock protects the list.
    unsafe { table(frame.as_u64()).write_volatile(TABLES.load(Ordering::Relaxed)) };
    TABLES.store(frame.as_u64(), Ordering::Relaxed);
}

fn take_table() -> PhysAddr {
    let frame = TABLES.load(Ordering::Relaxed);
    assert!(frame != 0, "no table for a 2 MiB page");
    // SAFETY: as above.
    TABLES.store(unsafe { table(frame).read_volatile() }, Ordering::Relaxed);
    PhysAddr::new(frame)
}

/// Replace a block by its 512 pages. The caller holds PAGE_TABLE_LOCK, and
/// `slot` is the directory entry of `virt`. Other processors may go on using
/// the block: it leads to the same frames with the same rights.
pub(super) unsafe fn split_slot(slot: *mut u64, virt: VirtAddr) {
    let entry = AtomicU64::from_ptr(slot);
    let pde = entry.load(Ordering::Acquire);
    if !is_block(pde) {
        return;
    }
    let frame = take_table();
    let pages = table(frame.as_u64());
    for index in 0..PAGES {
        pages.add(index).write_volatile(leaf(pde, index) | ACCESSED | DIRTY);
    }
    entry.store(frame.as_u64() | PAGE_PRESENT | PAGE_WRITABLE | PAGE_USER, Ordering::Release);
    asm!("invlpg [{}]", in(reg) recursive_pt_base(virt), options(nostack, preserves_flags));
    asm!("invlpg [{}]", in(reg) virt.as_u64(), options(nostack, preserves_flags));
    // Through its recursive address the entry was a data page until now.
    detached::announce();
}

/// Directory entry of a user address in the active address space.
fn directory_slot(virt: VirtAddr) -> Option<*mut u64> {
    if virt.as_u64() >= 1 << 47 {
        return None;
    }
    let mut entry = current_cr3();
    for index in [virt.pml4_index(), virt.pdpt_index()] {
        // SAFETY: tables of the active address space, stable under the lock.
        entry = unsafe { physmap::phys_to_virt(PhysAddr::new(entry & ADDR_MASK))?.cast::<u64>().add(index).read_volatile() };
        if entry & (PAGE_PRESENT | PAGE_HUGE) != PAGE_PRESENT {
            return None;
        }
    }
    let directory = physmap::phys_to_virt(PhysAddr::new(entry & ADDR_MASK))?.cast::<u64>();
    Some(unsafe { directory.add(virt.pd_index()) })
}

/// Split the block at this address, if there is one. Under PAGE_TABLE_LOCK.
pub(super) fn split(virt: VirtAddr) {
    if let Some(slot) = directory_slot(virt) {
        // SAFETY: the slot belongs to this address and the lock is held.
        unsafe { split_slot(slot, virt) };
    }
}

/// Remove a block that lies completely in the range, and return its first
/// frame. The caller drops the translations of all processors, then releases
/// the frames.
pub(crate) fn take(virt: VirtAddr, end: u64) -> Option<PhysAddr> {
    if virt.as_u64() % SIZE != 0 || end < virt.as_u64().saturating_add(SIZE) {
        return None;
    }
    let saved = lock_page_table_mutation();
    let taken = directory_slot(virt).and_then(|slot| {
        // SAFETY: as in split().
        let pde = unsafe { slot.read_volatile() };
        if !is_block(pde) {
            return None;
        }
        unsafe {
            slot.write_volatile(0);
            asm!("invlpg [{}]", in(reg) recursive_pt_base(virt), options(nostack, preserves_flags));
            asm!("invlpg [{}]", in(reg) virt.as_u64(), options(nostack, preserves_flags));
        }
        detached::announce();
        Some((PhysAddr::new(pde & ADDR_MASK_2M), take_table()))
    });
    unlock_page_table_mutation(saved);
    let (block, table) = taken?;
    physical::free_frame(table);
    Some(block)
}

pub(crate) fn release(block: PhysAddr) {
    let mut batch = physical::FrameRelease::new();
    release_to(&mut batch, block);
}

fn release_to(batch: &mut physical::FrameRelease, block: PhysAddr) {
    for index in 0..PAGES {
        batch.push(PhysAddr::new(block.as_u64() + (index * FRAME_SIZE) as u64));
    }
}

/// The address space ends, and nobody uses it any more.
pub(super) fn retire(batch: &mut physical::FrameRelease, pde: u64) {
    release_to(batch, PhysAddr::new(pde & ADDR_MASK_2M));
    let saved = lock_page_table_mutation();
    let table = take_table();
    unlock_page_table_mutation(saved);
    batch.push(table);
}

/// Large pages need NX, see above. Old AMD processors do not cope with two
/// page sizes for one address, even for a moment.
fn supported() -> bool {
    use crate::arch::x86::cpuid;
    static STATE: AtomicU64 = AtomicU64::new(0);
    match STATE.load(Ordering::Relaxed) {
        0 => {
            let id = cpuid::cpuid(1, 0).0;
            let family = (id >> 8 & 15) + if id >> 8 & 15 == 15 { id >> 20 & 255 } else { 0 };
            let old = &cpuid::vendor()[..12] == b"AuthenticAMD" && family < 0x15;
            let yes = page_nx_flag() != 0 && !old && physmap::is_ready();
            STATE.store(if yes { 1 } else { 2 }, Ordering::Relaxed);
            yes
        }
        state => state == 1,
    }
}

/// Whether a quarter of the memory is free.
pub(super) fn plenty() -> bool {
    physical::free_frame_count() > physical::total_frames() / 4
}

/// Whether a program may get 2 MiB for the one page that it touches. One with
/// scattered accesses may never use the rest, and the pager cannot take memory
/// from programs with several threads. So 1 GiB has to be free besides.
fn plenty_unasked() -> bool {
    const GIB: usize = (1 << 30) / FRAME_SIZE;
    plenty() && (cfg!(feature = "kunit") || physical::free_frame_count() > GIB)
}

/// A block and its table, not mapped yet. Gives both back unless installed.
struct Fresh(Option<(PhysAddr, PhysAddr)>);

impl Fresh {
    /// Clears the memory as well, so not under a lock.
    fn new() -> Option<Self> {
        let block = physical::alloc_contiguous_with(PAGES, physical::FrameAllocPolicy::Any)?;
        let Some(table) = physical::alloc_frame_with(physical::FrameAllocPolicy::Any) else {
            release(block);
            return None;
        };
        let fresh = Self(Some((block, table)));
        let last = block.as_u64() + SIZE - FRAME_SIZE as u64;
        if block.as_u64() % SIZE != 0 || physmap::phys_to_virt(PhysAddr::new(last)).is_none()
            || physmap::phys_to_virt(table).is_none()
        {
            return None;
        }
        // SAFETY: the block is ours, and the direct map covers all of it.
        unsafe { core::ptr::write_bytes(physmap::phys_to_virt(block)?, 0, SIZE as usize) };
        Some(fresh)
    }

    /// Map the block where nothing is mapped. Under PAGE_TABLE_LOCK.
    fn install(&mut self, virt: VirtAddr, code: bool) -> bool {
        if !make_directory(virt) {
            return false;
        }
        let Some(slot) = directory_slot(virt) else { return false };
        // SAFETY: the slot belongs to this address and the lock is held.
        if unsafe { slot.read_volatile() } != 0 {
            return false;
        }
        let Some((block, table)) = self.0.take() else { return false };
        set_aside(table);
        let flags = PAGE_PRESENT | PAGE_WRITABLE | PAGE_USER | PAGE_HUGE | BLOCK | PAGE_NX
            | if code { CODE } else { 0 };
        unsafe { AtomicU64::from_ptr(slot).store(block.as_u64() | flags, Ordering::Release) };
        true
    }
}

impl Drop for Fresh {
    fn drop(&mut self) {
        if let Some((block, table)) = self.0.take() {
            release(block);
            physical::free_frame(table);
        }
    }
}

fn is_empty(virt: VirtAddr) -> bool {
    let saved = lock_page_table_mutation();
    // SAFETY: as in split(). Without a directory there is nothing either.
    let empty = directory_slot(virt).is_none_or(|slot| unsafe { slot.read_volatile() } == 0);
    unlock_page_table_mutation(saved);
    empty
}

/// The first access to a page. Maps the whole block around it if the program
/// may write everywhere in there.
pub(super) fn fault(pd: PhysAddr, addr: u64) -> bool {
    let base = VirtAddr::new(addr & !(SIZE - 1));
    if !supported() || !crate::arch::hal::interrupts_enabled() || !is_empty(base)
        || vma::with_block(pd, base.as_u64(), |_| Some(())).is_none() || !plenty_unasked()
    {
        return false;
    }
    let Some(mut fresh) = Fresh::new() else { return false };
    let installed = vma::with_block(pd, base.as_u64(), |protection| {
        let saved = lock_page_table_mutation();
        let done = fresh.install(base, protection & 4 != 0);
        unlock_page_table_mutation(saved);
        done.then_some(())
    });
    installed.is_some()
}

/// Map a block of memory that the caller has just reserved, writable and with
/// code if `flags` allow it. Without success the caller maps single pages.
pub(crate) fn populate(virt: VirtAddr, end: u64, flags: u64) -> bool {
    if virt.as_u64() % SIZE != 0 || end < virt.as_u64().saturating_add(SIZE)
        || !supported() || !plenty()
    {
        return false;
    }
    let Some(mut fresh) = Fresh::new() else { return false };
    let saved = lock_page_table_mutation();
    let done = fresh.install(virt, flags & PAGE_NX == 0);
    unlock_page_table_mutation(saved);
    done
}

/// A program fetched code from a page that is present. True if it may do that
/// and only the block, or a translation left from it, stood in the way.
pub(crate) fn open_for_code(addr: u64) -> bool {
    if addr >= 1 << 47 {
        return false;
    }
    let virt = VirtAddr::new(addr & !(FRAME_SIZE as u64 - 1));
    let saved = lock_page_table_mutation();
    split(virt);
    let allowed = read_pte(virt) & (PAGE_PRESENT | PAGE_USER | PAGE_NX) == PAGE_PRESENT | PAGE_USER;
    if allowed {
        // SAFETY: drops a translation only.
        unsafe { asm!("invlpg [{}]", in(reg) virt.as_u64(), options(nostack, preserves_flags)) };
    }
    unlock_page_table_mutation(saved);
    allowed
}

/// Blocks in use now, for the kernel tests.
#[cfg(feature = "kunit")]
pub(super) fn count() -> usize {
    let saved = lock_page_table_mutation();
    let (mut frame, mut n) = (TABLES.load(Ordering::Relaxed), 0);
    while frame != 0 {
        // SAFETY: the list only holds tables set aside.
        frame = unsafe { table(frame).read_volatile() };
        n += 1;
    }
    unlock_page_table_mutation(saved);
    n
}

/// Map, split, share and release blocks in address spaces that no thread uses.
#[cfg(feature = "kunit")]
pub(crate) fn test_blocks(ctx: &mut crate::kunit::TestContext) {
    use crate::arch::x86::pit::rdtsc;
    const BASE: u64 = 0x1_4000_0000;
    const BLOCKS: u64 = 32;
    const PAGE: u64 = FRAME_SIZE as u64;

    struct Space(PhysAddr);
    impl Drop for Space {
        fn drop(&mut self) {
            destroy_user_page_directory(self.0);
        }
    }
    fn within<R>(space: &Space, f: impl FnOnce() -> R) -> R {
        let saved = crate::arch::hal::save_and_disable_interrupts();
        let own = current_cr3();
        crate::arch::hal::switch_page_table(space.0.as_u64());
        let result = f();
        crate::arch::hal::switch_page_table(own);
        crate::arch::hal::restore_interrupt_state(saved);
        result
    }
    let word = |addr: u64| addr as *mut u64;

    if !supported() {
        crate::serial_println!("[kunit] no 2 MiB pages on this processor");
        return;
    }
    // The first address space ever leaves a table of the kernel behind.
    drop(create_user_page_directory_no_low_identity().map(Space));
    let (free, before) = (physical::free_frame_count(), count());
    let Some(space) = create_user_page_directory_no_low_identity().map(Space) else {
        return ctx.expect_true(false, "address space");
    };
    let end = BASE + BLOCKS * SIZE;
    // The best of several rounds: the first use of memory is slow in a
    // virtual machine.
    let mut block_ticks = u64::MAX;
    let again = within(&space, || (0..16).all(|_| {
        let start = rdtsc();
        let mapped = populate(VirtAddr::new(BASE), end, 0);
        block_ticks = block_ticks.min((rdtsc() - start) / PAGES as u64);
        mapped && take(VirtAddr::new(BASE), end).map(release).is_some()
    }));
    ctx.expect_true(again, "a block mapped and removed");
    let mapped = within(&space, || (0..BLOCKS).all(|i| populate(VirtAddr::new(BASE + i * SIZE), end, 0)));
    ctx.expect_true(mapped && count() == before + BLOCKS as usize, "blocks mapped");
    if !mapped {
        return;
    }
    // Each read says where the next one is, so none of them overlap.
    let pages = BLOCKS * PAGES as u64;
    let link = |i: u64| BASE + i * PAGE + 64 + i % 60 * 64;
    let walk = |space: &Space| within(space, || {
        let start = rdtsc();
        let last = (0..2 * pages).fold(link(0), |at, _| unsafe { word(at).read_volatile() });
        core::hint::black_box(last);
        (rdtsc() - start) / (2 * pages)
    });
    within(&space, || for page in (BASE..end).step_by(FRAME_SIZE) {
        let i = (page - BASE) / PAGE;
        unsafe {
            word(page).write_volatile(page);
            word(link(i)).write_volatile(link((i + 7919) % pages));
        }
    });
    let whole = walk(&space);

    let entries = within(&space, || {
        let pte = read_pte(VirtAddr::new(BASE + 5 * PAGE));
        let phys = virt_to_phys(VirtAddr::new(BASE + 5 * PAGE + 8));
        pte & (PAGE_HUGE | BLOCK | CODE | PAGE_NX) == 0
            && pte & (PAGE_PRESENT | PAGE_USER | PAGE_WRITABLE) == PAGE_PRESENT | PAGE_USER | PAGE_WRITABLE
            && phys == Some((pte & ADDR_MASK) + 8)
            && !populate(VirtAddr::new(BASE), end, 0)
            && current_resident_pages(BASE + PAGE, end) == BLOCKS * PAGES as u64 - 1
            && first_occupied_user_page(BASE - SIZE, end) == BASE
    });
    ctx.expect_true(entries, "a block reads like 4 KiB pages");

    let alone = within(&space, || {
        let pte = take_page(VirtAddr::new(BASE + 7 * PAGE));
        release_user_frame(pte);
        !is_page_mapped(VirtAddr::new(BASE + 7 * PAGE)) && is_page_mapped(VirtAddr::new(BASE + 8 * PAGE))
            && (0..PAGES as u64).filter(|i| *i != 7)
                .all(|i| unsafe { word(BASE + i * PAGE).read_volatile() } == BASE + i * PAGE)
            && protect_user_pages(BASE + SIZE + PAGE, BASE + SIZE + 2 * PAGE, 1)
            && !user_page_writable(BASE + SIZE + PAGE) && user_page_writable(BASE + SIZE)
            && open_for_code(BASE + 2 * SIZE)
            && demand_zero_page(VirtAddr::new(BASE + 7 * PAGE), PAGE_USER | PAGE_WRITABLE) == Some(true)
    });
    ctx.expect_true(alone && count() == before + BLOCKS as usize - 3, "splitting changes one page only");
    let unwanted = within(&space, || {
        let gone = take(VirtAddr::new(BASE + 3 * SIZE), end);
        gone.map(release).is_some() && take(VirtAddr::new(BASE + 4 * SIZE), BASE + 5 * SIZE - PAGE).is_none()
            && !is_page_mapped(VirtAddr::new(BASE + 3 * SIZE)) && populate(VirtAddr::new(BASE + 3 * SIZE), end, PAGE_NX)
            && unsafe { word(BASE + 3 * SIZE).read_volatile() } == 0 && !open_for_code(BASE + 3 * SIZE)
    });
    ctx.expect_true(unwanted, "a block is released and mapped again, empty");

    let child = clone_user_page_directory_no_low_identity(space.0).map(Space);
    ctx.expect_true(count() == before, "a fork splits all blocks");
    let private = child.as_ref().is_some_and(|child| {
        let at = BASE + 9 * SIZE + 3 * PAGE;
        within(child, || handle_cow_fault(at, false) && {
            unsafe { word(at).write_volatile(1) };
            true
        }) && within(&space, || unsafe { word(at).read_volatile() } == at)
    });
    ctx.expect_true(private, "parent and child are separate after a write");
    within(&space, || for i in 0..pages {
        let at = link(i);
        if handle_cow_fault(at, false) || user_page_writable(at) {
            unsafe { word(at).write_volatile(link((i + 7919) % pages)) };
        }
    });
    let single = walk(&space);
    drop(child);
    drop(space);
    finish_cow_writes();
    ctx.expect_true(count() == before && physical::free_frame_count() == free, "all memory is free again");
    crate::serial_println!("[kunit] 2 MiB pages: {} TSC ticks per 4 KiB mapped, access {} instead of {}",
        block_ticks, whole, single);
}
