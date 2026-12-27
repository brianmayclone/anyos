//! KUnit tests of private copies, on the real page tables of both processors.

use super::*;

/// A clock for comparisons, in steps of the processor.
fn clock() -> u64 {
    #[cfg(target_arch = "x86_64")]
    return crate::arch::x86::pit::rdtsc();
    #[cfg(target_arch = "aarch64")]
    crate::arch::arm64::generic_timer::read_counter()
}

/// The entry as the processor reads it.
fn raw(entry: u64) -> u64 {
    #[cfg(target_arch = "x86_64")]
    return entry;
    #[cfg(target_arch = "aarch64")]
    crate::arch::arm64::pte::encode(entry).unwrap_or(0)
}

fn zero_page(virt: VirtAddr, flags: u64) -> Option<bool> {
    demand_page(virt, flags, None)
}

/// kunit: CoW refcount lifecycle — fork-inc (0→2, n→n+1, saturation refusal)
/// and release (exclusive-ownership signal only at the last reference). These
/// invariants are what keep a fork-shared frame from being freed or claimed
/// while another process still maps it.
pub fn kunit_cow_refcount_roundtrip() -> bool {
    let Some(frame) = physical::alloc_frame_with(physical::FrameAllocPolicy::Any) else {
        return false;
    };
    let phys = frame.as_u64();
    let mut ok = true;

    // A frame that never entered CoW is exclusively owned.
    ok &= cow_refcount_release(phys);
    // First fork: count 0 → 2 (parent + child).
    ok &= cow_refcount_inc_for_fork(phys);
    ok &= cow_slot(phys).map(|s| s.load(Ordering::Relaxed)) == Some(2);
    // Second fork of the same frame: 2 → 3.
    ok &= cow_refcount_inc_for_fork(phys);
    // Releases: only the LAST one may signal "free/claim me".
    ok &= !cow_refcount_release(phys); // 3 → 2
    ok &= !cow_refcount_release(phys); // 2 → 1
    ok &= cow_refcount_release(phys); // 1 → 0: exclusive
    // Saturation: a frame at the cap must refuse further sharing (the fork
    // falls back to an eager copy instead of overflowing the counter).
    for _ in 0..COW_REFCOUNT_MAX {
        let _ = cow_refcount_inc_for_fork(phys);
    }
    ok &= !cow_refcount_inc_for_fork(phys);
    if let Some(slot) = cow_slot(phys) {
        slot.store(0, Ordering::Relaxed);
    }
    physical::free_frame(frame);
    ok
}

