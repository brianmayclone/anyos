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

/// File-backed pages start with one explicit reference at publication.
/// Unlike ordinary private mappings, zero can never transfer ownership.
/// Keep the decrement and hint retirement under the same index lock.
fn retire(index: &mut [Slot], phys: u64) -> Option<bool> {
    let old = cow_slot(phys)?
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1))
        .ok()?;
    if old == 1 {
        forget_in(index, (phys >> 12) as u32);
    }
    Some(old == 1)
}

/// A file hint alone is not proof of ownership. Shared objects use the
/// same counter storage, so never decrement one on a contradictory leaf.
/// PROT_NONE leaves are still resident and keep their file reference.
fn file_owner(pte: u64) -> bool {
    const REQUIRED: u64 = PAGE_PRESENT | PTE_COW | PTE_FILE_COW;
    const CONFLICT: u64 = PAGE_WRITABLE | PTE_SHARED | PTE_BORROWED | PTE_PRIVATE_DEVICE;
    pte & (REQUIRED | CONFLICT) == REQUIRED
        && matches!(pte & (PAGE_USER | PTE_USER_NONE), PAGE_USER | PTE_USER_NONE)
        && pte & ADDR_MASK != 0
}

pub(super) fn release(pte: u64) -> bool {
    let phys = pte & ADDR_MASK;
    let (result, empty) = {
        let mut index = INDEX.lock();
        let result = if file_owner(pte) { retire(&mut index, phys) } else { None };
        (result, index.is_empty())
    };
    // Report the first inconsistent retirement outside the index lock.
    // Flags distinguish a real file CoW mapping from a stray software bit.
    if result.is_none() || empty {
        static REPORTED: AtomicBool = AtomicBool::new(false);
        if !REPORTED.swap(true, Ordering::Relaxed) {
            crate::serial_println!(
                "[memory] file CoW retirement flags={:#x} indexed={} tracked={}",
                pte & !ADDR_MASK, !empty, result.is_some()
            );
        }
    }
    result == Some(true)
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
    if index.is_empty() || refs.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire).is_err() {
        return false;
    }
    let first = bucket(tag, index.len());
    let slot = (first..first + WAYS)
        .find(|&i| index[i].frame == 0 || index[i].tag == tag)
        .unwrap_or(first + ((tag >> 24) as usize % WAYS));
    let reverse = frame as usize % index.len();
    let old = index[reverse].reverse as usize;
    if index[old].frame as usize % index.len() == reverse {
        index[old].frame = 0;
    }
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
    let found = lookup_in(&index, data, tag);
    drop(index);
    unlock_page_table_mutation(saved);
    found
}

fn lookup_in(index: &[Slot], data: &[u8], tag: u32) -> Option<PhysAddr> {
    if index.is_empty() {
        return None;
    }
    let first = bucket(tag, index.len());
    index[first..first + WAYS].iter().find_map(|s| {
        if s.tag != tag || s.frame == 0 {
            return None;
        }
        let phys = PhysAddr::new((s.frame as u64) << 12);
        let refs = cow_slot(phys.as_u64())?;
        if refs.load(Ordering::Acquire) == 0 {
            return None;
        }
        let ptr = physmap::phys_to_virt(phys)?;
        // SAFETY: the live index entry guarantees an immutable allocated
        // frame until we either acquire our own reference or leave.
        let bytes = unsafe { core::slice::from_raw_parts(ptr, FRAME_SIZE) };
        (bytes == data && cow_refcount_inc_for_fork(phys.as_u64())).then_some(phys)
    })
}

/// Obtain the frame and leaf flags for one freshly read page. The caller
/// owns the returned reference until it has published the mapping.
fn acquire(
    prot: u64,
    tag: u32,
    data: &[u8],
    frames: &mut physical::UserFrames,
) -> Option<(PhysAddr, u64, bool)> {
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
    Some((frame, flags, hit.is_some()))
}

