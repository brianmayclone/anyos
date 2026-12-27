//! The tables themselves: the lock, the walk, and the only code that changes entries.

use super::*;

/// Marks a descriptor that leads to the next table.
pub(super) const TABLE: u64 = 0b11;

static PAGE_TABLE_LOCK: AtomicBool = AtomicBool::new(false);

pub(super) fn lock_page_table_mutation() -> u64 {
    let saved = crate::arch::hal::save_and_disable_interrupts();
    while !try_lock_page_tables() {
        core::hint::spin_loop();
        // Let a pending interrupt run if the caller allowed interrupts.
        crate::arch::hal::restore_interrupt_state(saved);
        core::hint::spin_loop();
        crate::arch::hal::save_and_disable_interrupts();
    }
    saved
}

pub(super) fn try_lock_page_tables() -> bool {
    PAGE_TABLE_LOCK.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed).is_ok()
}

pub(super) fn unlock_page_table_mutation(saved: u64) {
    PAGE_TABLE_LOCK.store(false, Ordering::Release);
    crate::arch::hal::restore_interrupt_state(saved);
}

pub(super) fn locked<R>(f: impl FnOnce() -> R) -> R {
    let saved = lock_page_table_mutation();
    let result = f();
    unlock_page_table_mutation(saved);
    result
}

pub(super) fn table(phys: u64) -> *mut u64 {
    physmap::phys_to_virt(PhysAddr::new(phys & ADDR_MASK)).expect("page table outside RAM").cast()
}

pub(super) fn index(addr: u64, shift: u32) -> usize {
    (addr >> shift) as usize & (ENTRIES_PER_TABLE - 1)
}

/// The first address behind the entry of this level.
pub(super) fn behind(addr: u64, shift: u32) -> u64 {
    (addr | ((1 << shift) - 1)).wrapping_add(1)
}

/// The tables in use for an address.
pub(super) fn root(addr: u64) -> u64 {
    if addr >> 63 != 0 { mmu::read_ttbr1() } else { mmu::read_ttbr0() }
}

/// The entry of a page. Err with the entry and level where the tables end.
/// The caller holds the lock or runs inside `readers::reading`.
pub(super) fn slot(root: u64, addr: u64) -> Result<*mut u64, (u64, u32)> {
    let mut phys = root;
    for shift in [39, 30, 21] {
        // SAFETY: tables of a live address space, the index is in range.
        let entry = unsafe { table(phys).add(index(addr, shift)).read_volatile() };
        if entry & TABLE != TABLE {
            return Err((entry, shift));
        }
        phys = entry;
    }
    // SAFETY: as above.
    Ok(unsafe { table(phys).add(index(addr, 12)) })
}

/// The entry of a page, with new tables if some are missing. The caller holds
/// the lock. None if memory runs out or a block is in the way.
pub(super) fn slot_or_new(root: u64, addr: u64) -> Option<*mut u64> {
    let mut phys = root;
    for shift in [39, 30, 21] {
        // SAFETY: as in slot(), and nobody else changes tables.
        let at = unsafe { &*table(phys).add(index(addr, shift)).cast::<AtomicU64>() };
        let mut entry = at.load(Ordering::Acquire);
        if entry & 1 == 0 {
            let frame = physical::alloc_frame_with(physical::FrameAllocPolicy::Any)?;
            zero_frame(frame);
            entry = frame.as_u64() | TABLE;
            // A processor must see the zeros before it can reach the table.
            at.store(entry, Ordering::Release);
            mmu::publish_tables();
        } else if entry & TABLE != TABLE {
            return None;
        }
        phys = entry;
    }
    // SAFETY: as in slot().
    Some(unsafe { table(phys).add(index(addr, 12)) })
}

/// The descriptor for these flags. A combination that ARM64 does not know is
/// a mistake in the kernel: tests stop there, else the page is refused.
pub(super) fn descriptor(entry: u64) -> Option<u64> {
    let result = pte::encode(entry);
    if result.is_none() {
        #[cfg(feature = "kunit")]
        panic!("unknown page flags {entry:#x}");
        #[cfg(not(feature = "kunit"))]
        crate::serial_println!("[memory] unknown page flags {:#x}", entry & !ADDR_MASK);
    }
    result
}

