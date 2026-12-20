//! rustc +stable --edition 2021 --test -O tests/scheduler_tid_cache.rs -o build/tid-test
//! build/tid-test && build/tid-test --ignored --nocapture
extern crate alloc;
use std::hint::black_box;
use std::time::Instant;

#[path = "../kernel/src/task/scheduler/tid_cache.rs"]
mod tid_cache;
use tid_cache::TidCache;

#[test]
fn collision_holes_and_moved_threads_remain_hits() {
    // All four TIDs mix to the same bucket.
    let mut ids = vec![1, 1024, 2051, 3074];
    let cache = TidCache::new();
    for (i, &tid) in ids.iter().enumerate() {
        assert_eq!(cache.find(&ids, tid, |t| *t), Some(i));
    }
    let removed = ids.swap_remove(0);
    cache.swap_removed(removed, Some(ids[0]), 0);
    for (i, &tid) in ids.iter().enumerate() {
        let reads = std::cell::Cell::new(0);
        assert_eq!(
            cache.find(&ids, tid, |t| {
                reads.set(reads.get() + 1);
                *t
            }),
            Some(i)
        );
        assert_eq!(reads.get(), 1);
    }
    assert_eq!(cache.find(&ids, removed, |t| *t), None);
    ids.push(removed);
    assert_eq!(cache.find(&ids, removed, |t| *t), Some(3));
}

#[test]
fn hints_cannot_resolve_to_a_different_thread() {
    let cache = TidCache::new();
    let mut ids = vec![1, 2, u32::MAX];
    assert_eq!(cache.find(&ids, u32::MAX, |t| *t), Some(2));
    ids.swap_remove(0);
    assert_eq!(cache.find(&ids, u32::MAX, |t| *t), Some(0));
    ids[0] = 3;
    assert_eq!(cache.find(&ids, u32::MAX, |t| *t), None);
    assert_eq!(cache.find(&ids, 0, |t| *t), None);
}

#[test]
fn churn_matches_linear_lookup() {
    let cache = TidCache::new();
    let mut ids: Vec<_> = (1..=1400).collect();
    let mut seed = 41_u32;
    for i in 0..50_000 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let index = seed as usize % ids.len();
        let removed = ids.swap_remove(index);
        cache.swap_removed(removed, ids.get(index).copied(), index);
        assert_eq!(cache.find(&ids, removed, |t| *t), None);
        ids.push(if i % 2 == 0 { removed } else { i + 1401 });
        for tid in [ids[index], ids[seed as usize / 64 % ids.len()], ids[1399]] {
            assert_eq!(
                cache.find(&ids, tid, |t| *t),
                ids.iter().position(|t| *t == tid)
            );
        }
    }
}

#[test]
#[ignore]
fn churn_benchmark() {
    for size in [64, 256, 768] {
        let mut ids: Vec<u32> = (1..=size).collect();
        let cache = TidCache::new();
        let now = Instant::now();
        for i in 0..10_000 {
            let at = i as usize % ids.len();
            let removed = ids.swap_remove(at);
            cache.swap_removed(removed, ids.get(at).copied(), at);
            ids.push(size + i + 1);
            for &tid in ids.iter().take(32) {
                black_box(cache.find(black_box(&ids), tid, |t| *t));
            }
        }
        println!(
            "{size} threads, 32 lookups per removal: {:?}",
            now.elapsed()
        );
    }
}
