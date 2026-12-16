//! rustc --edition 2021 --test tests/thread_cleanup.rs -o build/thread_cleanup && build/thread_cleanup
//! Exercise the kernel's per-thread exit work with a host scheduler mutex.
use std::sync::Mutex;
mod arch {
    pub mod hal {
        pub const MAX_CPUS: usize = 64;
    }
}

#[path = "../kernel/src/task/cleanup.rs"]
mod cleanup;
use cleanup::{Cleanup, Drain, PendingCleanup};

struct Thread {
    tid: u32,
    cleanup: PendingCleanup,
}

fn request(tid: u32) -> Cleanup {
    if tid % 3 == 0 {
        Cleanup::Resources
    } else {
        Cleanup::Exit {
            retire: None,
            code: tid ^ 0x55,
            abi_tag: tid % 4,
        }
    }
}

#[test]
fn burst_and_requests_during_drain() {
    const N: usize = 4096;
    // Include room for an arriving thread without reallocating under the lock.
    let mut records = Vec::with_capacity(N + 3);
    records.extend((0..N + 2).map(|i| Thread {
        tid: i as u32 + 1,
        cleanup: PendingCleanup::default(),
    }));
    let scheduler = Mutex::new(records);
    assert!(Drain::begin().is_none());
    std::thread::scope(|s| {
        for cpu in 0..64 {
            let scheduler = &scheduler;
            s.spawn(move || {
                for idx in (1 + cpu..=N).step_by(64) {
                    let mut threads = scheduler.lock().unwrap();
                    let t = &mut threads[idx];
                    t.cleanup.request(Cleanup::Resources);
                    t.cleanup.request(request(t.tid));
                    // A second fault in the same process must neither erase
                    // the original status nor enqueue a second notification.
                    t.cleanup.request(Cleanup::Resources);
                }
            });
        }
    });
    let mut drain = Drain::begin().expect("pending after fault burst");
    let mut seen = vec![false; N + 3];
    let mut batches = 0;
    while !drain.done() {
        let batch = {
            let mut threads = scheduler.lock().unwrap();
            drain.take_batch(&mut threads, |t| (t.tid, &mut t.cleanup))
        };
        if batches == 0 {
            let mut threads = scheduler.lock().unwrap();
            assert!(
                threads[N].cleanup.is_pending(),
                "late records must survive reaping"
            );
            // New requests behind and ahead of the cursor. Only the latter
            // can be picked up during this pass.
            threads[0].cleanup.request(request(1));
            threads[N + 1].cleanup.request(request(N as u32 + 2));
            let mut appended = PendingCleanup::default();
            appended.request(request(N as u32 + 3));
            threads.push(Thread {
                tid: N as u32 + 3,
                cleanup: appended,
            });
        }
        for (tid, work) in batch.into_iter().flatten() {
            assert_eq!(work, request(tid));
            assert!(!std::mem::replace(&mut seen[tid as usize - 1], true));
        }
        batches += 1;
    }
    assert!(batches > 1);
    assert!(!seen[0] && !seen[N + 2]);
    assert!(seen[1..N + 2].iter().all(|v| *v));
    let mut drain = Drain::begin().expect("rearmed for late exits");
    let mut threads = scheduler.lock().unwrap();
    let batch = drain.take_batch(&mut threads, |t| (t.tid, &mut t.cleanup));
    for (tid, work) in batch.into_iter().flatten() {
        assert_eq!(work, request(tid));
        assert!(!std::mem::replace(&mut seen[tid as usize - 1], true));
    }
    assert!(drain.done());
    assert!(seen.iter().all(|v| *v));
    assert!(threads.iter().all(|t| !t.cleanup.is_pending()));
    assert!(Drain::begin().is_none());

    // Reuse drained slots and finish exactly at, before and after the
    // transfer buffer size and the old queue limit.
    for n in [1, 31, 32, 33, 127, 128, 129, 512] {
        let group = &mut threads[..n];
        for t in group.iter_mut() {
            t.cleanup.request(Cleanup::Exit {
                retire: None,
                code: 9,
                abi_tag: 1,
            });
            t.cleanup.request(Cleanup::Exit {
                retire: None,
                code: 10,
                abi_tag: 2,
            });
        }
        let mut drain = Drain::begin().unwrap();
        let mut expected = 1;
        while !drain.done() {
            let batch = drain.take_batch(group, |t| (t.tid, &mut t.cleanup));
            for (tid, work) in batch.into_iter().flatten() {
                assert_eq!(tid, expected);
                assert_eq!(
                    work,
                    Cleanup::Exit {
                        retire: None,
                        code: 9,
                        abi_tag: 1
                    }
                );
                expected += 1;
            }
        }
        assert_eq!(expected as usize, n + 1);
        assert!(Drain::begin().is_none());
    }

    let group = &mut threads[..64];
    let mut tickets = Vec::new();
    for (cpu, t) in group.iter_mut().enumerate() {
        let retire = cleanup::Retirement::begin(cpu, (cpu as u64 + 1) << 12);
        tickets.push(retire);
        t.cleanup.request(Cleanup::Exit {
            code: 139,
            abi_tag: 0,
            retire: Some(retire),
        });
        // A later cascade must leave the outstanding retirement intact.
        t.cleanup.request(Cleanup::Cascade { destroy: None });
    }
    let mut pass = Drain::begin().unwrap();
    assert!(pass
        .take_batch(group, |t| (t.tid, &mut t.cleanup))
        .iter()
        .all(Option::is_none));
    assert!(pass.done());
    for first in [0, 1] {
        for ticket in tickets.iter().copied().skip(first).step_by(2) {
            ticket.switched();
        }
        let mut pass = Drain::begin().unwrap();
        let mut collected = 0;
        while !pass.done() {
            for (tid, job) in pass
                .take_batch(group, |t| (t.tid, &mut t.cleanup))
                .into_iter()
                .flatten()
            {
                let Cleanup::Exit {
                    retire: Some(ticket),
                    ..
                } = job
                else {
                    panic!()
                };
                assert_eq!(ticket.pd, (tid as u64) << 12);
                assert_eq!((tid as usize - 1) % 2, first);
                collected += 1;
            }
        }
        assert_eq!(collected, 32);
    }
    assert!(Drain::begin().is_none());
}
