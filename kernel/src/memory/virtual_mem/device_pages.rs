//! Take a range of a graphics card's window out of a program for good, so
//! that the window can hold memory of another program afterwards.
//!
//! These pages exist once: fork skips them, mremap copies their contents,
//! mprotect leaves them alone, and `virt_to_phys` does not
//! give out their addresses. Finding all of them where they were put is
//! therefore proof that no other translation is left. `exchange_window` moves
//! them within the program, there is still one of each.
use super::*;
use alloc::vec::Vec;
use core::sync::atomic::AtomicU32;

/// Separate pieces that one call reports.
const PIECES: usize = 64;

/// Remove the pages at `at` in the current program that still show the window
/// from `phys` on. True if that were all of them and no processor uses one of
/// them any more. False if one was missing, for example because the program
/// has unmapped a part itself. The others are gone even then, and the caller
/// must keep this part of the window reserved until the program has ended.
/// The pieces, start and length, are the addresses where pages were found.
/// The caller frees them. Anything else there belongs to somebody else.
/// Call without locks.
pub(crate) fn take_window(at: u64, phys: u64, bytes: u64) -> (bool, Vec<(u64, u64)>) {
    const TABLE: u64 = (FRAME_SIZE * ENTRIES_PER_TABLE) as u64;
    if bytes == 0 || (at | phys | bytes) & 4095 != 0 || at.checked_add(bytes).is_none_or(|end| end > 1 << 47) {
        return (false, Vec::new());
    }
    let mut pieces: Vec<(u64, u64)> = Vec::with_capacity(PIECES);
    let mut found = 0;
    let mut offset = 0;
    while offset < bytes {
        // Let others at the lock between two page tables.
        let end = bytes.min((at + offset & !(TABLE - 1)) + TABLE - at);
        let saved = lock_page_table_mutation();
        while offset < end {
            if let Some((pte, 12, (_, Some(slot)))) = user_walk(VirtAddr::new(at + offset)) {
                if pte & PTE_PRIVATE_DEVICE != 0 && pte & ADDR_MASK == phys + offset {
                    // SAFETY: a live table of this address space, stable under the lock.
                    unsafe { slot.write_volatile(0) };
                    found += FRAME_SIZE as u64;
                    let room = pieces.len() < PIECES;
                    match pieces.last_mut() {
                        Some((start, length)) if *start + *length == at + offset => *length += FRAME_SIZE as u64,
                        // No allocation under the lock. What does not fit
                        // stays reserved, empty, until the program ends.
                        _ if room => pieces.push((at + offset, FRAME_SIZE as u64)),
                        _ => {}
                    }
                }
            }
            offset += FRAME_SIZE as u64;
        }
        unlock_page_table_mutation(saved);
    }
    if found != 0 {
        reclaim_empty_user_tables(VirtAddr::new(at), bytes, true);
    }
    (found == bytes, pieces)
}

/// A page whose contents move to another frame right now. Whoever writes to
/// it gets its right back in `write_to_moving`, and the move starts again.
/// Never together with PAGE_WRITABLE or PTE_COW.
pub(super) const PTE_MOVING: u64 = 1 << 61;
/// Together with PTE_MOVING: the page has its new frame, but another
/// processor may still read the old one. Nobody may write until it is gone.
/// The processor that set this has interrupts off until it takes it away.
pub(super) const PTE_MOVED: u64 = 1 << 62;
/// Steps that have pages with PTE_MOVED.
static MOVED: AtomicU32 = AtomicU32::new(0);
/// Several other threads would have to write at just the wrong time each time.
const TRIES: usize = 20;
/// What a step of the exchange does outside of the lock.
enum Stage {
    /// Copy to the first address from the second one, so many bytes.
    Copy(u64, u64, u64),
    /// The pages from here on have PTE_MOVED. Only tests do something now.
    Moved(u64),
}
type Work<'a> = &'a mut dyn FnMut(Stage) -> bool;