/// Pages that a file keeps for all its private mappings. Each has one
/// reference from there, so a write through a mapping always makes a copy.
#[derive(Default)]
pub(crate) struct Kept(Vec<u32>, usize);

impl Kept {
    /// Room for all pages of a file, allocated on first use.
    fn slot(&mut self, page: u64, pages: u64) -> Option<&mut u32> {
        if self.0.is_empty() {
            let count = usize::try_from(pages).ok()?;
            self.0.try_reserve_exact(count).ok()?;
            self.0.resize(count, 0);
        }
        self.0.get_mut(page as usize)
    }

    pub fn has(&self, page: u64) -> bool {
        self.0.get(page as usize).is_some_and(|&frame| frame != 0)
    }

    pub fn pages(&self) -> usize {
        self.0.iter().filter(|&&frame| frame != 0).count()
    }

    /// Keep a whole page that has just been read.
    pub fn add(&mut self, page: u64, pages: u64, tag: u32, data: &[u8], frames: &mut physical::UserFrames) {
        let Some(slot) = self.slot(page, pages).filter(|slot| **slot == 0) else { return };
        let Some((frame, flags, _)) = acquire(1, tag, data, frames) else { return };
        if flags & PTE_FILE_COW != 0 {
            *slot = (frame.as_u64() >> 12) as u32;
        } else {
            release_user_frame(frame.as_u64() | flags | PAGE_PRESENT);
        }
    }

    /// These pages have new content.
    pub fn forget(&mut self, pages: core::ops::Range<u64>) {
        let count = self.0.len() as u64;
        for slot in &mut self.0[pages.start.min(count) as usize..pages.end.min(count) as usize] {
            if *slot != 0 {
                Self::release(core::mem::take(slot));
            }
        }
    }

    /// A reference to a kept page for a new mapping, with its leaf flags.
    fn share(&self, page: u64, prot: u8) -> Option<(PhysAddr, u64)> {
        let frame = (*self.0.get(page as usize)? as u64) << 12;
        if frame == 0 || !cow_refcount_inc_for_fork(frame) {
            return None;
        }
        let mut flags = PAGE_USER | PTE_COW | PTE_FILE_COW;
        if prot & 4 == 0 { flags |= page_nx_flag(); }
        if prot & 2 == 0 { flags |= PTE_COW_READONLY; }
        Some((PhysAddr::new(frame), flags))
    }

    fn release(frame: u32) {
        release_user_frame((frame as u64) << 12 | PAGE_USER | PTE_COW | PTE_FILE_COW | PAGE_PRESENT);
    }

    /// Give up pages that no process has mapped at the moment, `most` or a few
    /// more. Goes on where the last call ended. Neither waits nor allocates.
    pub fn trim(&mut self, most: usize) -> usize {
        let (count, mut given) = (self.0.len(), 0);
        for _ in 0..count {
            self.1 = (self.1 + 1) % count;
            let slot = &mut self.0[self.1];
            if *slot != 0 && cow_slot((*slot as u64) << 12).is_some_and(|refs| refs.load(Ordering::Acquire) == 1) {
                Self::release(core::mem::take(slot));
                given += 1;
                if given >= most { break; }
            }
        }
        given
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        self.0.iter().filter(|&&frame| frame != 0).for_each(|&frame| Self::release(frame));
    }
}

/// Map pages into a program that has never run. Returns how many it took: all,
/// or those before the first address that is occupied.
fn place(pd: PhysAddr, va: u64, ready: &[(PhysAddr, u64)]) -> usize {
    let mut done = 0;
    let saved = crate::arch::hal::save_and_disable_interrupts();
    // Both address spaces share the kernel half and this CPU cannot be
    // preempted before the old one is restored.
    {
        let old = current_cr3();
        crate::arch::hal::switch_page_table(pd.as_u64());
        for &(frame, flags) in ready {
            let virt = VirtAddr::new(va + (done * FRAME_SIZE) as u64);
            if read_pte(virt) != 0 || !map_page(virt, frame, flags) {
                break;
            }
            done += 1;
        }
        crate::arch::hal::switch_page_table(old);
    }
    crate::arch::hal::restore_interrupt_state(saved);
    done
}

