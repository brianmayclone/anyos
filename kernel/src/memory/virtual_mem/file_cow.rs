//! Weak index of immutable, resident pages of private file mappings.
//!
//! The index owns no frames. Only live PTEs and in-flight mappings own CoW
//! references. The last owner removes its entry before the physical page
//! can be freed or made writable. Collisions only reduce the hit rate.
//! Always read the actual file and compare every byte before sharing.

use super::*;
use alloc::vec::Vec;

#[derive(Clone, Copy, Default)]
struct Slot {
    tag: u32,
    frame: u32,
    // Independent reverse index. A frame collision evicts the old hint.
    reverse: u32,
}

static INDEX: Spinlock<Vec<Slot>> = Spinlock::new(Vec::new());
const WAYS: usize = 4;
const MAX_SLOTS: usize = 1 << 19;

/// The index is allocated once, only on systems using private file maps.
/// Allow at most 6 MiB of metadata. Allocation failure is just a miss.
pub(crate) fn prepare() -> bool {
    if !physmap::is_ready() {
        return false;
    }
    if !INDEX.lock().is_empty() {
        return true;
    }
    let count = (physical::total_frames() / 4)
        .clamp(4096, MAX_SLOTS)
        .next_power_of_two();
    let mut new = Vec::new();
    if new.try_reserve_exact(count).is_err() {
        return false;
    }
    new.resize(count, Slot::default());
    let mut index = INDEX.lock();
    if index.is_empty() {
        *index = new;
    }
    true
}

fn forget_in(index: &mut [Slot], frame: u32) {
    // The weak index is optional. Last-reference retirement still owns
    // the frame when no private file mapping has populated the cache.
    if index.is_empty() {
        return;
    }
    let owner = index[frame as usize % index.len()].reverse as usize;
    if index[owner].frame == frame {
        index[owner].frame = 0;
    }
}

/// Caller holds the page table lock and owns the only remaining reference.
pub(super) fn forget(phys: u64) {
    forget_in(&mut INDEX.lock(), (phys >> 12) as u32);
}

/// Serialize last-reference retirement against lookups, including when
/// called after a TLB shootdown outside the page table lock.
pub(super) fn release(phys: u64) -> bool {
    let mut index = INDEX.lock();
    if cow_refcount_release(phys) {
        forget_in(&mut index, (phys >> 12) as u32);
        return true;
    }
    false
}

fn bucket(tag: u32, count: usize) -> usize {
    (tag.wrapping_mul(0x9e37_79b1) as usize % count) & !(WAYS - 1)
}

/// Register a fully initialized frame before publishing it to user mode.
fn publish(phys: u64, tag: u32) -> bool {
    let Some(refs) = cow_slot(phys) else {
        return false;
    };
    let frame = (phys >> 12) as u32;
    if frame == 0 || (frame as u64) << 12 != phys {
        return false;
    }
    let mut index = INDEX.lock();
    let first = bucket(tag, index.len());
    let slot = (first..first + WAYS)
        .find(|&i| index[i].frame == 0 || index[i].tag == tag)
        .unwrap_or(first + ((tag >> 24) as usize % WAYS));
    let reverse = frame as usize % index.len();
    let old = index[reverse].reverse as usize;
    if index[old].frame as usize % index.len() == reverse {
        index[old].frame = 0;
    }
    refs.store(1, Ordering::Release);
    index[slot].tag = tag;
    index[slot].frame = frame;
    index[reverse].reverse = slot as u32;
    true
}

fn lookup(data: &[u8], tag: u32) -> Option<PhysAddr> {
    // Lock order: page tables -> index. This pairs the refcount increase
    // with an exclusive fault's count == 1 check and write enable.
    let saved = lock_page_table_mutation();
    let index = INDEX.lock();
    let first = bucket(tag, index.len());
    let found = index[first..first + WAYS].iter().find_map(|s| {
        if s.tag != tag || s.frame == 0 {
            return None;
        }
        let phys = PhysAddr::new((s.frame as u64) << 12);
        let ptr = physmap::phys_to_virt(phys)?;
        // SAFETY: the live index entry guarantees an immutable allocated
        // frame until we either acquire our own reference or leave.
        let bytes = unsafe { core::slice::from_raw_parts(ptr, FRAME_SIZE) };
        (bytes == data && cow_refcount_inc_for_fork(phys.as_u64())).then_some(phys)
    });
    drop(index);
    unlock_page_table_mutation(saved);
    found
}