/// Let two ranges of the current program change places: one shows the window
/// from `phys` on, the other is private memory of the program. False, and
/// nothing has changed, if the pages are of another kind. The frames stay with
/// their entries, so that each is still given back as what it is.
/// The program finds the same contents at `memory` as before, also what other
/// threads write there meanwhile. `at` has no useful contents afterwards.
/// Shared memory takes part if nobody else has it. `of_file`: a file in memory
/// may have it as well, which then keeps the old contents until the pages are
/// back.
/// After a fork the private pages may belong to two programs. The program gets
/// its own copy first.
/// The pages the program must not use meanwhile, by futex or for input and
/// output, as both hold on to a frame.
/// Every other way to free one of these pages must flush whole address spaces,
/// as `flush_user_translations` does: a processor may know the frame by the
/// address that it had before.
/// Call without locks.
pub(crate) fn exchange_window(at: u64, memory: u64, phys: u64, bytes: u64, of_file: bool) -> bool {
    exchange_with(at, memory, phys, bytes, of_file, &mut |stage| match stage {
        // SAFETY: `exchange_with` has checked that both ranges lie in the lower half and are apart.
        Stage::Copy(to, from, n) => unsafe {
            crate::memory::user_copy::copy(to as *mut u8, from as *const u8, n as usize)
        },
        Stage::Moved(_) => true,
    })
}

fn exchange_with(at: u64, memory: u64, phys: u64, bytes: u64, of_file: bool, work: Work) -> bool {
    let owners = 1 + of_file as u8;
    /// One page table at a time, others get the lock in between.
    const STEP: u64 = (FRAME_SIZE * ENTRIES_PER_TABLE) as u64;
    let inside = |start: u64| start != 0 && start.checked_add(bytes).is_some_and(|end| end <= 1 << 47);
    if bytes == 0 || (at | memory | phys | bytes) & 4095 != 0 || at.abs_diff(memory) < bytes || !inside(at) || !inside(memory) {
        return false;
    }
    let mut done = 0;
    while done < bytes && exchange_step(at + done, memory + done, phys + done, STEP.min(bytes - done), owners, work) {
        done += STEP.min(bytes - done);
    }
    let all = done == bytes;
    while !all && done != 0 {
        done -= STEP;
        // Fails only if the program changes its mappings at the same time.
        // Then the window is not found where it was, see `take_window`.
        exchange_step(at + done, memory + done, phys + done, STEP, owners, work);
    }
    all
}

fn exchange_step(a: u64, b: u64, phys: u64, bytes: u64, owners: u8, work: Work) -> bool {
    {
        // No fork and no other change of the layout. Other threads go on.
        let Some(_change) = LayoutChange::begin() else { return false };
        if let Some(done) = exchange_some(a, b, phys, bytes, owners, work) {
            return done;
        }
    }
    // One writes there all the time. Now page faults of other threads wait.
    let _gate = ForkGate::close(PhysAddr::new(current_cr3() & ADDR_MASK));
    (0..TRIES).find_map(|_| exchange_some(a, b, phys, bytes, owners, work)).unwrap_or(false)
}

fn entry(address: u64) -> Option<(u64, *mut u64)> {
    match user_walk(VirtAddr::new(address)) {
        Some((pte, 12, (_, Some(slot)))) => Some((pte, slot)),
        _ => None,
    }
}

/// Under PAGE_TABLE_LOCK: the pages here that still move are ordinary again.
fn settle(start: u64, bytes: u64) {
    for offset in (0..bytes).step_by(FRAME_SIZE) {
        if let Some((pte, slot)) = entry(start + offset) {
            if pte & (PAGE_PRESENT | PTE_MOVING) == PAGE_PRESENT | PTE_MOVING {
                // SAFETY: a live table of this address space, stable under the lock.
                unsafe { slot.write_volatile(pte & !(PTE_MOVING | PTE_MOVED) | PAGE_WRITABLE) };
            }
        }
    }
}

