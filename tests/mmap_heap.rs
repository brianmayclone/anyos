//! rustc --edition 2021 -O --test tests/mmap_heap.rs -o build/heap-test && build/heap-test
//! Linux/x86-64 supplies real mmap and partial munmap. The tested allocation
//! paths, class lock, intrusive lists and slab reclamation come from stdlib.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::alloc::{GlobalAlloc, Layout};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

static MAPPED: AtomicUsize = AtomicUsize::new(0);

mod process {
    use super::*;
    mod sys {
        extern "C" {
            pub fn mmap(a: *mut u8, n: usize, prot: i32, flags: i32, fd: i32, off: i64) -> *mut u8;
            pub fn munmap(a: *mut u8, n: usize) -> i32;
        }
    }

    pub fn mmap(n: usize) -> *mut u8 {
        assert_eq!(n % 4096, 0);
        let p = unsafe { sys::mmap(std::ptr::null_mut(), n, 3, 0x22, -1, 0) };
        if p as usize == usize::MAX {
            return std::ptr::null_mut();
        }
        MAPPED.fetch_add(n, Ordering::Relaxed);
        p
    }

    pub fn munmap(p: *mut u8, n: usize) -> bool {
        assert_eq!(n % 4096, 0);
        assert_eq!(unsafe { sys::munmap(p, n) }, 0);
        MAPPED.fetch_sub(n, Ordering::Relaxed);
        true
    }

    pub fn yield_cpu() {
        std::thread::yield_now();
    }
}

#[path = "../libs/stdlib/src/mmap_heap.rs"]
mod heap;

fn cycle(n: usize, wide: bool) {
    let mut live = Vec::with_capacity(n);
    for i in 1..=n {
        let bytes = if wide {
            i
        } else {
            [16, 24, 48, 96, 128, 176, 208, 256, 368][i % 9]
        };
        let align = if wide { 1 << (i % 18) } else { 8 };
        let layout = Layout::from_size_align(bytes, align).unwrap();
        let ptr = unsafe { heap::MmapHeap.alloc(layout) };
        assert!(!ptr.is_null());
        assert_eq!(ptr as usize % align, 0);
        unsafe { ptr.write_bytes(i as u8, bytes) };
        live.push((ptr, layout, i as u8));
    }
    // Interleaving live and dead nodes defeats coalescing in a sorted list.
    for parity in [1, 0] {
        for &(ptr, layout, tag) in live.iter().skip(parity).step_by(2) {
            unsafe {
                assert!(std::slice::from_raw_parts(ptr, layout.size())
                    .iter()
                    .all(|&b| b == tag));
                heap::MmapHeap.dealloc(ptr, layout);
            }
        }
    }
}

#[test]
fn parallel_reuse_alignment_and_reclamation() {
    heap::init();
    let start = Instant::now();
    cycle(100_000, false);
    eprintln!(
        "100000 mixed small allocations and frees in {:?}",
        start.elapsed()
    );
    cycle(16_403, true);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                for _ in 0..4 {
                    cycle(10_000, false)
                }
            });
        }
    });
    let retained = MAPPED.load(Ordering::Relaxed);
    assert!(retained <= KEPT, "retained {retained} bytes");
}

/// One empty slab per class, 64 slabs in reserve and 8 MiB of larger blocks.
const KEPT: usize = (36 + 64) * 65536 + 8 * 1024 * 1024;

#[test]
fn large_blocks_reuse_their_pages_within_a_limit() {
    let layout = Layout::from_size_align(300_000, 8).unwrap();
    let similar = Layout::from_size_align(310_000, 8).unwrap();
    unsafe {
        let first = heap::MmapHeap.alloc(layout);
        first.write_bytes(7, layout.size());
        heap::MmapHeap.dealloc(first, layout);
        let second = heap::MmapHeap.alloc(similar);
        assert_eq!(first, second);
        second.write_bytes(9, similar.size());
        // Cleared memory stays cleared, even in used pages.
        heap::MmapHeap.dealloc(second, similar);
        let zeroed = heap::MmapHeap.alloc_zeroed(layout);
        assert!(std::slice::from_raw_parts(zeroed, layout.size()).iter().all(|&b| b == 0));
        heap::MmapHeap.dealloc(zeroed, layout);
        let blocks: Vec<_> = (0..200).map(|_| heap::MmapHeap.alloc(layout)).collect();
        let mut unique = blocks.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), blocks.len());
        for block in blocks {
            heap::MmapHeap.dealloc(block, layout);
        }
        let huge = Layout::from_size_align(5_000_000, 8).unwrap();
        let block = heap::MmapHeap.alloc(huge);
        block.write_bytes(1, huge.size());
        heap::MmapHeap.dealloc(block, huge);
    }
}

#[test]
fn resize_preserves_data_and_alignment_across_slab_boundary() {
    for align in [8, 64, 4096, 65536] {
        let mut layout = Layout::from_size_align(19, align).unwrap();
        unsafe {
            let mut p = heap::MmapHeap.alloc(layout);
            assert!(!p.is_null());
            for n in [25, 16_384, 16_385, 19_333, 64_001, 12_345, 32, 19] {
                p.write_bytes(0xb1, layout.size());
                let resized = heap::MmapHeap.realloc(p, layout, n);
                assert!(!resized.is_null());
                assert_eq!(resized as usize % align, 0);
                if n == 25 || n == 19_333 {
                    assert_eq!(resized, p);
                }
                assert!(std::slice::from_raw_parts(resized, layout.size().min(n))
                    .iter()
                    .all(|&b| b == 0xb1));
                p = resized;
                layout = Layout::from_size_align(n, align).unwrap();
            }
            heap::MmapHeap.dealloc(p, layout);
        }
    }
}
