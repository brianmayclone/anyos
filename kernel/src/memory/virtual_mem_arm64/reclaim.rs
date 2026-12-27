//! Release tables without any entry.

use super::*;

/// How many ranges `finish_release` takes at once.
pub(crate) const RELEASE_RANGES: usize = 32;

/// The pages of these ranges were removed. Release tables without any entry.
pub(crate) fn finish_release(ranges: &[(u64, u64)]) {
    for &(start, end) in ranges {
        reclaim_empty_user_tables(VirtAddr::new(start), end - start, true);
    }
}

pub(crate) fn reclaim_empty_user_tables(start: VirtAddr, size: u64, _shared: bool) {
    reclaim_in(root(start.as_u64()), start, size);
}

pub(super) fn reclaim_in(root: u64, start: VirtAddr, size: u64) {
    const SPAN: u64 = 1 << 21;
    let end = start.as_u64().saturating_add(size).min(USER_END);
    let mut addr = start.as_u64() & !(SPAN - 1);
    while addr < end {
        let (empty, next) = locked(|| detach_empty_tables(root, addr));
        if empty[0] != 0 {
            readers::wait_for_all();
        }
        for phys in empty.into_iter().filter(|&phys| phys != 0) {
            physical::free_frame(PhysAddr::new(phys));
        }
        addr = next;
    }
}

/// Take the empty tables above one address out, from the last level up.
pub(super) fn detach_empty_tables(root: u64, addr: u64) -> ([u64; 3], u64) {
    let mut path = [(core::ptr::null_mut::<u64>(), 0u64); 3];
    let mut depth = 0;
    let mut next = behind(addr, 21);
    let mut phys = root;
    for shift in [39, 30, 21] {
        // SAFETY: tables of the current program, stable under the lock.
        let at = unsafe { table(phys).add(index(addr, shift)) };
        let entry = unsafe { at.read_volatile() };
        if entry & TABLE != TABLE {
            next = behind(addr, shift);
            break;
        }
        path[depth] = (at, entry & ADDR_MASK);
        depth += 1;
        phys = entry;
    }
    let mut empty = [0; 3];
    for (n, &(at, phys)) in path[..depth].iter().rev().enumerate() {
        // SAFETY: as above.
        if (0..ENTRIES_PER_TABLE).any(|i| unsafe { table(phys).add(i).read_volatile() } != 0) {
            break;
        }
        unsafe { at.write_volatile(0) };
        empty[n] = phys;
    }
    if empty[0] != 0 {
        // Processors also remember the tables that they walked.
        mmu::flush_tlb_all();
    }
    (empty, next)
}
