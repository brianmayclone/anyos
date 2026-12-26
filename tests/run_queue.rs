//! Exercise the real per-CPU ready queue without the timer or context switch.
//! rustc +stable --edition 2021 --test -C opt-level=2 tests/run_queue.rs -o build/run_queue
//! build/run_queue
//! taskset -c 2 build/run_queue --ignored --nocapture --test-threads=1

extern crate alloc;
use std::hint::black_box;
use std::time::Instant;

const NUM_PRIORITIES: usize = 128;
#[path = "../kernel/src/task/scheduler/run_queue.rs"]
mod run_queue;
use run_queue::RunQueue;

fn snapshot(queue: &RunQueue) -> Vec<u32> {
    let mut order = Vec::new();
    assert!(queue
        .find_candidate::<()>(|tid| {
            order.push(tid);
            None
        })
        .is_none());
    assert_eq!(queue.total_count(), order.len());
    assert_eq!(queue.is_empty(), order.is_empty());
    order
}

#[test]
fn collisions_survive_removal_selection_and_cascade() {
    let mut q = RunQueue::new();
    for tid in [1, 1025, 2049, 3073, 4097, u32::MAX] {
        q.enqueue(tid, 63);
    }
    q.enqueue(2049, 64);
    q.enqueue(4097, 255);
    q.enqueue(1, 63);
    assert_eq!(snapshot(&q), [4097, 2049, 1025, 3073, u32::MAX, 1]);
    assert_eq!(q.take_candidate(63, 1), Some(3073));
    assert_eq!(q.take_candidate(63, 7), None);
    q.remove(3073);
    q.retain(|tid| tid != 4097 && tid != 1);
    q.remove(1025);
    q.enqueue(2049, 0);
    assert_eq!(snapshot(&q), [u32::MAX, 2049]);
    q.remove(2049);
    q.remove(u32::MAX);
    assert!(snapshot(&q).is_empty());
}

#[test]
fn priority_fifo_matches_an_ordered_list() {
    let mut q = RunQueue::new();
    let mut model: Vec<(u32, u8)> = Vec::new();
    let mut seed = 41_u32;
    let mut random = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        seed >> 8
    };
    for i in 0..30_000 {
        let tid = (random() % 160) * 1024 + random() % 4;
        match random() % 16 {
            0..=8 => {
                let priority = random() as u8;
                q.enqueue(tid, priority);
                if tid != 0 {
                    model.retain(|&(t, _)| t != tid);
                    let p = priority.min(127);
                    let at = model.partition_point(|&(_, old)| old >= p);
                    model.insert(at, (tid, p));
                }
            }
            9..=11 => {
                q.remove(tid);
                model.retain(|&(t, _)| t != tid);
            }
            12 => {
                let keep = |t| (t + tid) % 29 != 0;
                q.retain(keep);
                model.retain(|&(t, _)| keep(t));
            }
            _ => {
                let ready = |t| t % 4 == tid % 4;
                let actual = q
                    .find_candidate(|t| ready(t).then_some(t))
                    .map(|(p, offset, t)| {
                        assert_eq!(q.take_candidate(p, offset), Some(t));
                        (t, p as u8)
                    });
                let expected = model
                    .iter()
                    .position(|&(t, _)| ready(t))
                    .map(|at| model.remove(at));
                assert_eq!(actual, expected);
            }
        }
        assert_eq!(q.total_count(), model.len(), "step {i}");
        if i % 127 == 0 {
            assert_eq!(
                snapshot(&q),
                model.iter().map(|&(t, _)| t).collect::<Vec<_>>()
            );
        }
    }
    assert_eq!(
        snapshot(&q),
        model.iter().map(|&(t, _)| t).collect::<Vec<_>>()
    );
}

