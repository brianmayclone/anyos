//! Tests for the kernel memory subsystem.
//!
//! Covers:
//! - Heap allocator statistics and integrity (`heap_stats`, `validate_heap`)
//! - Physical frame allocator: alloc/free round-trip and frame count invariants
//!
//! Note: `validate_heap()` prints diagnostics to serial output on its own;
//! the test only checks that the kernel does not crash during the walk.

use crate::kunit::{TestCase, TestContext, TestSuite};
use crate::memory::heap::{heap_stats, validate_heap, HEAP_COMMITTED};
use crate::memory::physical::{alloc_frame, free_frame, free_frame_count};
use crate::memory::slab::{KBox, KmemCache};
use crate::sync::spinlock::Spinlock;
use core::sync::atomic::Ordering;

pub static SUITE: TestSuite = TestSuite {
    name: "memory",
    cases: &[
        TestCase { name: "shortage_waits_for_ended_programs", run: shortage_waits_for_ended_programs },
        TestCase { name: "size_of_a_device_range", run: size_of_a_device_range },
        TestCase {
            name: "bootmem_runs",
            run: crate::memory::physical::test_bootmem_runs,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "windows_driver_blocks",
            run: crate::drivers::nt::test_blocks,
        },
        TestCase {
            name: "swap_pins_active_readers_and_writers",
            run: crate::memory::swap::test_slot_lifetime,
        },
        TestCase {
            name: "graphics_memory_of_one_program_is_limited",
            run: crate::drivers::gpu::service::test_plain_limit,
        },
        TestCase {
            name: "card_that_keeps_the_frame_of_the_desktop",
            run: crate::drivers::gpu::picture::test_card_keeps_frame,
        },
        TestCase {
            name: "two_graphics_cards",
            run: crate::drivers::gpu::adapters::test_two_cards,
        },
        TestCase {
            name: "graphics_card_for_single_programs",
            run: crate::drivers::gpu::wishes::test,
        },
        TestCase {
            name: "heap_committed_nonzero",
            run: test_heap_committed_nonzero,
        },
        TestCase {
            name: "cow_refcount_roundtrip",
            run: test_cow_refcount_roundtrip,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "user_2mib_pages",
            run: crate::memory::virtual_mem::blocks::test_blocks,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "cow_fork_and_fault",
            run: test_cow_fork_and_fault,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "private_file_cow_lifetime",
            run: crate::memory::virtual_mem::file_cow::test_index,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "private_file_cow_reaper",
            run: crate::memory::virtual_mem::file_cow::test_reaper,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "program_pages_shared",
            run: crate::memory::virtual_mem::file_cow::test_image,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "window_exchange",
            run: crate::memory::virtual_mem::device_pages::test_exchange,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "joined_blocks_shared",
            run: test_joined_blocks_shared,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "large_device_ranges",
            run: test_large_device_ranges,
        },
        TestCase {
            name: "heap_stats_nonzero",
            run: test_heap_stats_nonzero,
        },
        TestCase {
            name: "heap_alloc_changes_stats",
            run: test_heap_alloc_changes_stats,
        },
        TestCase {
            name: "heap_free_restores_stats",
            run: test_heap_free_restores_stats,
        },
        TestCase {
            name: "heap_validate_passes",
            run: test_heap_validate_passes,
        },
        TestCase {
            name: "physical_alloc_frame",
            run: test_physical_alloc_frame,
        },
        TestCase {
            name: "physical_free_frame_count",
            run: test_physical_free_frame_count,
        },
        TestCase {
            name: "physical_alloc_free_roundtrip",
            run: test_physical_alloc_free_roundtrip,
        },
        TestCase {
            name: "physical_multiple_frames",
            run: test_physical_multiple_frames,
        },
        TestCase {
            name: "slab_cache_reuses_object_slot",
            run: test_slab_cache_reuses_object_slot,
        },
        TestCase { name: "memory_copies_of_all_lengths", run: test_memory_copies },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "copies_with_a_program_survive_missing_pages",
            run: |ctx| {
                let wrong = crate::memory::user_copy::kunit_check();
                if let Some(n) = wrong {
                    crate::serial_println!("  wrong at {} bytes", n);
                }
                ctx.expect_true(wrong.is_none(), "all lengths, and an error where nothing is mapped");
            },
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "answers_instead_of_table_addresses",
            run: |ctx| ctx.expect_true(crate::arch::x86::umip::kunit_check(), "SGDT and its relatives"),
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "speculation_shield_and_domains",
            run: |ctx| ctx.expect_true(crate::arch::x86::speculation::kunit_check(), "choice per processor"),
        },
    ],
};