/// Exercise the real page tables, ownership counts and fault resolver. Keep
/// these address spaces off the scheduler so no resident task is modified.
pub fn kunit_cow_fork_and_fault() -> bool {
    const DATA: u64 = 0x0600_0000; // native DLL .data range
    const TEXT: u64 = 0x1000_0000;
    const ANON: u64 = TEXT + FRAME_SIZE as u64;
    const SHARED: u64 = TEXT + 0x100000;
    const PRIVATE_PAGES: u64 = 64;

    struct TestPd(PhysAddr);
    impl Drop for TestPd {
        fn drop(&mut self) {
            destroy_user_page_directory(self.0);
        }
    }
    impl TestPd {
        fn map(&self, addr: u64, flags: u64) -> Option<PhysAddr> {
            let frame = physical::alloc_frame_with(physical::FrameAllocPolicy::Any)?;
            if !zero_frame(frame) || !map_page_in_pd(self.0, VirtAddr::new(addr), frame, flags) {
                physical::free_frame(frame);
                return None;
            }
            Some(frame)
        }
        fn with_tables<T>(&self, check: impl FnOnce() -> T) -> T {
            let saved = crate::arch::hal::save_and_disable_interrupts();
            let old = current_cr3();
            crate::arch::hal::switch_page_table(self.0.as_u64());
            let result = check();
            crate::arch::hal::switch_page_table(old);
            crate::arch::hal::restore_interrupt_state(saved);
            result
        }
    }

    fn check() -> Option<bool> {
        // A missing table and a supervisor-only ancestor both require
        // the general mapper. Promotion must not change the first leaf.
        let empty = TestPd(create_user_page_directory_no_low_identity()?);
        let promoted = empty.with_tables(|| {
            let first = VirtAddr::new(DATA);
            let second = VirtAddr::new(DATA + FRAME_SIZE as u64);
            if zero_page(first, PAGE_WRITABLE) != Some(true) {
                return false;
            }
            let created = zero_page(second, PAGE_USER | PAGE_WRITABLE);
            let (_, entries) = fault_walk(second.as_u64());
            let original = take_page(first);
            release_user_frame(original);
            release_user_frame(take_page(second));
            created == Some(true) && original & (PAGE_PRESENT | PAGE_USER) == PAGE_PRESENT
                && entries.iter().all(|e| e & PAGE_USER != 0)
        });
        drop(empty);
        if !promoted {
            return Some(false);
        }
        let parent = TestPd(create_user_page_directory()?);
        let data = parent.map(DATA, PAGE_USER | PAGE_WRITABLE | page_nx_flag())?;
        // A newly installed PT must have no present entries except the
        // requested mapping. Check the physical walk independently of
        // the recursive TLB aliases used to build the hierarchy.
        let fresh = parent.with_tables(|| {
            let (cr3, [top, pdpt, pd, leaf]) = fault_walk(DATA);
            let required = PAGE_PRESENT | PAGE_USER | PAGE_WRITABLE;
            if cr3 & ADDR_MASK != parent.0.as_u64()
                || [top, pdpt, pd].iter().any(|e| e & (required | PAGE_HUGE) != required)
                || leaf & (ADDR_MASK | required) != data.as_u64() | required
            {
                return false;
            }
            let Some(pt) = physmap::phys_to_virt(PhysAddr::new(pd & ADDR_MASK)) else {
                return false;
            };
            if !(1..ENTRIES_PER_TABLE)
                .all(|i| unsafe { pt.cast::<u64>().add(i).read_volatile() == 0 })
            {
                return false;
            }
            // Time first touches in an existing PT, excluding teardown. Keep
            // this diagnostic relative: TSC frequency and VM load vary.
            let free = physical::free_frame_count();
            let mut timings = [0u64; 11];
            for sample in &mut timings {
                let start = clock();
                for i in 1..=128 {
                    let page = VirtAddr::new(DATA + i * FRAME_SIZE as u64);
                    if zero_page(page, PAGE_USER | PAGE_WRITABLE) != Some(true) {
                        return false;
                    }
                }
                *sample = clock().wrapping_sub(start) / 128;
                for i in 1..=128 {
                    let page = VirtAddr::new(DATA + i * FRAME_SIZE as u64);
                    let entry = take_page(page);
                    let valid = entry & required == required
                        && physmap::phys_to_virt(PhysAddr::new(entry & ADDR_MASK)).is_some_and(|ptr| unsafe {
                            let last = ptr.add(FRAME_SIZE - 1);
                            let clean = ptr.read_volatile() == 0 && last.read_volatile() == 0;
                            ptr.write_volatile(0xa5);
                            last.write_volatile(0x5a);
                            clean
                        });
                    release_user_frame(entry);
                    if !valid {
                        return false;
                    }
                }
                if physical::free_frame_count() != free {
                    return false;
                }
            }
            timings.sort_unstable();
            crate::serial_println!("[kunit] demand-zero 4KiB median clock ticks/page={}", timings[5]);
            let page = VirtAddr::new(DATA + FRAME_SIZE as u64);
            if zero_page(page, PAGE_USER | PAGE_WRITABLE) != Some(true) {
                return false;
            }
            let installed = read_pte(page);
            let mut ok = zero_page(page, PAGE_USER | PAGE_WRITABLE) == Some(false)
                && read_pte(page) == installed;
            set_guard_page(page);
            ok &= zero_page(page, PAGE_WRITABLE).is_none();
            restore_guard_page(page);
            let removed = take_page(page);
            release_user_frame(removed);
            // An unpublished address space allows a synthetic reserved slot.
            // A demand fault must leave even a non-guard marker untouched.
            let marker = unsafe { pt.cast::<u64>().add(page.pt_index()) };
            unsafe { marker.write_volatile(raw(PTE_USER_NONE)) };
            ok &= zero_page(page, PAGE_USER).is_none() && read_pte(page) == PTE_USER_NONE;
            unsafe { marker.write_volatile(0) };
            ok && removed == installed
        });
        if !fresh {
            return Some(false);
        }
        let text = parent.map(TEXT, PAGE_USER)?;
        let anon = parent.map(ANON, PAGE_USER | PAGE_WRITABLE | page_nx_flag())?;
        for i in 1..PRIVATE_PAGES {
            parent.map(ANON + i * FRAME_SIZE as u64, PAGE_USER | PAGE_WRITABLE)?;
        }
        let shared_frame = parent.map(SHARED, PAGE_USER | PAGE_WRITABLE | PTE_SHARED)?;
        let shared_ptr = physmap::phys_to_virt(shared_frame)?;
        let refs = cow_slot(shared_frame.as_u64())?;
        if !parent.with_tables(|| {
            let alias = VirtAddr::new(DATA + FRAME_SIZE as u64);
            for access in [0, PAGE_WRITABLE] {
                let flags = PAGE_USER | access;
                let expected = shared_frame.as_u64() | PAGE_PRESENT | PTE_SHARED | flags
                    | if access == 0 { PTE_SHARED_READONLY } else { 0 };
                if demand_page(alias, flags, Some(shared_frame)) != Some(true)
                    || demand_page(alias, flags, Some(shared_frame)) != Some(false)
                    || refs.load(Ordering::Acquire) != 2 || read_pte(alias) != expected
                {
                    return false;
                }
                release_user_frame(take_page(alias));
                if refs.load(Ordering::Acquire) != 1 {
                    return false;
                }
            }
            true
        }) {
            return Some(false);
        }
        let data_ptr = physmap::phys_to_virt(data)?;
        unsafe { data_ptr.write_volatile(0xa5) };
        let before = physical::free_frame_count();
        let child = TestPd(clone_user_page_directory(parent.0)?);
        let sibling = TestPd(clone_user_page_directory(parent.0)?);
        let shared = physical::free_frame_count();
        let count = cow_slot(data.as_u64())?;
        let ro_count = cow_slot(text.as_u64())?;
        let shared_count = cow_slot(shared_frame.as_u64())?;
        // Each child needs one PML4, one PDPT, one PD and two leaf tables.
        // No physical data or text pages should have been copied.
        let mut ok = before == shared + 10;
        ok &= count.load(Ordering::Acquire) == 3 && ro_count.load(Ordering::Acquire) == 3;
        ok &= shared_count.load(Ordering::Acquire) == 3;
        ok &= child.with_tables(|| {
            let pte = read_pte(VirtAddr::new(SHARED));
            if pte & (ADDR_MASK | PTE_SHARED | PTE_COW | PAGE_WRITABLE)
                != shared_frame.as_u64() | PTE_SHARED | PAGE_WRITABLE
            {
                return false;
            }
            unsafe { (SHARED as *mut u8).write_volatile(0x42) };
            true
        });
        ok &= unsafe { shared_ptr.read_volatile() } == 0x42;
        ok &= parent.with_tables(|| !try_reclaim_exclusive_cow(VirtAddr::new(ANON)));
        ok &= child.with_tables(|| {
            let before = read_pte(VirtAddr::new(DATA));
            if before & ADDR_MASK != data.as_u64()
                || before & (PTE_COW | PAGE_WRITABLE) != PTE_COW
                || handle_cow_fault(TEXT, false)
                || !handle_cow_fault(DATA, false)
            {
                return false;
            }
            let after = read_pte(VirtAddr::new(DATA));
            if after & ADDR_MASK == data.as_u64()
                || after & (PTE_COW | PAGE_WRITABLE) != PAGE_WRITABLE
                || after & PAGE_NX != before & PAGE_NX
                || unsafe { (DATA as *const u8).read_volatile() } != 0xa5
            {
                return false;
            }
            unsafe { (DATA as *mut u8).write_volatile(0x5a) };
            // Simulate a sibling's stale, read-only TLB entry.
            handle_cow_fault(DATA, false)
                && read_pte(VirtAddr::new(DATA)) & ADDR_MASK == after & ADDR_MASK
        });
        ok &= count.load(Ordering::Acquire) == 2 && unsafe { data_ptr.read_volatile() } == 0xa5;
        let written = physical::free_frame_count();
        ok &= shared == written + 1;
        crate::serial_println!(
            "  CoW: 2 forks of {} resident pages used {} frames, first write used {}",
            PRIVATE_PAGES + 2,
            before.saturating_sub(shared),
            shared.saturating_sub(written)
        );
        drop(child);
        drop(sibling);
        ok &= physical::free_frame_count() == before;
        ok &= count.load(Ordering::Acquire) == 1 && ro_count.load(Ordering::Acquire) == 1;
        ok &= parent.with_tables(|| {
            handle_cow_fault(DATA, false)
                && read_pte(VirtAddr::new(DATA)) & ADDR_MASK == data.as_u64()
                && !handle_cow_fault(TEXT, false)
                && !try_reclaim_exclusive_cow(VirtAddr::new(TEXT))
                && try_reclaim_exclusive_cow(VirtAddr::new(ANON))
                && read_pte(VirtAddr::new(ANON)) & (ADDR_MASK | PTE_COW | PAGE_WRITABLE | PAGE_NX)
                    == anon.as_u64() | PAGE_WRITABLE | page_nx_flag()
        });
        ok &= physical::free_frame_count() == before;
        ok &= cow_slot(anon.as_u64())?.load(Ordering::Acquire) == 0;
        ok &= count.load(Ordering::Acquire) == 0;
        ok &= shared_count.load(Ordering::Acquire) == 1;
        drop(parent);
        Some(ok && ro_count.load(Ordering::Acquire) == 0 && shared_count.load(Ordering::Acquire) == 0)
    }
    check() == Some(true)
}