/// Read all pages of a file that are not kept so far. False if one is missing.
pub(crate) fn keep_all(file: &crate::fs::vfs::mapped::MappedFile) -> bool {
    const READ: u64 = 64;
    let pages = file.pages();
    let mut data = Vec::new();
    if data.try_reserve_exact(READ as usize * FRAME_SIZE).is_err() {
        return false;
    }
    for at in (0..pages).step_by(READ as usize) {
        let block = at..pages.min(at + READ);
        let count = block.end - at;
        if file.kept.lock().as_ref().is_some_and(|kept| block.clone().all(|page| kept.has(page))) {
            continue;
        }
        data.clear();
        data.resize(count as usize * FRAME_SIZE, 0);
        if file.read(at * FRAME_SIZE as u64, (block.end - 1) * FRAME_SIZE as u64, &mut data).is_none() {
            return false;
        }
        let mut frames = physical::UserFrames::new(count);
        let mut kept = file.kept.lock();
        let Some(kept) = kept.as_mut() else { return false };
        for (page, bytes) in block.clone().zip(data.chunks_exact(FRAME_SIZE)) {
            kept.add(page, pages, crate::memory::vma::lazy_files::tag(file, page), bytes, &mut frames);
        }
        if !block.clone().all(|page| kept.has(page)) {
            return false;
        }
    }
    true
}

/// All pages of a file, each with a reference for one new process.
pub(crate) struct Program(Vec<(PhysAddr, u64)>);

impl Program {
    /// None if the file changes meanwhile, or memory is short.
    pub fn load(file: &crate::fs::vfs::mapped::MappedFile) -> Option<Self> {
        const READ: u64 = 64;
        const ALL: u8 = 7;
        let pages = file.pages();
        let mut all = Self(Vec::new());
        all.0.try_reserve_exact(usize::try_from(pages).ok()?).ok()?;
        let mut data = Vec::new();
        while (all.0.len() as u64) < pages {
            let at = all.0.len() as u64;
            if let Some(page) = file.kept.lock().as_ref()?.share(at, ALL) {
                all.0.push(page);
                continue;
            }
            let count = READ.min(pages - at);
            data.clear();
            data.try_reserve_exact(count as usize * FRAME_SIZE).ok()?;
            data.resize(count as usize * FRAME_SIZE, 0);
            let last = at + count - 1;
            file.read(at * FRAME_SIZE as u64, last * FRAME_SIZE as u64, &mut data)?;
            let mut frames = physical::UserFrames::new(count);
            // A write in the meantime has taken the kept pages away.
            let mut kept = file.kept.lock();
            let kept = kept.as_mut()?;
            for (page, bytes) in (at..).zip(data.chunks_exact(FRAME_SIZE)) {
                kept.add(page, pages, crate::memory::vma::lazy_files::tag(file, page), bytes, &mut frames);
            }
            all.0.push(kept.share(at, ALL)?);
        }
        Some(all)
    }

    pub fn pages(&self) -> u64 {
        self.0.len() as u64
    }

    /// Take rights away before the pages are mapped. (written, run) for a page
    pub fn protect(&mut self, rights: impl Fn(u64) -> (bool, bool)) {
        for (page, (_, flags)) in (0..).zip(&mut self.0) {
            let (write, run) = rights(page);
            if !write { *flags |= PTE_COW_READONLY; }
            if !run { *flags |= page_nx_flag(); }
        }
    }

    pub fn map(mut self, pd: PhysAddr, va: u64) -> Result<u32, &'static str> {
        let count = self.0.len();
        for start in (0..count).step_by(64) {
            let end = count.min(start + 64);
            let done = place(pd, va + (start * FRAME_SIZE) as u64, &self.0[start..end]);
            // The process owns these now.
            self.0[start..start + done].fill((PhysAddr::new(0), 0));
            if done < end - start {
                return Err("Failed to map program pages");
            }
        }
        Ok(count as u32)
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        for (frame, flags) in self.0.iter().filter(|(frame, _)| frame.as_u64() != 0) {
            release_user_frame(frame.as_u64() | flags | PAGE_PRESENT);
        }
    }
}