/// Wake a group of workers, then select and dequeue each once. Reuse FIFO
/// storage across batches. Compare times on the same core with the same
/// compiler and flags. No scheduling or guest throughput is inferred here.
#[test]
#[ignore = "timing only"]
fn wake_and_drain() {
    for (workers, distribution) in [
        (1u32, "dense"),
        (8, "dense"),
        (64, "dense"),
        (256, "dense"),
        (1024, "dense"),
        (64, "spread"),
        (1024, "spread"),
        (64, "collide"),
    ] {
        let mut q = RunQueue::new();
        let tids: Vec<_> = (1..=workers)
            .map(|id| match distribution {
                "spread" => id.wrapping_mul(2654435761).rotate_left(16),
                "collide" => id * 1024,
                _ => id,
            })
            .collect();
        let batch = |q: &mut RunQueue| {
            for &tid in &tids {
                q.enqueue(black_box(tid), 42);
            }
            for &tid in &tids {
                let (p, offset, _) = q.find_candidate(Some).unwrap();
                assert_eq!(q.take_candidate(p, offset), Some(tid));
            }
            assert!(q.is_empty());
        };
        for _ in 0..8 {
            batch(&mut q);
        }
        let work = 131_072;
        let start = Instant::now();
        for _ in 0..work / workers {
            batch(&mut q);
        }
        let elapsed = start.elapsed().as_nanos();
        println!(
            "distribution={distribution} workers={workers} operations={work} elapsed_ns={elapsed}"
        );
    }
}

#[test]
fn short_display_wakes_have_a_bounded_lead() {
    let mut q = RunQueue::new();
    q.enqueue(1, 100);
    q.enqueue(2, 101);
    q.enqueue_wake(3, 100, true);
    q.enqueue_wake(4, 100, true);
    q.enqueue_wake(5, 100, false);
    assert_eq!(snapshot(&q), vec![2, 3, 1, 4, 5]);
    for expected in [2, 3, 1, 4] {
        let (p, off, ()) = q.find_candidate(|_| Some(())).unwrap();
        assert_eq!(q.take_candidate(p, off), Some(expected));
        q.record_dispatch(p);
    }
    // The priority-101 dispatch did not serve a priority-100 peer.
    assert!(!q.enqueue_wake(6, 100, true));
    assert_eq!(snapshot(&q), vec![5, 6]);
    assert_eq!(q.take_candidate(100, 0), Some(5));
    q.record_dispatch(100);
    assert!(q.enqueue_wake(7, 100, true));
    assert_eq!(snapshot(&q), vec![7, 6]);
}

/// As on x86-64.
const MAX_CPUS: usize = 64;
#[path = "../kernel/src/task/scheduler/core_class.rs"]
mod core_class;
#[test]
fn load_beats_class_and_affinity_beats_both() {
    use core_class::score;
    assert!(score(1, 3, 1, 0) < score(0, 3, 1, 1));
    assert!(score(0, 3, 1, 0) < score(1, 3, 1, 0));
    assert!(score(0, 2, 1, 0) > score(1, 2, 1, 99));
    assert_eq!(score(0, 3, 0, 2), score(1, 3, 0, 2));
}

#[test]
fn folded_bucket_collisions_remain_exact() {
    let mut q = RunQueue::new();
    // Both low chunks cancel, so all these IDs share bucket zero.
    for tid in [1025, 2050, 3075] {
        q.enqueue(tid, 100);
    }
    q.retain(|tid| tid == 2050);
    q.enqueue(3075, 100);
    q.enqueue(2050, 100);
    assert_eq!(snapshot(&q), vec![3075, 2050]);
    assert_eq!(core_class::preferred(false, true), 0);
    assert_eq!(core_class::preferred(true, false), 0);
}

#[test]
fn deep_queue_allows_another_short_wake_after_three_dispatches() {
    let mut q = RunQueue::new();
    for tid in 1..=8 {
        q.enqueue(tid, 100);
    }
    assert!(q.enqueue_wake(9, 100, true));
    assert!(q.enqueue_wake(10, 100, true));
    assert_eq!(snapshot(&q), vec![9, 1, 2, 10, 3, 4, 5, 6, 7, 8]);
    let take = |q: &mut RunQueue| {
        let (p, off, ()) = q.find_candidate(|_| Some(())).unwrap();
        let tid = q.take_candidate(p, off).unwrap();
        q.record_dispatch(p);
        tid
    };
    assert_eq!(take(&mut q), 9);
    assert!(!q.enqueue_wake(11, 100, true));
    assert!(!q.enqueue_wake(12, 100, true));
    assert!(!q.enqueue_wake(13, 100, false));
    assert_eq!(snapshot(&q), vec![1, 2, 10, 3, 4, 5, 6, 7, 8, 11, 12, 13]);
    for expected in [1, 2, 10, 3, 4] {
        assert_eq!(take(&mut q), expected);
    }
    assert!(q.enqueue_wake(14, 100, true));
    assert_eq!(take(&mut q), 14);
}

