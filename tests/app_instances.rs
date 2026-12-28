//! rustc --edition 2021 --test tests/app_instances.rs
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
        pub fn sleep_for_lock(_: usize, taken: impl Fn() -> bool) {
            while taken() {
                std::thread::yield_now();
            }
        }
        pub fn released(_: u32, _: usize) {}
    }
}
mod arch {
    pub mod hal {
        /// Milliseconds, like the clock of the kernel.
        pub fn timer_current_ticks() -> u64 {
            static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
            START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
        }
    }
}
#[path = "../kernel/src/syscall/handlers/process/instances.rs"]
mod instances;

fn exact(name: &str) -> instances::Key {
    instances::Key::new(name.into(), None)
}

#[test]
fn exfat_aliases_share_admission_only_inside_the_same_volume() {
    let volume = |name: &str| instances::Key::new(name.into(), Some(4));
    let registry = instances::Registry::new();
    registry
        .reserve(5, volume("/USB/Store.app"), |_, _| true)
        .unwrap()
        .publish(9);
    assert_eq!(
        registry
            .reserve(5, volume("/USB/store.app"), |_, _| true)
            .err(),
        Some(9)
    );
    assert_ne!(volume("/USB/Store.app"), volume("/usb/store.app"));
    assert_ne!(exact("/USB/Store.app"), exact("/USB/store.app"));
    assert_ne!(
        exact("/usb/store.app"),
        instances::Key::new("/USB/Store.app".into(), Some(0))
    );
}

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
                    match registry.reserve(uid, exact("Store.app"), |_, _| true) {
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
    let reserve = |name: &str| registry.reserve(5, exact(name), |_, _| true).unwrap();
    drop(reserve("Store.app"));
    reserve("Store.app").publish(42);
    reserve("Monitor.app").publish(43);
    registry
        .reserve(5, exact("Store.app"), |tid, _| tid != 42)
        .unwrap()
        .publish(44);
    registry
        .reserve(5, exact("Store.app"), |tid, uid| tid != 44 || uid == 6)
        .unwrap()
        .publish(45);
    assert_eq!(
        registry.reserve(5, exact("Monitor.app"), |_, _| true).err(),
        Some(43)
    );
}