/// Populate whole file pages of a program image that has never run. Read
/// only and untouched writable pages share one frame between all processes.
/// `data` holds complete pages, the target range must still be vacant.
pub(crate) fn map_image(
    pd: PhysAddr,
    va: u64,
    prot: u64,
    tag: impl Fn(u64) -> u32,
    data: &[u8],
    frames: &mut physical::UserFrames,
) -> bool {
    const BATCH: usize = 64;
    for (batch, bytes) in data.chunks(BATCH * FRAME_SIZE).enumerate() {
        let base = (batch * BATCH) as u64;
        // Compare and copy with interrupts enabled in the caller's address
        // space. Only the short page table update uses the foreign one.
        let mut ready = [(PhysAddr::new(0), 0u64); BATCH];
        let mut count = 0;
        for (i, page) in bytes.chunks_exact(FRAME_SIZE).enumerate() {
            let Some((frame, flags, _)) = acquire(prot, tag(base + i as u64), page, frames) else {
                break;
            };
            ready[i] = (frame, flags);
            count += 1;
        }
        let mut done = 0;
        if count == bytes.len() / FRAME_SIZE {
            done = place(pd, va + base * FRAME_SIZE as u64, &ready[..count]);
            if done == count {
                continue;
            }
        }
        for &(frame, flags) in &ready[done..count] {
            release_user_frame(frame.as_u64() | flags | PAGE_PRESENT);
        }
        return false;
    }
    true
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
    let (frame, flags, hit) = acquire(prot, tag, data, frames)?;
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
    Some(hit)
}

/// The same for a page that is read on first access. False if it is not
/// needed any more: somebody else was faster, or the mapping has changed.
pub(crate) fn map_lazy(
    pd: PhysAddr,
    va: u64,
    prot: u8,
    tag: u32,
    data: &[u8],
    frames: &mut physical::UserFrames,
    file: &alloc::sync::Arc<crate::fs::vfs::mapped::MappedFile>,
    offset: u64,
) -> bool {
    let Some((frame, flags, _)) = acquire(prot as u64, tag, data, frames) else { return false };
    install(pd, va, prot, frame, flags, file, offset)
}

/// Map a page that the file keeps, see `map_lazy`.
pub(crate) fn map_kept(
    pd: PhysAddr, va: u64, prot: u8, kept: &Kept,
    file: &alloc::sync::Arc<crate::fs::vfs::mapped::MappedFile>, offset: u64,
) -> bool {
    kept.share(offset / FRAME_SIZE as u64, prot)
        .is_some_and(|(frame, flags)| install(pd, va, prot, frame, flags, file, offset))
}

/// Takes over the reference to the frame.
fn install(
    pd: PhysAddr, va: u64, prot: u8, frame: PhysAddr, flags: u64,
    file: &alloc::sync::Arc<crate::fs::vfs::mapped::MappedFile>, offset: u64,
) -> bool {
    let mapped = super::super::vma::lazy_files::with_page(pd, va, file, offset, prot, || {
        let put = || {
            let virt = VirtAddr::new(va);
            let saved = lock_page_table_mutation();
            let ok = read_pte(virt) == 0 && map_page_locked(virt, frame, flags);
            unlock_page_table_mutation(saved);
            ok.then_some(())
        };
        if foreign::is_foreign(pd) { foreign::attached(pd, put) } else { put() }
    });
    if mapped.is_none() {
        release_user_frame(frame.as_u64() | flags | PAGE_PRESENT);
    }
    mapped.is_some()
}