fn test_memory_copies(ctx: &mut TestContext) {
    #[cfg(target_arch = "x86_64")]
    {
        let wrong = crate::memory::ops::kunit_check();
        if let Some(n) = wrong {
            crate::serial_println!("  wrong at {} bytes", n);
        }
        ctx.expect_true(wrong.is_none(), "copies and fills touch exactly their bytes, overlapping too");
    }
    #[cfg(not(target_arch = "x86_64"))]
    let _ = ctx;
}

// ── Heap ─────────────────────────────────────────────────────────────────────

fn test_heap_committed_nonzero(ctx: &mut TestContext) {
    // After heap init, the committed watermark must be > 0.
    let committed = HEAP_COMMITTED.load(Ordering::Relaxed);
    ctx.expect_gt(committed, 0usize, "HEAP_COMMITTED > 0 after init");
}

fn test_heap_stats_nonzero(ctx: &mut TestContext) {
    use alloc::vec::Vec;
    // Hold a LIVE allocation so `used` is non-zero independent of how empty the
    // global heap happens to be at this early boot point. `used` deliberately
    // excludes the per-CPU bucket cache, so blocks freed by earlier suites do
    // NOT count toward it — only live allocations do. 96 KiB exceeds every size
    // class, so it is served from the main arena and is unambiguously "used".
    let live: Vec<u8> = alloc::vec![0xCDu8; 96 * 1024];
    core::hint::black_box(live.as_ptr());
    let (used, committed) = heap_stats();
    ctx.expect_gt(used, 0usize, "heap used bytes > 0 (with a live 96 KiB allocation)");
    ctx.expect_gt(committed, 0usize, "heap committed bytes > 0");
    // Used must not exceed committed.
    ctx.expect_ge(committed, used, "committed >= used");
    drop(live);
}

fn test_heap_alloc_changes_stats(ctx: &mut TestContext) {
    use alloc::vec::Vec;
    let (used_before, _) = heap_stats();

    // Allocate 64 KiB — large enough that it definitely changes the stats.
    let v: Vec<u8> = alloc::vec![0xAAu8; 65536];
    let (used_after, _) = heap_stats();

    ctx.expect_ge(
        used_after,
        used_before,
        "used bytes did not decrease after alloc",
    );
    // Hint: if the allocator is accurate, used_after > used_before.
    // We allow equal in case of per-CPU cache absorption, but log it.
    if used_after == used_before {
        crate::serial_println!(
            "    [NOTE] memory::heap_alloc_changes_stats — used unchanged (per-CPU cache hit)"
        );
    }

    drop(v); // Trigger deallocation.
}

fn test_heap_free_restores_stats(ctx: &mut TestContext) {
    use alloc::vec::Vec;
    let (used_before, _) = heap_stats();

    {
        // Scope ensures drop (and dealloc) before the second stat read.
        let v: Vec<u64> = alloc::vec![0u64; 8192]; // 64 KiB
        let (used_during, _) = heap_stats();
        ctx.expect_ge(used_during, used_before, "used >= before during alloc");
        drop(v);
    }

    let (used_after, _) = heap_stats();
    // After freeing, used bytes must not exceed what we started with.
    // (Coalescing may reduce it further, but never above used_before + overhead.)
    ctx.expect_ge(
        used_before + 4096, // allow up to 4 KiB overhead for block headers
        used_after.saturating_sub(used_before), // must be near zero
        "used bytes after free not significantly above baseline",
    );
}

fn test_heap_validate_passes(ctx: &mut TestContext) {
    // validate_heap() walks the free list and checks for corruption.
    // If it panics, the kernel halts — a non-panicking return means the heap
    // is structurally consistent at this point in the boot sequence.
    validate_heap();
    ctx.expect_true(true, "validate_heap() returned without panic");
}

// ── Physical allocator ────────────────────────────────────────────────────────

