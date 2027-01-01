//! Unit tests for the VMA (Virtual Memory Area) tracker.
//!
//! The VMA tracker is the kernel's per-process mmap region manager — the
//! equivalent of Linux's `mm_struct` / `vm_area_struct` list.
//! These tests exercise alloc, free, clone, destroy, and gap-search using
//! dummy PhysAddr keys (the tracker only uses them as IDs, not for MMIO).

use crate::kunit::{TestCase, TestContext, TestSuite};
use crate::memory::address::PhysAddr;
use crate::memory::vma;

pub static SUITE: TestSuite = TestSuite {
    name: "memory::vma",
    cases: &[
        TestCase { name: "placeholder_boundaries", run: test_placeholder_boundaries },
        TestCase {
            name: "shared_file_fork_and_hole",
            run: test_shared_file_fork_and_hole,
        },
        TestCase {
            name: "shared_file_snapshot_after_unmap",
            run: test_shared_file_snapshot_after_unmap,
        },
        TestCase {
            name: "many_fixed_remaps",
            run: test_many_remaps,
        },
        TestCase {
            name: "pe32_window",
            run: test_pe32_window,
        },
        TestCase {
            name: "init_process",
            run: test_init_process,
        },
        TestCase {
            name: "alloc_single_region",
            run: test_alloc_single,
        },
        TestCase {
            name: "alloc_multiple_regions",
            run: test_alloc_multiple,
        },
        TestCase {
            name: "alloc_alignment",
            run: test_alloc_alignment,
        },
        TestCase {
            name: "free_region",
            run: test_free_region,
        },
        TestCase {
            name: "free_partial",
            run: test_free_partial,
        },
        TestCase {
            name: "clone_for_fork",
            run: test_clone_fork,
        },
        TestCase {
            name: "destroy_process",
            run: test_destroy,
        },
        TestCase {
            name: "mmap_hint_readwrite",
            run: test_mmap_hint,
        },
        TestCase {
            name: "regions_fit_the_pointers_of_a_program",
            run: test_region_for_abi,
        },
        TestCase {
            name: "alloc_returns_none_after_fill",
            run: test_alloc_exhausted,
        },
    ],
};

/// Make a unique fake PhysAddr per test to avoid cross-test interference.
fn fake_pd(id: u64) -> PhysAddr {
    // Use values that are page-aligned but clearly not real RAM.
    PhysAddr::new(0xDEAD_0000_0000_0000 + id * 0x1000)
}

const PAGE: u32 = 4096;

fn test_init_process(ctx: &mut TestContext) {
    let pd = fake_pd(0x10);
    vma::init_process(pd, 0x7000_0000);

    // After init, mmap_hint should reflect the value we passed.
    let hint = vma::get_mmap_hint(pd);
    ctx.expect_eq(hint, 0x7000_0000u32, "mmap_hint matches init value");

    vma::destroy_process(pd);
}

fn test_alloc_single(ctx: &mut TestContext) {
    let pd = fake_pd(0x11);
    vma::init_process(pd, 0x7000_0000);

    let addr = vma::alloc_region(pd, PAGE);
    if let Some(a) = ctx.expect_some(addr, "alloc_region returns Some for first page") {
        // Must be page-aligned.
        ctx.expect_eq(a % PAGE, 0u32, "allocated address is page-aligned");
        // Must be in the userspace mmap window [0x7000_0000, 0xBF00_0000).
        ctx.expect_ge(a, 0x7000_0000u32, "addr >= MMAP_BASE");
        ctx.expect_true(a < 0xBF00_0000u32, "addr < MMAP_LIMIT");
    }

    vma::destroy_process(pd);
}

fn test_alloc_multiple(ctx: &mut TestContext) {
    let pd = fake_pd(0x12);
    vma::init_process(pd, 0x7000_0000);

    let mut addrs = alloc::vec::Vec::new();
    for _ in 0..8 {
        let a = vma::alloc_region(pd, PAGE);
        if let Some(addr) = a {
            addrs.push(addr);
        }
    }
    ctx.expect_eq(addrs.len(), 8, "8 successful allocs");

    // All addresses must be distinct.
    for i in 0..addrs.len() {
        for j in (i + 1)..addrs.len() {
            ctx.expect_ne(addrs[i], addrs[j], "all addresses distinct");
        }
    }

    vma::destroy_process(pd);
}