#[cfg(feature = "kunit")]
pub(crate) fn test_index(ctx: &mut crate::kunit::TestContext) {
    // Exercise the never-initialized state even if other tests already
    // populated the global index.
    forget_in(&mut [], 1);
    ctx.expect_true(lookup_in(&[], &[], 1).is_none(), "empty index misses");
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
    let refs = cow_slot(a.as_u64()).unwrap();
    ctx.expect_true(retire(&mut [], a.as_u64()).is_none(), "untracked frame never freed");
    refs.store(2, Ordering::Release);
    ctx.expect_true(retire(&mut [], a.as_u64()) == Some(false), "empty index keeps second owner");
    ctx.expect_true(retire(&mut [], a.as_u64()) == Some(true), "empty index releases last owner");
    ctx.expect_true(retire(&mut [], a.as_u64()).is_none(), "repeat retirement refused");
    let leaf = a.as_u64() | PAGE_PRESENT | PTE_COW | PTE_FILE_COW;
    ctx.expect_true(file_owner(leaf | PAGE_USER), "read-only user leaf owns its reference");
    ctx.expect_true(file_owner(leaf | PTE_USER_NONE), "PROT_NONE keeps its reference");
    for invalid in [leaf, leaf & !PTE_COW | PAGE_USER, leaf | PAGE_USER | PTE_SHARED,
                    leaf | PAGE_USER | PAGE_WRITABLE, leaf | PAGE_USER | PTE_BORROWED,
                    leaf | PAGE_USER | PTE_USER_NONE] {
        ctx.expect_true(!file_owner(invalid), "contradictory leaf cannot retire a file frame");
    }
    let file_pte = |page: PhysAddr| page.as_u64() | PAGE_PRESENT | PAGE_USER | PTE_COW | PTE_FILE_COW;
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
    ctx.expect_true(!publish(a.as_u64(), TAG), "duplicate publication preserves live refs");
    ctx.expect_true(!release(file_pte(a)), "remaining mapping owns the frame");
    ctx.expect_true(publish(b.as_u64(), TAG), "replace the same hint");
    ctx.expect_true(release(file_pte(a)), "replaced entry holds no pin");
    ctx.expect_true(
        lookup(&bytes, TAG) == Some(b),
        "release of old frame preserves replacement",
    );
    ctx.expect_true(!release(file_pte(b)), "replacement still has one user");
    ctx.expect_true(release(file_pte(b)), "last release retires the entry");
    ctx.expect_true(
        lookup(&bytes, TAG).is_none(),
        "retired frame is not shared again",
    );
    physical::free_frame(a);
    physical::free_frame(b);
}

/// Exercise the real inactive-address-space walker, including the case
/// where the helper outlives its parent. No address space runs on a CPU.
#[cfg(feature = "kunit")]
pub(crate) fn test_reaper(ctx: &mut crate::kunit::TestContext) {
    struct Space(PhysAddr);
    impl Drop for Space {
        fn drop(&mut self) {
            destroy_user_page_directory(self.0);
        }
    }

    fn cycle(native: bool, parent_first: bool, tag: u32) -> Option<bool> {
        let parent = Space(if native {
            create_user_page_directory()?
        } else {
            create_user_page_directory_no_low_identity()?
        });
        let page = physical::alloc_frame_with(physical::FrameAllocPolicy::Any)?;
        if !zero_frame(page) || !publish(page.as_u64(), tag) {
            physical::free_frame(page);
            return None;
        }
        let addr = VirtAddr::new(if native { 0x0600_0000 } else { 0x0040_0000 });
        let flags = PAGE_USER | PTE_COW | PTE_FILE_COW | PTE_COW_READONLY;
        if !map_page_in_pd(parent.0, addr, page, flags) {
            release_user_frame(page.as_u64() | PAGE_PRESENT | flags);
            return None;
        }
        let child = Space(if native {
            clone_user_page_directory(parent.0)?
        } else {
            clone_user_page_directory_no_low_identity(parent.0)?
        });
        let refs = cow_slot(page.as_u64())?;
        let mut ok = refs.load(Ordering::Acquire) == 2;
        let (first, last) = if parent_first { (parent, child) } else { (child, parent) };
        drop(first);
        ok &= refs.load(Ordering::Acquire) == 1;
        let zero = [0u8; FRAME_SIZE];
        let hit = lookup(&zero, tag);
        ok &= hit == Some(page);
        if let Some(frame) = hit {
            release_user_frame(frame.as_u64() | PAGE_PRESENT | flags);
        }
        drop(last);
        ok &= refs.load(Ordering::Acquire) == 0;
        ok &= lookup(&zero, tag).is_none();
        Some(ok)
    }

    if !prepare() {
        ctx.expect_true(false, "file index allocated before teardown tests");
        return;
    }
    let before = physical::free_frame_count();
    for i in 0..32 {
        ctx.expect_true(
            cycle(i & 1 == 0, i & 2 == 0, 0xfeed_0000 + i) == Some(true),
            "teardown preserves remaining owner and evicts last file hint",
        );
    }
    ctx.expect_true(physical::free_frame_count() == before, "all test address spaces reclaimed");
}