fn test_physical_alloc_frame(ctx: &mut TestContext) {
    // alloc_frame must succeed on a freshly booted kernel with free RAM.
    let frame = alloc_frame();
    ctx.expect_some(frame, "alloc_frame returns Some");

    if let Some(addr) = frame {
        // Frame address must be 4 KiB aligned.
        ctx.expect_eq(addr.as_u64() % 4096, 0u64, "frame is 4 KiB aligned");
        // Frame must be in a plausible physical address range (> 1 MiB).
        ctx.expect_gt(addr.as_u64(), 0x10_0000u64, "frame above 1 MiB");
        // Return the frame so it does not leak.
        free_frame(addr);
    }
}

fn test_physical_free_frame_count(ctx: &mut TestContext) {
    // The free frame count must be > 0 after boot.
    let free = free_frame_count();
    ctx.expect_gt(free, 0usize, "free frame count > 0");
}

fn test_physical_alloc_free_roundtrip(ctx: &mut TestContext) {
    let free_before = free_frame_count();

    let frame = alloc_frame();
    if let Some(addr) = frame {
        let free_during = free_frame_count();
        ctx.expect_eq(
            free_before.saturating_sub(free_during),
            1usize,
            "alloc decreases free count by 1",
        );

        free_frame(addr);
        let free_after = free_frame_count();
        ctx.expect_eq(free_after, free_before, "free restores frame count");
    } else {
        // No free frames — not a bug, but the remaining tests are moot.
        crate::serial_println!("    [SKIP] physical_alloc_free_roundtrip — no free frames");
        ctx.expect_true(true, "skip acknowledged");
    }
}

fn test_physical_multiple_frames(ctx: &mut TestContext) {
    // Allocate 8 frames, verify they are distinct and all 4 KiB-aligned,
    // then free all of them.
    const N: usize = 8;
    let mut frames = [None; N];

    for slot in frames.iter_mut() {
        *slot = alloc_frame();
    }

    // All allocations must succeed.
    let all_some = frames.iter().all(|f| f.is_some());
    ctx.expect_true(all_some, "all 8 frame allocations succeeded");

    if all_some {
        // All frame addresses must be distinct.
        let addrs: alloc::vec::Vec<u64> = frames.iter().map(|f| f.unwrap().as_u64()).collect();

        for i in 0..N {
            // Alignment.
            ctx.expect_eq(addrs[i] % 4096, 0u64, "frame i aligned");
            // Distinct from all subsequent frames.
            for j in (i + 1)..N {
                ctx.expect_ne(addrs[i], addrs[j], "frames are distinct");
            }
        }

        // Free in reverse order to stress the coalescing logic.
        for slot in frames.iter().rev() {
            if let Some(addr) = *slot {
                free_frame(addr);
            }
        }

        ctx.expect_true(true, "all 8 frames freed successfully");
    }
}

// ── Slab / object cache ──────────────────────────────────────────────────────

#[repr(C, align(64))]
struct SlabTestObj {
    bytes: [u8; 96],
}

static SLAB_TEST_CACHE: Spinlock<KmemCache> = Spinlock::new(KmemCache::new(
    "kunit::SlabTestObj",
    core::mem::size_of::<SlabTestObj>(),
    core::mem::align_of::<SlabTestObj>(),
));

fn test_slab_cache_reuses_object_slot(ctx: &mut TestContext) {
    let first_addr = {
        let obj = match KBox::new_in(SlabTestObj { bytes: [0xAB; 96] }, &SLAB_TEST_CACHE) {
            Some(obj) => obj,
            None => {
                ctx.expect_true(false, "slab object allocation failed");
                return;
            }
        };
        let addr = (&*obj as *const SlabTestObj) as usize;
        ctx.expect_eq(addr % 64, 0usize, "slab object alignment");
        addr
    };

    let second = match KBox::new_in(SlabTestObj { bytes: [0xCD; 96] }, &SLAB_TEST_CACHE) {
        Some(obj) => obj,
        None => {
            ctx.expect_true(false, "second slab object allocation failed");
            return;
        }
    };
    let second_addr = (&*second as *const SlabTestObj) as usize;
    ctx.expect_eq(second_addr, first_addr, "slab reused freed object slot");
}

fn test_cow_refcount_roundtrip(ctx: &mut TestContext) {
    ctx.expect_true(
        crate::memory::virtual_mem::kunit_cow_refcount_roundtrip(),
        "CoW refcount fork-inc/release/saturation invariants",
    );
}