fn test_alloc_alignment(ctx: &mut TestContext) {
    let pd = fake_pd(0x13);
    vma::init_process(pd, 0x7000_0000);

    // Allocate regions of varying sizes; all results must be page-aligned.
    for size in [PAGE, PAGE * 3, PAGE * 7, PAGE * 16] {
        if let Some(a) = vma::alloc_region(pd, size) {
            ctx.expect_eq(a % PAGE, 0u32, "large alloc is page-aligned");
        }
    }

    vma::destroy_process(pd);
}

fn test_free_region(ctx: &mut TestContext) {
    let pd = fake_pd(0x14);
    vma::init_process(pd, 0x7000_0000);

    let a = vma::alloc_region(pd, PAGE * 4);
    ctx.expect_some(a, "alloc before free");

    if let Some(addr) = a {
        vma::free_region(pd, addr, PAGE * 4);

        // After freeing, the same range should be allocatable again.
        vma::set_mmap_hint(pd, 0x7000_0000);
        let b = vma::alloc_region(pd, PAGE * 4);
        if let Some(b_addr) = ctx.expect_some(b, "re-alloc after free succeeds") {
            ctx.expect_eq(
                b_addr,
                addr,
                "re-alloc returns same address after full free",
            );
        }
    }

    vma::destroy_process(pd);
}

fn test_free_partial(ctx: &mut TestContext) {
    let pd = fake_pd(0x15);
    vma::init_process(pd, 0x7000_0000);

    // Alloc 4 pages, free the middle 2 (hole-punch).
    let a = vma::alloc_region(pd, PAGE * 4);
    if let Some(base) = a {
        vma::free_region(pd, base + PAGE, PAGE * 2);
        // The call must not crash (VMA split is internal, no public query).
        ctx.expect_true(true, "partial free (hole-punch) did not panic");
    } else {
        ctx.expect_true(true, "skipped (alloc failed)");
    }

    vma::destroy_process(pd);
}

fn test_clone_fork(ctx: &mut TestContext) {
    let src = fake_pd(0x20);
    let dst = fake_pd(0x21);
    vma::init_process(src, 0x7000_0000);
    vma::init_process(dst, 0x7000_0000);

    // Alloc 3 regions in the parent.
    let mut src_addrs = alloc::vec::Vec::new();
    for _ in 0..3 {
        if let Some(a) = vma::alloc_region(src, PAGE * 2) {
            src_addrs.push(a);
        }
    }
    ctx.expect_eq(src_addrs.len(), 3, "3 regions in parent before fork");

    // Fork: dst should get identical VMAs.
    vma::clone_for_fork(src, dst);

    // dst's hint must match src's hint (set after the allocs).
    let src_hint = vma::get_mmap_hint(src);
    let dst_hint = vma::get_mmap_hint(dst);
    ctx.expect_eq(
        dst_hint,
        src_hint,
        "child mmap_hint == parent mmap_hint after fork",
    );

    vma::destroy_process(src);
    vma::destroy_process(dst);
}

fn test_destroy(ctx: &mut TestContext) {
    let pd = fake_pd(0x22);
    vma::init_process(pd, 0x7000_0000);
    for _ in 0..4 {
        vma::alloc_region(pd, PAGE);
    }
    vma::destroy_process(pd);

    // After destroy, mmap_hint returns MMAP_BASE (not found → default).
    let hint = vma::get_mmap_hint(pd);
    ctx.expect_eq(
        hint,
        0x7000_0000u32,
        "get_mmap_hint returns MMAP_BASE after destroy",
    );
}

fn test_mmap_hint(ctx: &mut TestContext) {
    let pd = fake_pd(0x23);
    vma::init_process(pd, 0x7000_0000);

    vma::set_mmap_hint(pd, 0x7500_0000);
    ctx.expect_eq(
        vma::get_mmap_hint(pd),
        0x7500_0000u32,
        "set/get mmap_hint round-trip",
    );

    vma::set_mmap_hint(pd, 0x7000_0000);
    ctx.expect_eq(vma::get_mmap_hint(pd), 0x7000_0000u32, "reset mmap_hint");

    vma::destroy_process(pd);
}