/// Two processes started from one program share its pages. A batch that
/// meets an occupied page must release every frame it did not map.
#[cfg(feature = "kunit")]
pub(crate) fn test_image(ctx: &mut crate::kunit::TestContext) {
    const PAGES: usize = 70; // more than one batch
    const VA: u64 = 0x0040_0000;
    if !prepare() {
        ctx.expect_true(false, "file index allocated");
        return;
    }
    let mut data = alloc::vec![0u8; PAGES * FRAME_SIZE];
    for (i, page) in data.chunks_exact_mut(FRAME_SIZE).enumerate() {
        page.fill(i as u8 + 1);
    }
    let load = |pd: PhysAddr, prot: u64| {
        let mut frames = physical::UserFrames::new(PAGES as u64);
        map_image(pd, VA, prot, |page| 0xabcd_0000 + page as u32, &data, &mut frames)
    };
    let before = physical::free_frame_count();
    let spaces = [(); 3].map(|_| create_user_page_directory_no_low_identity());
    if let [Some(a), Some(b), Some(c)] = spaces {
        ctx.expect_true(load(a, 5), "first process loads the program");
        let one = physical::free_frame_count();
        ctx.expect_true(load(b, 5), "second process loads the program");
        // Only page tables are new. The first copy took a frame per page.
        ctx.expect_true(one - physical::free_frame_count() < 8, "second process shares the pages");
        ctx.expect_true(before - one >= PAGES, "first process owns the pages");
        let page = VirtAddr::new(VA + 66 * FRAME_SIZE as u64);
        ctx.expect_true(is_mapped_in_pd(b, page), "pages beyond the first batch are mapped");
        let used = physical::alloc_frame_with(physical::FrameAllocPolicy::Any);
        ctx.expect_true(used.is_some_and(|f| map_page_in_pd(c, page, f, PAGE_USER)), "page occupied");
        // One page in the middle of three tables, asked from all sides.
        let (at, far) = (page.as_u64(), 1024 * FRAME_SIZE as u64);
        ctx.expect_true(any_mapped_in_pd(c, at, 1), "the page itself is found");
        ctx.expect_true(any_mapped_in_pd(c, at - far, 2048), "it is found in a range over several tables");
        ctx.expect_true(!any_mapped_in_pd(c, at - far, 1024), "the pages before it are free");
        ctx.expect_true(!any_mapped_in_pd(c, at + FRAME_SIZE as u64, 1 << 20), "and those after it");
        ctx.expect_true(!any_mapped_in_pd(c, at, 0), "an empty range is free");
        ctx.expect_true(!load(c, 3), "an occupied page is never replaced");
    } else {
        ctx.expect_true(false, "page tables allocated");
    }
    for pd in spaces.into_iter().flatten() {
        destroy_user_page_directory(pd);
    }
    ctx.expect_true(physical::free_frame_count() == before, "every page released again");
}