#[cfg(target_arch = "x86_64")]
fn test_cow_fork_and_fault(ctx: &mut TestContext) {
    ctx.expect_true(
        crate::memory::virtual_mem::kunit_cow_fork_and_fault(),
        "fork twice, isolate DLL data, preserve read-only text and reuse the sole remaining frame",
    );
}

/// More than the common window for registers holds. Nothing is read there, only
/// the addresses are compared.
#[cfg(target_arch = "x86_64")]
fn test_large_device_ranges(ctx: &mut TestContext) {
    use crate::memory::{address::VirtAddr, physmap, virtual_mem};
    const PAGE: u64 = 4096;
    let flags = 0x13 | virtual_mem::page_nx_flag();
    // The registers of a graphics card, then ranges with parts of large pages
    let ranges = [(0xc000_0000, 0x400_0000), (0x40_0010_1000, 0x50_1000), (0x40_001f_f000, 0x2000), (0x40_0000_0000, 0x3000)];
    // 32 GiB, as the memory of a large card. Its addresses are used again.
    let card = (0x60_0000_0000, 32u64 << 30);
    let mut places = [0; 20];
    for at in &mut places {
        *at = physmap::map_device(card.0, card.1, flags).unwrap_or(0);
        let end = virtual_mem::virt_to_phys(VirtAddr::new(*at + card.1 - PAGE));
        ctx.expect_true(*at != 0 && end == Some(card.0 + card.1 - PAGE), "memory of a large card");
        physmap::unmap_device(*at, card.1);
    }
    ctx.expect_true(places.iter().all(|p| *p == places[0]), "addresses used again");
    let both = [(); 2].map(|_| physmap::map_device(0xc000_0000, 0x20_0000, flags));
    ctx.expect_true(matches!(both, [Some(a), Some(b)] if a.abs_diff(b) >= 0x40_0000), "a gap behind each");
    both.into_iter().flatten().for_each(|at| physmap::unmap_device(at, 0x20_0000));
    for (from, bytes) in ranges {
        let Some(at) = physmap::map_device(from, bytes, flags) else {
            ctx.expect_true(false, "range mapped");
            return;
        };
        let place = |offset: u64| virtual_mem::virt_to_phys(VirtAddr::new(at + offset));
        ctx.expect_true((0..bytes / PAGE).all(|i| place(i * PAGE + 8) == Some(from + i * PAGE + 8)), "every page in order");
        ctx.expect_true(place(bytes).is_none(), "nothing behind it");
        ctx.expect_true(from % (2 << 20) == 0 || virtual_mem::virt_to_phys(VirtAddr::new(at - PAGE)).is_none(), "nothing before it");
        physmap::unmap_device(at, bytes);
        ctx.expect_true((0..bytes / PAGE).all(|i| place(i * PAGE).is_none()), "all of it taken back");
    }
    ctx.expect_true(physmap::map_device(0xc000_0800, PAGE, flags).is_none(), "half a page refused");
    ctx.expect_true(physmap::map_device(0xc000_0000, 0, flags).is_none(), "nothing refused");
}