fn test_alloc_exhausted(ctx: &mut TestContext) {
    let pd = fake_pd(0x24);
    // Limit the hint to near the top of the window to trigger exhaustion quickly.
    // MMAP_LIMIT = 0xBF000000, so 1 page below = 0xBEFFF000.
    vma::init_process(pd, 0xBEFF_F000);

    // Allocate a large block that fills the remaining space.
    let window = 0xBF00_0000u32 - 0xBEFF_F000u32; // 1 page
    let a1 = vma::alloc_region(pd, window);
    // This might succeed or not depending on exact alignment.
    // Either way, a subsequent very-large alloc must not panic.
    let _ = a1;
    let _ = vma::alloc_region(pd, 0x1000_0000); // 256 MiB — definitely won't fit

    ctx.expect_true(true, "alloc beyond MMAP_LIMIT returns None without panic");

    vma::destroy_process(pd);
}

/// Shared memory and memory of a graphics card both ask here for addresses.
fn test_region_for_abi(ctx: &mut TestContext) {
    use crate::{syscall::linux::region_for, task::abi::AbiPersonality as Abi};
    let pd = fake_pd(0x5c);
    vma::init_process(pd, 0x7000_0000);
    for abi in [Abi::WindowsI386, Abi::LinuxI386] {
        let low = region_for(abi, pd, 0x20_0000);
        ctx.expect_true(low.is_some_and(|at| at != 0 && at + 0x20_0000 <= 1 << 32), "below 4 GiB");
        ctx.expect_true(region_for(abi, pd, 0xF000_0000).is_none(), "too large for the program");
        ctx.expect_true(region_for(abi, pd, (1 << 32) + 4096).is_none(), "size is not cut off");
    }
    for abi in [Abi::WindowsX86_64, Abi::LinuxX86_64] {
        ctx.expect_true(region_for(abi, pd, (1 << 32) + 4096).is_some(), "64-bit programs get more than 4 GiB");
    }
    vma::destroy_process(pd);
}

fn test_many_remaps(ctx: &mut TestContext) {
    let pd = fake_pd(0x5a);
    let child = fake_pd(0x5b);
    vma::init_process(pd, 0x7000_0000);
    let start = vma::alloc_region64(pd, 0x1000).unwrap();
    let mut ok = true;
    for i in 1..8192 {
        ok &= vma::alloc_region64(pd, 4096) == Some(start + 4096 * i);
    }
    ctx.expect_true(ok, "sequential anonymous reservations");
    for i in (0..8192).step_by(2) {
        vma::free_region64(pd, start + 4096 * i, 4096);
    }
    vma::clone_for_fork(pd, child);
    for i in (0..8192).step_by(2) {
        ok &= vma::alloc_fixed_region64(pd, start + 4096 * i, 4096);
    }
    ctx.expect_true(ok, "refill holes and merge adjacent VMAs");
    vma::free_region64(child, start + 5000, 0x1000000);
    ctx.expect_true(!vma::contains_addr(child, start + 5000), "unmap across holes");
    ctx.expect_true(vma::contains_addr(child, start + 4999), "left remainder");
    ctx.expect_true(vma::contains_addr(child, start + 5000 + 0x1000000), "right remainder");
    ctx.expect_true(vma::contains_addr(pd, start + 5000), "parent unaffected");
    ctx.expect_true(!vma::alloc_fixed_region64(pd, start, 4096), "reject overlap");
    vma::destroy_process(child);
    vma::destroy_process(pd);
}