/// An entry of the last level in the flags of this module. Whether the page
/// was written is only told by `pte_is_dirty`.
pub(super) unsafe fn load_leaf(slot: *mut u64) -> u64 {
    loop {
        // The lock holder writes the new entry at once, with interrupts off.
        match slot.read_volatile() {
            pte::CHANGING => core::hint::spin_loop(),
            entry => return pte::decode(entry) & !pte::soft::DIRTY,
        }
    }
}

/// Write an entry that no processor uses yet.
pub(super) unsafe fn store_leaf(slot: *mut u64, entry: u64) {
    slot.write_volatile(descriptor(entry).unwrap_or(0));
}

/// Replace an entry. No processor uses the old one when this returns. The
/// caller holds the lock.
pub(super) fn replace(slot: *mut u64, addr: u64, entry: u64) -> bool {
    let Some(new) = descriptor(entry) else { return false };
    // SAFETY: an entry of a live table, and only the lock holder writes it.
    unsafe {
        let old = slot.read_volatile();
        if old == new {
            return true;
        }
        if pte::runs_code(new) && (!pte::runs_code(old) || (old ^ new) & ADDR_MASK != 0 || pte::seals(old, new)) {
            // The bytes were written as data, perhaps through the direct map.
            if let Some(code) = physmap::phys_to_virt(PhysAddr::new(new & ADDR_MASK)) {
                mmu::sync_code(code, FRAME_SIZE);
            }
        }
        if pte::needs_break(old, new) {
            slot.write_volatile(pte::CHANGING);
            mmu::flush_tlb_va(addr);
        }
        slot.write_volatile(new);
        if pte::is_valid(old) && !pte::needs_break(old, new) {
            mmu::flush_tlb_va(addr);
        } else {
            mmu::publish_tables();
        }
    }
    true
}

pub(super) fn read_in(root: u64, addr: u64) -> u64 {
    readers::reading(|| match slot(root, addr) {
        // SAFETY: slot() found it in a live table.
        Ok(slot) => unsafe { load_leaf(slot) },
        Err((entry, shift)) if entry & TABLE == 1 && shift < 39 => {
            let inside = (1u64 << shift) - 1;
            entry & ADDR_MASK & !inside | addr & inside & ADDR_MASK | PAGE_PRESENT | PAGE_WRITABLE | PAGE_HUGE
        }
        Err(_) => 0,
    })
}

pub fn read_pte(virt: VirtAddr) -> u64 {
    read_in(root(virt.as_u64()), virt.as_u64())
}

pub(super) fn write_leaf_pte(virt: VirtAddr, entry: u64) -> bool {
    let addr = virt.as_u64();
    slot(root(addr), addr).is_ok_and(|slot| replace(slot, addr, entry))
}

/// The way to a page: the tables in use, and the entry of every level in the
/// flags of this module.
pub(crate) fn fault_walk(addr: u64) -> (u64, [u64; 4]) {
    locked(|| {
        let start = root(addr);
        let mut phys = start;
        let mut entries = [0; 4];
        for (entry, shift) in entries.iter_mut().zip([39, 30, 21, 12]) {
            // SAFETY: tables of a live address space, stable under the lock.
            let at = unsafe { table(phys).add(index(addr, shift)) };
            if shift == 12 {
                // SAFETY: as above, and this is the last level.
                *entry = unsafe { load_leaf(at) };
                break;
            }
            // SAFETY: as above.
            phys = unsafe { at.read_volatile() };
            if phys & TABLE != TABLE {
                break;
            }
            // Tables restrict nothing here, only the last level does.
            *entry = phys & ADDR_MASK | PAGE_PRESENT | PAGE_WRITABLE | PAGE_USER;
        }
        (start, entries)
    })
}