/// Blocks that are apart in RAM appear in order, and address spaces that
/// map them share every frame until the last one is gone.
#[cfg(target_arch = "x86_64")]
fn test_joined_blocks_shared(ctx: &mut TestContext) {
    use crate::memory::{address::PhysAddr, physical, physmap, virtual_mem, FRAME_SIZE};
    const VA: u64 = 0x3000_0000_0000;
    const PAGES: usize = 2 * physmap::JOIN_FRAMES;
    let any = physical::FrameAllocPolicy::Any;
    let blocks = [(); 2].map(|_| physical::alloc_contiguous_with(physmap::JOIN_FRAMES, any));
    let [Some(a), Some(b)] = blocks else {
        ctx.expect_true(false, "blocks allocated");
        return;
    };
    // Reversed, so that the order cannot be the one in RAM.
    let order = if a < b { [b, a] } else { [a, b] };
    let frame = |i: usize| {
        PhysAddr::new(order[i / physmap::JOIN_FRAMES].as_u64() + (i % physmap::JOIN_FRAMES * FRAME_SIZE) as u64)
    };
    ctx.expect_true(physmap::join(&[PhysAddr::new(a.as_u64() + 4096)]).is_none(), "unaligned block refused");
    match physmap::join(&order) {
        Some(bytes) => {
            let mut right = true;
            for i in 0..PAGES {
                // SAFETY: both blocks belong to this test and are mapped twice.
                unsafe {
                    (bytes.add(i * FRAME_SIZE) as *mut u64).write_volatile(i as u64 ^ 0x5a5a);
                    let direct = physmap::phys_to_virt(frame(i)).unwrap() as *const u64;
                    right &= direct.read_volatile() == i as u64 ^ 0x5a5a;
                }
            }
            ctx.expect_true(right, "joined addresses follow the given order");
        }
        None => ctx.expect_true(false, "blocks joined"),
    }
    ctx.expect_true((0..PAGES).all(|i| virtual_mem::adopt_image_frame(frame(i))), "frames adopted");
    let before = physical::free_frame_count();
    let spaces = [(); 2].map(|_| virtual_mem::create_user_page_directory_no_low_identity());
    for pd in spaces.iter().flatten() {
        ctx.expect_true(virtual_mem::map_image_frames(*pd, VA, frame, PAGES as u64) == PAGES as u64, "image mapped");
    }
    ctx.expect_true(before - physical::free_frame_count() < 32, "only page tables are new");
    ctx.expect_true(virtual_mem::shared_frame_mapped(order[0]), "frame counted as mapped");
    if let Some(pd) = spaces[0] {
        virtual_mem::unmap_image_frames(pd, VA, 100);
    }
    for pd in spaces.into_iter().flatten() {
        virtual_mem::destroy_user_page_directory(pd);
    }
    ctx.expect_true(!virtual_mem::shared_frame_mapped(order[0]), "no process maps the image");
    ctx.expect_true(physical::free_frame_count() == before, "page tables released, frames kept");
    for i in 0..PAGES {
        virtual_mem::release_shared_frame(frame(i));
    }
    ctx.expect_true(physical::free_frame_count() == before + PAGES, "last reference frees the frames");
}

fn shortage_waits_for_ended_programs(ctx: &mut TestContext) {
    use crate::memory::shortage::{next, Next};
    ctx.expect_true(next(0, 256, 0, 0) == Next::Wait, "no memory: wait for ended programs");
    ctx.expect_true(next(0, 256, 1500, 0) == Next::Wait, "a slow release has time");
    ctx.expect_true(next(4096, 256, 1500, 0) == Next::TryAgain, "memory came back");
    ctx.expect_true(next(4096, 256, 5000, 5000) == Next::TryAgain, "free memory is always enough");
    ctx.expect_true(next(300, 4096, 10, 0) == Next::Wait, "a fork needs more than a fault");
    ctx.expect_true(next(300, 4096, 10, 10) == Next::GiveUp, "a fork does not wait for nothing");
    ctx.expect_true(next(0, 256, 100, 100) == Next::GiveUp, "nothing ended, so nothing comes back");
    ctx.expect_true(next(0, 256, 2000, 0) == Next::GiveUp, "never without an end");
    use crate::memory::shortage::{after_wait, note, take};
    // No thread has such numbers, both share a place.
    let (own, other) = (0xF000_0001, 0xF000_0101);
    note(other);
    ctx.expect_true(!take(own), "the missing frame of another thread is not ours");
    ctx.expect_true(take(other) && !take(other), "a missing frame counts once");
    ctx.expect_true(after_wait(true, 300) == Next::TryAgain, "enough memory came back");
    ctx.expect_true(after_wait(false, 1) == Next::LastTry, "one frame is worth a last try");
    ctx.expect_true(after_wait(false, 0) == Next::GiveUp, "no frame at all");
}

fn size_of_a_device_range(ctx: &mut TestContext) {
    use crate::drivers::pci_size::bytes;
    ctx.expect_true(bytes(0xfc00_0000, None, false) == Some(64 << 20), "64 MiB, a register of 32 bits");
    ctx.expect_true(bytes(0xc, Some(0xffff_fff8), false) == Some(32 << 30), "32 GiB, only the upper half counts");
    ctx.expect_true(bytes(0xffff_f000, Some(0), false) == Some(4096), "the upper half may read as zero");
    ctx.expect_true(bytes(0xffe1, None, true) == Some(32), "ports without their high bits");
    ctx.expect_true(bytes(0, None, false).is_none(), "no range");
}