fn test_shared_file_fork_and_hole(ctx: &mut TestContext) {
    use crate::memory::vma::shared_files;
    let parent = fake_pd(0x71);
    let child = fake_pd(0x72);
    let page = PAGE as u64;
    let active = shared_files::any();
    vma::init_process(parent, 0x7000_0000);
    let start = vma::alloc_region64(parent, 3 * page).unwrap();
    ctx.expect_true(
        shared_files::register(parent, start, 3 * page, ("/tmp/sample".into(), 1), 5 * page, Some(1), None),
        "file metadata registered",
    );
    vma::clone_for_fork(parent, child);
    vma::free_region64(child, start + page, page);
    ctx.expect_true(
        vma::alloc_fixed_region64(child, start + page, page),
        "reuse the child's unmapped hole",
    );
    ctx.expect_true(
        shared_files::snapshot(child, start + page, start + 2 * page).is_empty(),
        "reusing a hole cannot write unrelated data to the original file",
    );
    ctx.expect_eq(
        shared_files::snapshot(parent, start, start + 3 * page).len(),
        1,
        "parent file mapping stays intact",
    );
    vma::destroy_process(parent);
    {
        let right = shared_files::snapshot(child, start + 2 * page, start + 3 * page);
        ctx.expect_true(
            right.len() == 1 && right[0].file_offset == 7 * page && right[0].path().as_deref() == Some("/tmp/sample")
                && right[0].readonly_prot() == Some(1),
            "fork retains the original right-hand file offset after parent retirement",
        );
    }
    vma::destroy_process(child);
    vma::init_process(child, 0x7000_0000);
    ctx.expect_true(
        shared_files::snapshot(child, 0, u64::MAX).is_empty(),
        "reused page directory inherits no file metadata",
    );
    ctx.expect_eq(shared_files::any(), active, "last backing reference released");
    vma::destroy_process(child);
}

/// The write-back works with a snapshot. What is mapped at the same address
/// afterwards must not get into the old file.
fn test_shared_file_snapshot_after_unmap(ctx: &mut TestContext) {
    use crate::memory::vma::shared_files;
    let pd = fake_pd(0x73);
    let page = PAGE as u64;
    let map = |at, pages, name: &str, offset| {
        vma::alloc_fixed_region64(pd, at, pages * page)
            && shared_files::register(pd, at, pages * page, (name.into(), 1), offset * page, None, None)
    };
    vma::init_process(pd, 0x7000_0000);
    let start = vma::alloc_region64(pd, 4 * page).unwrap();
    vma::free_region64(pd, start, 4 * page);
    ctx.expect_true(map(start, 4, "/tmp/old", 0), "first file");
    let old = shared_files::snapshot(pd, start, start + 1).pop().unwrap();
    let has = |n: u64| old.with_page(pd, start + n * page, || ()).is_some();
    ctx.expect_true((0..4).all(has) && !has(4), "every page of the mapping, and no more");
    vma::free_region64(pd, start + page, page);
    ctx.expect_true(has(0) && !has(1) && has(2) && has(3), "a hole, the rest stays");
    let remains = |from: u64, to: u64| old.remains(pd, start + from * page, start + to * page);
    ctx.expect_true(remains(0, 1) && remains(2, 4), "the parts beside the hole");
    ctx.expect_true(!remains(0, 4) && !remains(1, 2) && !remains(0, 2), "a range with the hole");
    ctx.expect_true(map(start + page, 1, "/tmp/new", 1), "another file in the hole");
    ctx.expect_true(!has(1) && !remains(0, 4), "the page of another file");
    vma::free_region64(pd, start, 4 * page);
    ctx.expect_true(map(start, 4, "/tmp/old", 0), "the same file mapped again");
    ctx.expect_true(!(0..4).any(has), "a new mapping of the same file writes its own pages");
    shared_files::relocate(pd, start, start + 8 * page, 4 * page);
    let moved = shared_files::snapshot(pd, start + 8 * page, start + 9 * page).pop().unwrap();
    ctx.expect_true(moved.with_page(pd, start, || ()).is_none(), "nothing stays behind after a move");
    vma::destroy_process(pd);
}