/// A write to a page that moves. False if this is not such a page. Otherwise
/// the instruction runs again. Under PAGE_TABLE_LOCK, which this gives back.
///
/// While the old frame may still be read, the writer waits. With interrupts
/// off it may hold a lock for which one of the other processors waits. So it
/// goes on after a while, and a thread that reads through an old translation
/// may then see this write later than one that follows it. That lasts until
/// the processor has answered.
pub(super) fn write_to_moving(virt: VirtAddr, mut pte: u64, mut saved: u64, may_wait: bool) -> bool {
    const ROUNDS: usize = 10_000;
    let moves = |pte: u64| pte & (PAGE_PRESENT | PAGE_USER | PTE_MOVING) == PAGE_PRESENT | PAGE_USER | PTE_MOVING;
    if !moves(pte) {
        return false;
    }
    for round in 0.. {
        if !moves(pte) {
            break;
        }
        if pte & PTE_MOVED == 0 || (round == ROUNDS && !may_wait) {
            // Usually the frame that everybody knows. The move starts again.
            write_leaf_pte(virt, pte & !(PTE_MOVING | PTE_MOVED) | PAGE_WRITABLE);
            break;
        }
        unlock_page_table_mutation(saved);
        // The other processor may wait for this one to forget its translations.
        crate::arch::x86::smp::poll_tlb_shootdown();
        core::hint::spin_loop();
        if may_wait {
            return true;
        }
        saved = lock_page_table_mutation();
        pte = read_pte(virt);
    }
    unlock_page_table_mutation(saved);
    true
}

/// Under PAGE_TABLE_LOCK, for a fork: whether this page table has pages that
/// nobody may write to yet. The fork then looks again.
///
/// # Safety
/// `table` is a live page table.
pub(super) unsafe fn has_moved(table: *const u64) -> bool {
    MOVED.load(Ordering::SeqCst) != 0
        && (0..ENTRIES_PER_TABLE).any(|i| table.add(i).read_volatile() & (PAGE_PRESENT | PTE_MOVED) == PAGE_PRESENT | PTE_MOVED)
}

/// None if somebody has written to the pages in between.
fn exchange_some(a: u64, b: u64, phys: u64, bytes: u64, owners: u8, work: Work) -> Option<bool> {
    const PRIVATE: u64 = PAGE_PRESENT | PAGE_USER | PAGE_WRITABLE;
    const OTHER: u64 = PAGE_HUGE | PTE_BORROWED | PTE_PRIVATE_DEVICE | PTE_COW | PTE_FILE_COW | PTE_COW_SETTLING
        | PTE_GUEST_RAM | PTE_USER_NONE | PTE_MOVING;
    let window = |pte: u64, offset: u64| {
        pte & (PRIVATE | PTE_PRIVATE_DEVICE | PTE_MOVING) == PRIVATE | PTE_PRIVATE_DEVICE && pte & ADDR_MASK == phys + offset
    };
    let private = |pte: u64| pte & (PRIVATE | OTHER) == PRIVATE;
    let alone = |pte: u64| pte & PTE_SHARED == 0 || cow_slot(pte & ADDR_MASK).is_none_or(|n| n.load(Ordering::Acquire) <= owners);
    let offsets = || (0..bytes).step_by(FRAME_SIZE);
    // Pages that belong to a child as well become the program's own.
    for page in offsets().flat_map(|offset| [a + offset, b + offset]) {
        if user_walk(VirtAddr::new(page)).is_some_and(|(pte, ..)| pte & PTE_COW != 0) {
            handle_cow_fault(page, true);
        }
    }
    let saved = lock_page_table_mutation();
    for start in [a, b] {
        blocks::split(VirtAddr::new(start));
        blocks::split(VirtAddr::new(start + bytes - 1));
    }
    let fits = |to_window: bool| offsets().all(|offset| {
        let (Some((x, _)), Some((y, _))) = (entry(a + offset), entry(b + offset)) else { return false };
        if to_window { window(x, offset) && private(y) && alone(y) } else { private(x) && window(y, offset) }
    });
    let valid = fits(true) || fits(false);
    if valid {
        for offset in offsets() {
            if let Some((y, slot)) = entry(b + offset) {
                // SAFETY: a live table of this address space, stable under the lock.
                unsafe { slot.write_volatile(y & !PAGE_WRITABLE | PTE_MOVING) };
            }
        }
    }
    unlock_page_table_mutation(saved);
    if !valid {
        return Some(false);
    }
    flush_user_translations();
    // Nobody can write to the source from here on without a trace.
    let copied = work(Stage::Copy(a, b, bytes));

    // Until the end nobody takes this processor away, as others may wait.
    let interrupts = crate::arch::hal::save_and_disable_interrupts();
    let saved = lock_page_table_mutation();
    let still = offsets().all(|offset| {
        let (Some((x, _)), Some((y, _))) = (entry(a + offset), entry(b + offset)) else { return false };
        y & (PAGE_PRESENT | PAGE_WRITABLE | PTE_MOVING) == PAGE_PRESENT | PTE_MOVING && (window(x, offset) || private(x))
            // A fork may have given a shared page to a child.
            && (y & PTE_PRIVATE_DEVICE != 0 || alone(y))
    });
    if !copied || !still {
        settle(b, bytes);
        unlock_page_table_mutation(saved);
        crate::arch::hal::restore_interrupt_state(interrupts);
        return if copied { None } else { Some(false) };
    }
    MOVED.fetch_add(1, Ordering::SeqCst);
    for offset in offsets() {
        if let (Some((x, to_x)), Some((y, to_y))) = (entry(a + offset), entry(b + offset)) {
            // SAFETY: live tables of this address space, checked above under the same lock.
            unsafe {
                to_x.write_volatile(y & !PTE_MOVING | PAGE_WRITABLE);
                to_y.write_volatile(x & !PAGE_WRITABLE | PTE_MOVING | PTE_MOVED);
            }
        }
    }
    unlock_page_table_mutation(saved);
    work(Stage::Moved(b));
    flush_user_translations();
    let saved = lock_page_table_mutation();
    settle(b, bytes);
    MOVED.fetch_sub(1, Ordering::SeqCst);
    unlock_page_table_mutation(saved);
    crate::arch::hal::restore_interrupt_state(interrupts);
    Some(true)
}

