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
