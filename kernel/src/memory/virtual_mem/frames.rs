// Who owns the frame behind a page: reference counts of shared frames.
// The paging code of each processor type includes this file.

/// Each populated arena has a pinned byte per frame. Zero means the
/// original owner has never shared this page. Saturation uses eager copy.
const COW_REFCOUNT_MAX: u8 = 250;

fn cow_slot(phys: u64) -> Option<&'static core::sync::atomic::AtomicU8> {
    physical::cow_slot((phys / FRAME_SIZE as u64) as usize)
}

/// Fork: account one more CoW reference for `phys`. A frame entering CoW for
/// the first time gets count 2 (parent + child). Returns false when the frame
/// cannot be CoW-shared (no table, frame outside table, count saturated) —
/// the caller must eager-copy instead.
fn cow_refcount_inc_for_fork(phys: u64) -> bool {
    let Some(slot) = cow_slot(phys) else {
        return false;
    };
    slot.fetch_update(Ordering::AcqRel, Ordering::Acquire, |c| {
        if c >= COW_REFCOUNT_MAX {
            None
        } else if c == 0 {
            Some(2)
        } else {
            Some(c + 1)
        }
    })
    .is_ok()
}

/// Drop one CoW reference for `phys`. Returns true when the caller now owns
/// the frame exclusively and is responsible for freeing (unmap/destroy) or
/// claiming (fault path) it.
fn cow_refcount_release(phys: u64) -> bool {
    let Some(slot) = cow_slot(phys) else {
        return true; // not tracked — treat as exclusively owned
    };
    match slot.fetch_update(Ordering::AcqRel, Ordering::Acquire, |c| {
        if c == 0 {
            None // not CoW — caller owns it
        } else {
            Some(c - 1)
        }
    }) {
        Err(_) => true,       // count was 0: plain private frame
        Ok(old) => old <= 1,  // released the last reference
    }
}

/// A shared memory object owns one reference independently of its VMAs.
pub(crate) fn retain_shared_frame(frame: PhysAddr) -> bool {
    cow_refcount_inc_for_fork(frame.as_u64())
}

/// Take a freshly allocated frame into shared ownership with one reference.
pub(crate) fn adopt_image_frame(frame: PhysAddr) -> bool {
    cow_slot(frame.as_u64())
        .is_some_and(|n| n.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire).is_ok())
}

/// Undo adopt_image_frame() before anyone else has seen the frame.
pub(crate) fn disown_image_frame(frame: PhysAddr) {
    cow_refcount_release(frame.as_u64());
}

/// Caller holds the backing object's mutation lock, excluding new maps.
pub(crate) fn shared_frame_mapped(frame: PhysAddr) -> bool {
    cow_slot(frame.as_u64()).is_some_and(|count| count.load(Ordering::Acquire) > 1)
}

pub(crate) fn release_shared_frame(frame: PhysAddr) {
    if cow_refcount_release(frame.as_u64()) {
        physical::free_frame(frame);
    }
}

/// Return the frame only when this PTE owned its last reference.
/// Registry mappings and device pages are released by their own owners.
fn detach_user_frame(pte: u64) -> Option<PhysAddr> {
    if pte & (PAGE_PRESENT | PTE_BORROWED) != PAGE_PRESENT {
        return None;
    }
    let phys = pte & ADDR_MASK;
    if pte & PTE_FILE_COW != 0 {
        return file_cow::release(pte).then_some(PhysAddr::new(phys));
    }
    if pte & (PTE_COW | PTE_SHARED | PTE_GUEST_RAM) != 0 && !cow_refcount_release(phys) {
        return None;
    }
    Some(PhysAddr::new(phys))
}

pub fn release_user_frame(pte: u64) {
    if let Some(frame) = detach_user_frame(pte) {
        physical::free_frame(frame);
    }
}

/// The caller has already invalidated translations for these removed PTEs.
pub(crate) fn release_user_frames(ptes: &[u64]) {
    let mut batch = physical::FrameRelease::new();
    for &pte in ptes {
        if let Some(frame) = detach_user_frame(pte) {
            batch.push(frame);
        }
    }
}

/// Copy an allocator-owned RAM page using the permanent kernel alias. Neither
/// user addresses nor shared temporary kernel PTEs are needed on the fault path.
fn copy_private_frame(source: u64) -> Option<PhysAddr> {
    let src = physmap::phys_to_virt(PhysAddr::new(source))?;
    let frame = physical::alloc_frame_with(physical::FrameAllocPolicy::Any)?;
    if frame.as_u64() == source {
        // Never put a live source page back on the free list.
        return None;
    }
    let Some(dst) = physmap::phys_to_virt(frame) else {
        physical::free_frame(frame);
        return None;
    };
    unsafe { core::ptr::copy_nonoverlapping(src, dst, FRAME_SIZE) };
    Some(frame)
}
