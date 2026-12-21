// SPDX-License-Identifier: MIT
//! Host tests of the WXE fallback allocator, without mapping guest memory.
//! rustc --edition 2021 -O --test tests/compat/windows_heap_pool.rs -o /tmp/wxe-pool
extern crate alloc;
use std::sync::{Mutex, MutexGuard};

#[path = "../../kernel/src/syscall/windows/small_heap.rs"]
mod pool;
const PAGE_SIZE: u64 = 4096;
fn align_up(x: u64, n: u64) -> u64 {
    (x + n - 1) & !(n - 1)
}
fn current_process_pd() -> Option<u64> {
    Some(1)
}
struct Process {
    pd: u64,
    pool: pool::Pool,
}
struct Table(Mutex<Vec<Process>>);
static WXE_PROCESSES: Table = Table(Mutex::new(Vec::new()));
impl Table {
    fn lock(&self) -> MutexGuard<'_, Vec<Process>> {
        self.0.lock().unwrap()
    }
}
fn start() -> MutexGuard<'static, ()> {
    static SERIAL: Mutex<()> = Mutex::new(());
    let guard = SERIAL.lock().unwrap();
    *WXE_PROCESSES.lock() = vec![Process {
        pd: 1,
        pool: pool::Pool::default(),
    }];
    guard
}

#[test]
fn recycle_out_of_order_across_size_classes() {
    let _guard = start();
    let mut next = PAGE_SIZE;
    let mut groups = Vec::new();
    for size in [1u64, 33, 65, 129, 257, 513, pool::MAX] {
        let slots = PAGE_SIZE / size.max(32).next_power_of_two();
        let mut pages = Vec::new();
        for _ in 0..5 {
            let base = next;
            next += PAGE_SIZE;
            let mut page = Vec::new();
            for i in 0..slots {
                let p = pool::take(size, (i == 0).then_some(base)).unwrap();
                assert_eq!(pool::size(p), Some(size));
                assert_eq!(pool::size(p + 1), Some(0));
                assert_eq!(p & !(PAGE_SIZE - 1), base);
                page.push(p);
            }
            pages.push(page);
        }
        assert_eq!(pool::take(size, None), None);
        for page in &pages {
            assert_eq!(pool::release(page[0]), Some(None));
            assert_eq!(pool::size(page[0]), Some(0));
        }
        groups.push((size, pages));
    }
    for (size, pages) in groups {
        for i in [2, 0, 3] {
            let page = &pages[i];
            for &p in &page[1..] {
                assert_eq!(
                    pool::release(p),
                    Some((p == *page.last().unwrap()).then_some((page[0], PAGE_SIZE)))
                );
            }
            assert_eq!(pool::size(page[0]), None);
        }
        let mut reused = [
            pool::take(size, None).unwrap(),
            pool::take(size, None).unwrap(),
        ];
        reused.sort();
        assert_eq!(reused, [pages[1][0], pages[4][0]]);
        assert_eq!(pool::take(size, None), None);
    }
}

#[test]
#[ignore = "run with --ignored --nocapture for timing"]
fn timed_reuse() {
    let _guard = start();
    let mut live = Vec::new();
    let mut next = PAGE_SIZE;
    for _ in 0..32768 {
        let p = pool::take(257, None).unwrap_or_else(|| {
            next += PAGE_SIZE;
            pool::take(257, Some(next)).unwrap()
        });
        live.push(p);
    }
    for _ in 0..5 {
        let start = std::time::Instant::now();
        for _ in 0..100 {
            for i in (0..live.len()).step_by(8) {
                assert_eq!(pool::release(live[i]), Some(None));
            }
            for i in (0..live.len()).step_by(8) {
                live[i] = pool::take(257, None).unwrap();
            }
        }
        println!("409600 pairs in {} us", start.elapsed().as_micros());
    }
}

#[test]
fn large_bounds_and_exact_release() {
    let _guard = start();
    let base = PAGE_SIZE * 10;
    assert!(pool::track_large(base, PAGE_SIZE + 1));
    assert_eq!(pool::size(base), Some(PAGE_SIZE + 1));
    assert_eq!(
        WXE_PROCESSES.lock()[0].pool.bounds(base + PAGE_SIZE),
        Some((base, base + 2 * PAGE_SIZE))
    );
    assert_eq!(pool::release(base + PAGE_SIZE), None);
    assert_eq!(pool::release(base), Some(Some((base, 2 * PAGE_SIZE))));
    assert_eq!(pool::release(base), None);
    assert_eq!(WXE_PROCESSES.lock()[0].pool.bounds(base), None);
}