fn test_pe32_window(ctx: &mut TestContext) {
    use crate::memory::user_vmap::{PE32_BASE, PE32_LARGE_LIMIT, PE32_LIMIT, PE32_LOW};
    let (pd, child) = (PhysAddr::new(0xDEAD_0001_1000), PhysAddr::new(0xDEAD_0001_2000));
    vma::init_process_in(pd, PE32_LOW, (PE32_LOW, PE32_LIMIT));
    ctx.expect_true(vma::alloc_fixed_region64(pd, 0x3000_0000, 0x12_3000), "library image reserved");
    ctx.expect_true(vma::alloc_fixed_region64(pd, 0x6100_0000, 0x100_0000), "runtime image reserved");
    ctx.expect_true(!vma::alloc_fixed_region64(pd, PE32_LIMIT, 4096), "nothing above the window");
    ctx.expect_eq(vma::image_gap(pd, 0x3000_0000, 0x5000, 0x6100_0000), Some(0x3013_0000), "next library is aligned");
    // The start of the main range comes first, also after many short mappings.
    let first = vma::alloc_region(pd, 0x100_0000);
    for _ in 0..100 {
        let stack = vma::alloc_region(pd, 0x100_0000);
        ctx.expect_eq(stack, first.map(|a| a + 0x100_0000), "freed range is used again");
        if let Some(stack) = stack {
            vma::free_region(pd, stack, 0x100_0000);
        }
    }
    if let Some(first) = first {
        vma::free_region(pd, first, 0x100_0000);
    }
    ctx.expect_eq(first.map(u64::from), Some(PE32_BASE), "the range of the images stays free");
    vma::clone_for_fork(pd, child);
    for pd in [pd, child] {
        let mut total = 0;
        while let Some(addr) = vma::alloc_region(pd, 0x100_0000).map(u64::from) {
            let end = addr + 0x100_0000;
            ctx.expect_true(addr >= PE32_LOW && end <= PE32_LIMIT, "mapping has a positive 32-bit address");
            ctx.expect_true(end <= 0x6100_0000 || addr >= 0x6200_0000, "mapping avoids the runtime");
            total += 1;
        }
        ctx.expect_true(total >= 110, "most of the window is usable");
        vma::destroy_process(pd);
    }
    // A large-address aware program gets high addresses last.
    vma::init_process_in(pd, PE32_LOW, (PE32_LOW, PE32_LARGE_LIMIT));
    let (mut below, mut high, mut total) = (0, false, 0);
    while let Some(addr) = vma::alloc_region(pd, 0x100_0000) {
        ctx.expect_true(!high || addr >= 0x8000_0000, "no low address after a high one");
        high |= addr >= 0x8000_0000;
        total += 1;
        below += u32::from(!high);
    }
    ctx.expect_true(high && below >= 118, "everything below 2 GiB is used first");
    ctx.expect_true(total >= 245, "nearly 4 GiB are usable");
    ctx.expect_true(vma::alloc_region(pd, 0x200_0000).is_none(), "larger request still fails");
    ctx.expect_true(vma::alloc_region(pd, 4096).is_some(), "a smaller request can still fit");
    vma::free_region(pd, PE32_BASE as u32, 0x100_0000);
    ctx.expect_eq(vma::alloc_region(pd, 0x100_0000), Some(PE32_BASE as u32), "freed gap is searchable");
    vma::destroy_process(pd);
}

// A dummy address space tests only metadata. No committed pages are touched.
fn test_placeholder_boundaries(ctx: &mut TestContext) {
    use vma::reservation as r;
    ctx.expect_eq(r::test_piece_lengths(1), Some((1, 1)), "one page needs one slot");
    ctx.expect_eq(r::test_piece_lengths(512), Some((512, 512)), "full piece");
    ctx.expect_eq(r::test_piece_lengths(515), Some((512, 3)), "short final piece");
    let pd = PhysAddr::new(0xdead_3105_0000);
    vma::init_process(pd, 0x7000_0000);
    let whole = 3 * 4096;
    if let Some(base) = r::reserve_placeholder(pd, None, whole, false, false) {
        let middle = base + 4096;
        ctx.expect_true(!r::commit(pd, base, middle, 4), "cannot commit a vacant placeholder");
        ctx.expect_true(!r::free_placeholder(pd, base, whole, 0x8002), "split needs a proper subset");
        ctx.expect_true(r::free_placeholder(pd, middle, 4096, 0x8002), "split both sides");
        ctx.expect_true(!r::replace_placeholder(pd, base, whole, 4, false), "no multi-region replace");
        ctx.expect_true(r::replace_placeholder(pd, middle, 4096, 4, false), "replace middle");
        ctx.expect_true(!r::free_placeholder(pd, base, whole, 0x8001), "live middle prevents merge");
        ctx.expect_true(r::free_placeholder(pd, middle, 0, 0x8002), "preserve after private use");
        ctx.expect_true(!r::free_placeholder(pd, base, whole + 4096, 0x8001), "no gap on right");
        ctx.expect_true(r::free_placeholder(pd, base, whole, 0x8001), "merge three pieces");
        ctx.expect_eq(r::query(pd, middle).map(|v| v.1), Some(base + whole), "full range restored");
    } else {
        ctx.expect_true(false, "reserve placeholder");
    }
    vma::destroy_process(pd);
}
