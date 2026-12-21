//! Host exercise of kernel bundle admission using the real yielding mutex.
extern crate alloc;
#[allow(dead_code)]
#[path = "../kernel/src/sync/mutex.rs"]
pub mod mutex;
mod sync {
    pub use crate::mutex;
}
mod task {
    pub mod scheduler {
        use std::sync::atomic::{AtomicU32, Ordering};
        pub fn pinned_current_tid() -> u32 {
            static NEXT: AtomicU32 = AtomicU32::new(1);
            thread_local! { static TID: u32 = NEXT.fetch_add(1, Ordering::Relaxed); }
            TID.with(|tid| *tid)
        }
        pub fn contention_backoff(_: &mut u32) {
            std::thread::yield_now();
        }
    }
}
#[path = "../kernel/src/syscall/handlers/process/instances.rs"]
mod instances;

#[test]
fn simultaneous_launches_publish_once_per_user() {
    let registry = instances::Registry::new();
    let barrier = std::sync::Barrier::new(16);
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..16)
            .map(|i| {
                let uid = 10 + i % 2;
                let (registry, barrier) = (&registry, &barrier);
                scope.spawn(move || {
                    barrier.wait();
                    match registry.reserve(uid, "Store.app".into(), |_, _| true) {
                        Ok(slot) => {
                            std::thread::yield_now();
                            slot.publish(100 + u32::from(uid));
                            1
                        }
                        Err(tid) => {
                            assert_eq!(tid, 100 + u32::from(uid));
                            0
                        }
                    }
                })
            })
            .collect();
        assert_eq!(
            workers.into_iter().map(|w| w.join().unwrap()).sum::<u32>(),
            2
        );
    });
}

#[test]
fn failure_exit_owner_change_and_distinct_bundles() {
    let registry = instances::Registry::new();
    let reserve = |name: &str| registry.reserve(5, name.into(), |_, _| true).unwrap();
    drop(reserve("Store.app"));
    reserve("Store.app").publish(42);
    reserve("Monitor.app").publish(43);
    registry
        .reserve(5, "Store.app".into(), |tid, _| tid != 42)
        .unwrap()
        .publish(44);
    registry
        .reserve(5, "Store.app".into(), |tid, uid| tid != 44 || uid == 6)
        .unwrap()
        .publish(45);
    assert_eq!(
        registry.reserve(5, "Monitor.app".into(), |_, _| true).err(),
        Some(43)
    );
}