/// Map one freshly read page. Never replace a PTE populated concurrently
/// by another mapping, a demand fault, or an overlapping MAP_FIXED.
pub(crate) fn map(
    pd: PhysAddr,
    va: u64,
    prot: u64,
    tag: u32,
    data: &[u8],
    frames: &mut physical::UserFrames,
) -> Option<bool> {
    let mut flags = PAGE_USER;
    if prot & 4 == 0 {
        flags |= page_nx_flag();
    }
    let full = data.len() == FRAME_SIZE;
    let hit = if full { lookup(data, tag) } else { None };
    let mut shared = hit.is_some();
    let frame = if let Some(frame) = hit {
        frame
    } else {
        let frame = frames.take()?;
        let Some(ptr) = physmap::phys_to_virt(frame) else {
            physical::free_frame(frame);
            return None;
        };
        // SAFETY: a newly allocated frame cannot be reached by users.
        unsafe {
            core::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len());
            core::ptr::write_bytes(ptr.add(data.len()), 0, FRAME_SIZE - data.len());
        }
        shared = full && publish(frame.as_u64(), tag);
        frame
    };
    if shared {
        flags |= PTE_COW | PTE_FILE_COW;
        if prot & 2 == 0 {
            flags |= PTE_COW_READONLY;
        }
    } else if prot & 2 != 0 {
        flags |= PAGE_WRITABLE;
    }
    let mapped = super::super::vma::with_live_mmap(pd, va, |_, shared| {
        if shared.is_some() { return None; }
        let virt = VirtAddr::new(va);
        let saved = lock_page_table_mutation();
        let ok = read_pte(virt) == 0 && map_page_locked(virt, frame, flags);
        unlock_page_table_mutation(saved);
        ok.then_some(())
    });
    if mapped.is_none() {
        release_user_frame(frame.as_u64() | flags | PAGE_PRESENT);
        return None;
    }
    Some(hit.is_some())
}

#[cfg(feature = "kunit")]
pub(crate) fn test_index(ctx: &mut crate::kunit::TestContext) {
    // Exercise the never-initialized state even if other tests already
    // populated the global index.
    forget_in(&mut [], 1);
    let mut slot = [Slot { tag: 7, frame: 1, reverse: 0 }];
    forget_in(&mut slot, 1);
    ctx.expect_true(slot[0].frame == 0, "last owner retires an indexed frame");
    if !prepare() {
        ctx.expect_true(false, "private file mapping index allocated");
        return;
    }
    let mut frames = physical::UserFrames::new(2);
    let Some(a) = frames.take() else {
        ctx.expect_true(false, "first file frame allocated");
        return;
    };
    let Some(b) = frames.take() else {
        physical::free_frame(a);
        ctx.expect_true(false, "second file frame allocated");
        return;
    };
    let mut bytes = alloc::vec![0u8; FRAME_SIZE];
    const TAG: u32 = 17;
    ctx.expect_true(zero_frame(a) && zero_frame(b), "test pages initialized");
    ctx.expect_true(publish(a.as_u64(), TAG), "first page registered");
    bytes[FRAME_SIZE - 1] = 1;
    ctx.expect_true(
        lookup(&bytes, TAG).is_none(),
        "full comparison detects changed last byte",
    );
    bytes[FRAME_SIZE - 1] = 0;
    ctx.expect_true(
        lookup(&bytes, TAG) == Some(a),
        "equal bytes acquire a reference",
    );
    ctx.expect_true(!release(a.as_u64()), "remaining mapping owns the frame");
    ctx.expect_true(publish(b.as_u64(), TAG), "replace the same hint");
    ctx.expect_true(release(a.as_u64()), "replaced entry holds no pin");
    ctx.expect_true(
        lookup(&bytes, TAG) == Some(b),
        "release of old frame preserves replacement",
    );
    ctx.expect_true(!release(b.as_u64()), "replacement still has one user");
    ctx.expect_true(release(b.as_u64()), "last release retires the entry");
    ctx.expect_true(
        lookup(&bytes, TAG).is_none(),
        "retired frame is not shared again",
    );
    physical::free_frame(a);
    physical::free_frame(b);
}