#[test]
fn local_only_hint_is_invalidated_by_both_insertion_paths() {
    let mut q = RunQueue::new();
    q.enqueue(1, 100);
    q.enqueue(2, 100);
    q.mark_local_only();
    assert_eq!(q.steal_load(), 0);
    q.remove(1);
    assert_eq!(q.steal_load(), 0);
    assert_eq!(snapshot(&q), vec![2]);
    q.enqueue(3, 100);
    assert_eq!(q.steal_load(), 2);
    q.mark_local_only();
    assert!(q.enqueue_wake(4, 100, true));
    assert_eq!(q.steal_load(), 3);
    assert_eq!(snapshot(&q), vec![4, 2, 3]);
}

#[test]
#[ignore = "timing only"]
fn local_only_scans() {
    // All entries in this model have saved, CPU-local continuations.
    // Compare the scan portion only, excluding scheduler locking and IPIs.
    for workers in [8, 128] {
        let mut q = RunQueue::new();
        for tid in 1..=workers {
            q.enqueue(tid, 100);
        }
        for cached in [false, true] {
            let start = Instant::now();
            let mut visits = 0usize;
            for _ in 0..65536 {
                if cached && black_box(&q).steal_load() == 0 {
                    continue;
                }
                let candidate = black_box(&q).find_candidate::<()>(|tid| {
                    black_box(tid);
                    visits += 1;
                    None
                });
                assert!(candidate.is_none());
                if cached {
                    q.mark_local_only();
                }
            }
            let elapsed = start.elapsed().as_nanos();
            assert_eq!(visits, workers as usize * if cached { 1 } else { 65536 });
            println!(
                "local_only={cached} workers={workers} inspected={visits} elapsed_ns={elapsed}"
            );
        }
    }
}

#[test]
fn repeated_interactive_wakes_cannot_starve_equal_priority_workers() {
    let mut q = RunQueue::new();
    for tid in 1..=8 {
        q.enqueue(tid, 100);
    }
    let mut turns = [0; 8];
    let mut advanced = 0;
    for i in 0..600 {
        advanced += q.enqueue_wake(100 + i, 100, true) as usize;
        let (p, off, ()) = q.find_candidate(|_| Some(())).unwrap();
        let tid = q.take_candidate(p, off).unwrap();
        q.record_dispatch(p);
        if tid <= 8 {
            turns[tid as usize - 1] += 1;
            q.enqueue(tid, 100);
        }
        // An event can be cancelled before it gets to run.
        if i >= 3 {
            q.remove(100 + i - 3);
        }
    }
    assert!(advanced <= 201);
    assert!(turns.iter().all(|&n| n >= 35));
}

#[test]
fn timer_polling_is_classified_at_arm_time_across_rollover() {
    use run_queue::short_timeout;
    for now in [0u32, 1, 150, u32::MAX - 1, u32::MAX] {
        assert!(short_timeout(now, now.wrapping_sub(1)));
        assert!(short_timeout(now, now));
        assert!(short_timeout(now, now.wrapping_add(1)));
        assert!(short_timeout(now, now.wrapping_add(2)));
        assert!(!short_timeout(now, now.wrapping_add(3)));
        assert!(!short_timeout(now, now.wrapping_add(i32::MAX as u32)));
    }
}