/// One page table of a fork, into a child that ends at once.
#[cfg(feature = "kunit")]
fn forked_table(parent: PhysAddr, at: u64) -> Option<u64> {
    let child = create_user_page_directory_no_low_identity()?;
    let next = crate::ipc::shared_memory::ForkMappings::inherit(parent, child).and_then(|mut shm| {
        let saved = lock_page_table_mutation();
        let next = fork_page_table(parent, child, at & !((1 << 21) - 1), true, &mut shm, &[]);
        unlock_page_table_mutation(saved);
        next
    });
    destroy_user_page_directory(child);
    next
}

#[cfg(feature = "kunit")]
pub(crate) fn test_exchange(ctx: &mut crate::kunit::TestContext) {
    // One page more than a step, so a failure at the end has to undo a step.
    const PAGES: u64 = 513;
    const PAGE: u64 = FRAME_SIZE as u64;
    const BYTES: u64 = PAGES * PAGE;
    const WINDOW: u64 = 0x1000_0000;
    const MEMORY: u64 = 0x2000_3000;
    // Only entries are compared, nobody touches this address.
    const PHYS: u64 = 0xf_0000_0000;
    let before = physical::free_frame_count();
    let Some(pd) = create_user_page_directory_no_low_identity() else {
        ctx.expect_true(false, "page tables allocated");
        return;
    };
    let mut frames = physical::UserFrames::new(PAGES);
    let mapped = (0..PAGES).all(|i| {
        let window = foreign::attached(pd, || {
            map_private_device_page(VirtAddr::new(WINDOW + i * PAGE), PhysAddr::new(PHYS + i * PAGE))
        });
        window && frames.take().is_some_and(|f| map_page_in_pd(pd, VirtAddr::new(MEMORY + i * PAGE), f, PAGE_USER | PAGE_WRITABLE))
    });
    ctx.expect_true(mapped, "window and memory mapped");
    let list = |from: u64| -> Vec<u64> { foreign::attached(pd, || (0..PAGES).map(|i| read_pte(VirtAddr::new(from + i * PAGE))).collect()) };
    // Without the contents: there is no window at PHYS.
    let exchange = |at, memory, phys, bytes, of_file| foreign::attached(pd, || exchange_with(at, memory, phys, bytes, of_file, &mut |_| true));
    let (window, memory) = (list(WINDOW), list(MEMORY));
    let untouched = || list(WINDOW) == window && list(MEMORY) == memory;

    ctx.expect_true(exchange(WINDOW, MEMORY, PHYS, BYTES, false), "pages change places");
    ctx.expect_true(list(WINDOW) == memory && list(MEMORY) == window, "entries moved with their kind");
    ctx.expect_true(exchange(WINDOW, MEMORY, PHYS, BYTES, false) && untouched(), "and back");

    ctx.expect_true(!exchange(WINDOW, MEMORY, PHYS + PAGE, BYTES, false), "another part of the window refused");
    ctx.expect_true(!exchange(WINDOW + 1, MEMORY, PHYS, BYTES, false), "crooked address refused");
    ctx.expect_true(!exchange(WINDOW, MEMORY, PHYS, 0, false), "no length refused");
    ctx.expect_true(!exchange(WINDOW, WINDOW + PAGE, PHYS, BYTES, false), "overlap refused");
    ctx.expect_true(!exchange(WINDOW, 1 << 47, PHYS, BYTES, false), "kernel address refused");
    ctx.expect_true(!exchange(WINDOW, MEMORY, PHYS, BYTES + PAGE, false) && untouched(), "a missing page undoes the rest");

    // The last page, so that a whole step has to be undone each time.
    let last = VirtAddr::new(MEMORY + (PAGES - 1) * PAGE);
    let set = |pte: u64| foreign::attached(pd, || {
        let saved = lock_page_table_mutation();
        if let Some((_, 12, (_, Some(slot)))) = user_walk(last) {
            // SAFETY: a live table of this address space, stable under the lock.
            unsafe { slot.write_volatile(pte) };
        }
        unlock_page_table_mutation(saved);
    });
    let own = memory[PAGES as usize - 1];
    for (other, what) in [(own & !PAGE_WRITABLE, "read-only page refused"), (own & !PAGE_WRITABLE | PTE_COW, "copy-on-write page refused"),
                          (own | PTE_BORROWED, "borrowed page refused"), (own & !PAGE_USER | PTE_USER_NONE, "page without rights refused")] {
        set(other);
        ctx.expect_true(!exchange(WINDOW, MEMORY, PHYS, BYTES, false), what);
        set(own);
        ctx.expect_true(untouched(), "nothing changed");
    }
    // Another thread writes to the last page while its contents move, a few
    // times and then always. The thread of the kernel stands for it.
    let last_page = MEMORY + (PAGES - 1) * PAGE;
    let writes = |most: usize| {
        let (mut left, mut copies) = (most, 0);
        let done = foreign::attached(pd, || exchange_with(WINDOW, MEMORY, PHYS, BYTES, false, &mut |stage| {
            let Stage::Copy(_, from, bytes) = stage else { return true };
            copies += 1;
            if left > 0 && from + bytes > last_page {
                left -= 1;
                return handle_cow_fault(last_page + 8, true) && user_page_writable(last_page);
            }
            true
        }));
        (done, copies)
    };
    ctx.expect_true(writes(3) == (true, 5), "a write in between repeats the step");
    ctx.expect_true(list(WINDOW) == memory && list(MEMORY) == window, "and the pages have changed places");
    ctx.expect_true(writes(1) == (true, 3) && untouched(), "also on the way back");
    ctx.expect_true(!writes(usize::MAX).0 && untouched(), "endless writes end in a refusal");
    let failed = foreign::attached(pd, || exchange_with(WINDOW, MEMORY, PHYS, BYTES, false, &mut |stage| {
        matches!(stage, Stage::Copy(_, MEMORY, _) | Stage::Moved(_))
    }));
    ctx.expect_true(!failed && untouched(), "a failed copy changes nothing");
    // A write when the page has its new frame waits for the other processors.
    let mut waits = true;
    let done = foreign::attached(pd, || exchange_with(WINDOW, MEMORY, PHYS, BYTES, false, &mut |stage| {
        if let Stage::Moved(from) = stage {
            waits &= handle_cow_fault(from + 8, true) && read_pte(VirtAddr::new(from)) & (PAGE_WRITABLE | PTE_MOVED) == PTE_MOVED;
            // So does a fork.
            waits &= forked_table(pd, from) == Some(from & !((1 << 21) - 1));
        }
        true
    }));
    ctx.expect_true(done && waits, "no write before the old frame is forgotten");
    ctx.expect_true(exchange(WINDOW, MEMORY, PHYS, BYTES, false) && untouched(), "and back again");
    // Another thread changes the protection meanwhile, which has to stay.
    for (prot, wanted) in [(1, PAGE_USER), (0, PTE_USER_NONE)] {
        const RIGHTS: u64 = PAGE_USER | PAGE_WRITABLE | PTE_USER_NONE | PTE_MOVING | PTE_MOVED;
        let during = |copying: bool| foreign::attached(pd, || exchange_with(WINDOW, MEMORY, PHYS, BYTES, false, &mut |stage| {
            let now = match stage {
                Stage::Copy(_, from, bytes) => copying && from + bytes > last_page,
                Stage::Moved(from) => !copying && from == last_page,
            };
            if now {
                change_user_protection(last_page, last_page + PAGE, prot, false);
            }
            true
        }));
        let last_rights = || list(MEMORY)[PAGES as usize - 1] & RIGHTS;
        ctx.expect_true(!during(true) && last_rights() == wanted, "protected during the copy: refused, and still protected");
        set(own);
        ctx.expect_true(untouched(), "nothing else changed");
        // Pages of the card refuse it, so this is the way back.
        ctx.expect_true(exchange(WINDOW, MEMORY, PHYS, BYTES, false), "pages change places");
        ctx.expect_true(during(false) && last_rights() == wanted, "protected when the pages are back: still protected");
        set(own);
        ctx.expect_true(untouched(), "nothing else changed on the way back");
    }
    // As after a fork.
    ctx.expect_true(exchange(WINDOW, MEMORY, PHYS, BYTES, false), "pages change places again");
    let (found, _) = foreign::attached(pd, || take_window(WINDOW, PHYS, PAGE));
    ctx.expect_true(!found, "the window is not free while the program has it elsewhere");
    let cow = own & !PAGE_WRITABLE | PTE_COW;
    let put = |at: u64, pte: u64| foreign::attached(pd, || {
        let saved = lock_page_table_mutation();
        if let Some((_, 12, (_, Some(slot)))) = user_walk(VirtAddr::new(at)) {
            // SAFETY: a live table of this address space, stable under the lock.
            unsafe { slot.write_volatile(pte) };
        }
        unlock_page_table_mutation(saved);
    });
    if let Some(owners) = cow_slot(own & ADDR_MASK) {
        let old = owners.load(Ordering::Acquire);
        for at in [WINDOW, MEMORY] {
            // The other program has made its copy already.
            owners.store(1, Ordering::Release);
            put(at + (PAGES - 1) * PAGE, cow);
            ctx.expect_true(exchange(WINDOW, MEMORY, PHYS, BYTES, false), "a page of two programs changes places");
        }
        ctx.expect_true(exchange(WINDOW, MEMORY, PHYS, BYTES, false) && untouched(), "and is the program's own afterwards");
        owners.store(old, Ordering::Release);
    }
    if let Some(owners) = cow_slot(own & ADDR_MASK) {
        let old = owners.load(Ordering::Acquire);
        set(own | PTE_SHARED);
        for (count, of_file, right) in [(1, false, true), (2, false, false), (2, true, true), (3, true, false)] {
            owners.store(count, Ordering::Release);
            let done = exchange(WINDOW, MEMORY, PHYS, BYTES, of_file);
            ctx.expect_true(done == right, "shared page only without other owners");
            if done {
                ctx.expect_true(exchange(WINDOW, MEMORY, PHYS, BYTES, of_file), "shared page back");
            }
        }
        // A child gets the shared page while the contents move.
        owners.store(1, Ordering::Release);
        let mut child = None;
        let done = foreign::attached(pd, || exchange_with(WINDOW, MEMORY, PHYS, BYTES, false, &mut |stage| {
            if child.is_none() && matches!(stage, Stage::Copy(_, from, bytes) if from + bytes > last_page) {
                child = clone_user_page_directory_no_low_identity(pd);
            }
            true
        }));
        ctx.expect_true(!done && child.is_some(), "a page that a child shares meanwhile stays");
        ctx.expect_true(list(MEMORY)[PAGES as usize - 1] == own | PTE_SHARED, "and both can write to it");
        if let Some(child) = child {
            let of_child = foreign::entry(child, last_page);
            ctx.expect_true(of_child == own | PTE_SHARED && owners.load(Ordering::Acquire) == 2, "the child has the same page");
            destroy_user_page_directory(child);
        }
        owners.store(old, Ordering::Release);
        set(own);
        // The other pages belong to the parent alone again.
        let alone = foreign::attached(pd, || (0..PAGES).all(|i| handle_cow_fault(MEMORY + i * PAGE, true)));
        ctx.expect_true(alone, "pages of a child that has ended");
    }
    // Some pages are copies now, because of the fork.
    let memory = list(MEMORY);
    let ordinary = memory.iter().all(|m| m & (PAGE_WRITABLE | PTE_COW | PTE_MOVING | PTE_MOVED) == PAGE_WRITABLE);
    ctx.expect_true(ordinary && list(WINDOW) == window, "all pages are back in their places");
    // A fork while the contents move, as if it had not waited.
    let mut child = None;
    let done = foreign::attached(pd, || exchange_with(WINDOW, MEMORY, PHYS, BYTES, false, &mut |stage| {
        if child.is_none() && matches!(stage, Stage::Copy(..)) {
            child = clone_user_page_directory_no_low_identity(pd);
        }
        true
    }));
    ctx.expect_true(done && list(MEMORY) == window, "the exchange starts again after a fork");
    if let Some(child) = child {
        let of_child = || -> Vec<u64> { foreign::attached(child, || (0..PAGES).map(|i| read_pte(VirtAddr::new(MEMORY + i * PAGE))).collect()) };
        ctx.expect_true(of_child().iter().zip(&memory).all(|(c, m)| {
            c & ADDR_MASK == m & ADDR_MASK && c & (PTE_COW | PTE_COW_READONLY | PAGE_WRITABLE | PTE_MOVING | PTE_MOVED) == PTE_COW
        }), "the child has the pages as after any fork");
        ctx.expect_true(list(WINDOW).iter().zip(&memory).all(|(p, m)| p & ADDR_MASK != m & ADDR_MASK && p & PAGE_WRITABLE != 0), "the parent has its own");
        let written = foreign::attached(child, || (0..PAGES).all(|i| handle_cow_fault(MEMORY + i * PAGE, true)));
        ctx.expect_true(written && of_child().iter().zip(list(WINDOW)).all(|(c, p)| {
            c & PAGE_WRITABLE != 0 && c & ADDR_MASK != p & ADDR_MASK
        }), "both write to pages of their own");
        destroy_user_page_directory(child);
    } else {
        ctx.expect_true(false, "a child during the copy");
    }
    ctx.expect_true(exchange(WINDOW, MEMORY, PHYS, BYTES, false) && list(WINDOW) == window, "and the parent gets its pages back");
    // The program may end while the card has its pages.
    ctx.expect_true(exchange(WINDOW, MEMORY, PHYS, BYTES, false), "pages change places at the end");
    destroy_user_page_directory(pd);
    ctx.expect_true(physical::free_frame_count() == before, "every page released, none of the window");
}
