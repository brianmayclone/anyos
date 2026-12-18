use libheap::{free_list_alloc_aligned, BreakArena, FreeBlock};
use std::alloc::Layout;
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};

#[test]
fn foreign_reservations_cannot_be_consumed_as_our_tail() {
    // A competing DLL moved the break between two page requests. Requiring
    // only the missing part would straddle its live block.
    let mut bytes = vec![0xA5u8; 32 * 1024];
    let base = bytes.as_mut_ptr() as usize + 3;
    let mut arena = BreakArena::new();
    let mut list = ptr::null_mut();
    let small = Layout::from_size_align(16, 16).unwrap();
    let large = Layout::from_size_align(6000, 256).unwrap();
    let old_end = base + 4096;
    let new_base = old_end + 287;
    unsafe {
        let first = arena.allocate(&mut list, small, |n| {
            assert_eq!(n, 4096);
            base as u64
        });
        assert!(first as usize >= base && first as usize + 16 <= old_end);
        let second = arena.allocate(&mut list, large, |n| {
            assert_eq!(n, 8192);
            new_base as u64
        });
        assert_eq!(second as usize % 256, 0);
        assert!(second as usize >= new_base && second as usize + 6000 <= new_base + 8192);
        second.write_bytes(1, 6000);
        let recycled = free_list_alloc_aligned(&mut list, 2048, 16);
        assert!(recycled as usize >= first as usize + 16 && recycled as usize + 2048 <= old_end);
        recycled.write_bytes(2, 2048);
        assert!(std::slice::from_raw_parts(old_end as *const u8, 287)
            .iter()
            .all(|b| *b == 0xA5));
    }
}

#[test]
fn failed_growth_preserves_owned_tail_and_alignment() {
    let mut bytes = vec![0u8; 8192];
    let base = bytes.as_mut_ptr() as usize + 1;
    let mut arena = BreakArena::new();
    let mut list = ptr::null_mut::<FreeBlock>();
    let small = Layout::from_size_align(32, 16).unwrap();
    let large = Layout::from_size_align(8000, 16).unwrap();
    unsafe {
        let first = arena.allocate(&mut list, small, |_| base as u64);
        for failure in [0, u32::MAX as u64, u64::MAX, u64::MAX - 10] {
            assert!(arena.allocate(&mut list, large, |_| failure).is_null());
        }
        let next = arena.allocate(&mut list, small, |_| panic!("still fits"));
        assert_eq!(next, first.add(32));
        let wide = Layout::from_size_align(32, 512).unwrap();
        let aligned = arena.allocate(&mut list, wide, |_| panic!("still fits"));
        assert_eq!(aligned as usize % 512, 0);
        let reused = free_list_alloc_aligned(&mut list, 16, 512);
        assert!(reused.is_null() || reused as usize % 512 == 0);
    }
}

#[test]
fn independent_arenas_share_only_the_atomic_program_break() {
    let mut bytes = vec![0u8; 8 * 1024 * 1024];
    let base = bytes.as_mut_ptr() as usize;
    let limit = base + bytes.len();
    let brk = AtomicUsize::new(base + 7);
    let grants = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let mut threads = Vec::new();
        for tag in 1..=4u8 {
            let (brk, grants) = (&brk, &grants);
            threads.push(scope.spawn(move || {
                let mut arena = BreakArena::new();
                let mut list = ptr::null_mut();
                let mut blocks = Vec::new();
                for i in 0..512 {
                    let layout = Layout::from_size_align(1 + i * 47 % 1024, 1 << (i % 9)).unwrap();
                    let p = unsafe {
                        arena.allocate(&mut list, layout, |n| {
                            let old = brk.fetch_add(n as usize, Ordering::SeqCst);
                            grants.fetch_add(1, Ordering::SeqCst);
                            assert!(old + n as usize <= limit);
                            std::thread::yield_now();
                            old as u64
                        })
                    };
                    assert!(!p.is_null());
                    assert_eq!(p as usize % layout.align(), 0);
                    unsafe { p.write_bytes(tag, layout.size()) };
                    blocks.push((p as usize, layout.size(), tag));
                }
                blocks
            }));
        }
        let mut blocks: Vec<_> = threads
            .into_iter()
            .flat_map(|t| t.join().unwrap())
            .collect();
        blocks.sort_unstable();
        assert!(blocks.windows(2).all(|p| p[0].0 + p[0].1 <= p[1].0));
        assert!(grants.load(Ordering::SeqCst) < blocks.len() / 2);
        for (addr, size, tag) in blocks {
            assert!(
                unsafe { std::slice::from_raw_parts(addr as *const u8, size) }
                    .iter()
                    .all(|&b| b == tag)
            );
        }
    });
}

#[test]
fn minimum_split_tail_is_reusable_and_coalesces() {
    use libheap::{free_list_dealloc, MIN_BLOCK};

    #[repr(align(16))]
    struct Pool([u8; 3 * MIN_BLOCK]);

    let mut bytes = Pool([0; 3 * MIN_BLOCK]);
    let start = bytes.0.as_mut_ptr();
    let mut list = ptr::null_mut();
    unsafe {
        free_list_dealloc(&mut list, start, bytes.0.len());
        for free_tail_first in [false, true] {
            let first = free_list_alloc_aligned(&mut list, 2 * MIN_BLOCK, 16);
            assert_eq!(first, start);
            first.write_bytes(0x5a, 2 * MIN_BLOCK);
            let tail = free_list_alloc_aligned(&mut list, MIN_BLOCK, 16);
            assert_eq!(tail, start.add(2 * MIN_BLOCK));
            assert!(list.is_null());
            tail.write_bytes(0xa5, MIN_BLOCK);
            assert!(std::slice::from_raw_parts(first, 2 * MIN_BLOCK)
                .iter()
                .all(|&b| b == 0x5a));
            if free_tail_first {
                free_list_dealloc(&mut list, tail, MIN_BLOCK);
                free_list_dealloc(&mut list, first, 2 * MIN_BLOCK);
            } else {
                free_list_dealloc(&mut list, first, 2 * MIN_BLOCK);
                free_list_dealloc(&mut list, tail, MIN_BLOCK);
            }
            assert_eq!(list.cast::<u8>(), start);
            assert_eq!((*list).size, bytes.0.len());
            assert!((*list).next.is_null());
        }
    }
}