#[test]
fn a_delayed_one_tick_poller_leaves_the_display_turn_available() {
    let mut q = RunQueue::new();
    for tid in 1..=8 {
        q.enqueue(tid, 100);
    }
    // The polling task waited seven turns after its previous timer expired.
    let now = 47;
    assert!(!q.enqueue_wake(9, 100, !run_queue::short_timeout(now, now + 1)));
    assert!(q.enqueue_wake(10, 100, !run_queue::short_timeout(now, now + 4)));
    assert_eq!(snapshot(&q), vec![10, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
}

#[test]
fn spare_turns_preserve_wake_order_and_charge_the_next_burst() {
    let mut q = RunQueue::new();
    for tid in 1..=8 {
        q.enqueue(tid, 100);
    }
    let take = |q: &mut RunQueue| {
        let (p, off, ()) = q.find_candidate(|_| Some(())).unwrap();
        let tid = q.take_candidate(p, off).unwrap();
        q.record_dispatch(p);
        tid
    };
    for _ in 0..1024 {
        let tid = take(&mut q);
        q.enqueue(tid, 100);
    }
    assert!(q.enqueue_wake(9, 100, true));
    assert!(q.enqueue_wake(10, 100, true));
    assert!(!q.enqueue_wake(11, 100, true));
    assert_eq!(snapshot(&q), vec![9, 10, 1, 2, 3, 4, 5, 6, 7, 8, 11]);
    assert_eq!(take(&mut q), 9);
    assert!(q.enqueue_wake(12, 100, true));
    assert_eq!(snapshot(&q), vec![10, 1, 2, 12, 3, 4, 5, 6, 7, 8, 11]);
}

#[test]
fn shallow_queues_do_not_spend_spare_turns() {
    let mut q = RunQueue::new();
    for tid in 1..=5 {
        q.enqueue(tid, 100);
    }
    for _ in 0..4 {
        assert!(q.take_candidate(100, 0).is_some());
        q.record_dispatch(100);
    }
    assert!(q.enqueue_wake(6, 100, true));
    assert!(!q.enqueue_wake(7, 100, true));
    assert_eq!(snapshot(&q), vec![6, 5, 7]);
}

#[test]
fn bursts_after_idle_service_keep_the_long_term_dispatch_limit() {
    let mut q = RunQueue::new();
    for tid in 1..=8 {
        q.enqueue(tid, 100);
    }
    let mut workers = [0; 8];
    let mut advanced = 0;
    for step in 0..6000 {
        if step >= 16 {
            // Constant arrivals after a quiet period. Each request can
            // also be withdrawn before the dispatcher reaches it.
            advanced += usize::from(q.enqueue_wake(step + 100, 100, true));
            if step >= 24 {
                q.remove(step + 100 - 8);
            }
            // Each reservation costs three turns. The budget ranges
            // from two saved turns to six owed, a span of eight.
            assert!(advanced * 3 <= (step - 16) as usize + 8);
        }
        let (p, off, ()) = q.find_candidate(|_| Some(())).unwrap();
        let tid = q.take_candidate(p, off).unwrap();
        q.record_dispatch(p);
        if tid <= 8 {
            workers[tid as usize - 1] += 1;
            q.enqueue(tid, 100);
        }
    }
    assert!(workers.iter().all(|&n| n >= 450), "{workers:?}");
}

#[test]
fn lower_normal_workers_eventually_run_even_when_two_hot_peers_alternate() {
    let mut q = RunQueue::new();
    for priority in 98..=101 {
        q.enqueue(priority, priority as u8);
    }
    q.enqueue(1, 102);
    q.enqueue(2, 102);
    let mut counts = [0; 103];
    // One turn in 16 is reserved, for five classes in rotation.
    for _ in 0..320 {
        let (p, off, tid) = q.find_candidate(Some).unwrap();
        assert_eq!(q.take_candidate(p, off), Some(tid));
        counts[p] += 1;
        q.record_dispatch(p);
        q.enqueue(tid, p as u8);
    }
    assert!(counts[98..102].iter().all(|&n| n >= 4));
    assert!(counts[102] >= 300);
}

#[test]
fn normal_rotation_respects_higher_priorities_and_skips_ineligible_contexts() {
    let mut q = RunQueue::new();
    for priority in 98..=102 {
        q.enqueue(priority, priority as u8);
    }
    for _ in 0..15 {
        q.record_dispatch(100);
    }
    q.enqueue(777, 115);
    assert_eq!(q.find_candidate(Some), Some((115, 0, 777)));
    // An ineligible real-time context cannot cancel a lower-class turn.
    assert_eq!(
        q.find_candidate(|tid| (tid != 777).then_some(tid)),
        Some((98, 0, 98))
    );
    q.remove(777);
    assert_eq!(
        q.find_candidate(|tid| (tid != 98).then_some(tid)),
        Some((102, 0, 102))
    );
    assert_eq!(q.find_candidate(Some), Some((98, 0, 98)));
    let mut seen = Vec::new();
    q.find_candidate::<()>(|tid| {
        seen.push(tid);
        None
    });
    seen.sort();
    assert_eq!(seen, [98, 99, 100, 101, 102]);
}

#[test]
fn interactive_wakes_cannot_take_every_lower_priority_dispatch() {
    let mut q = RunQueue::new();
    q.enqueue(1, 100);
    q.enqueue(2, 101);
    q.enqueue(3, 101);
    q.enqueue_wake(4, 100, true);
    for _ in 0..256 {
        let (p, off, tid) = q.find_candidate(Some).unwrap();
        assert_eq!(q.take_candidate(p, off), Some(tid));
        q.record_dispatch(p);
        if tid == 1 {
            return;
        }
        if tid == 4 {
            q.enqueue_wake(4, 100, true);
        } else {
            q.enqueue(tid, p as u8);
        }
    }
    panic!("worker starved by repeated display wakes");
}
