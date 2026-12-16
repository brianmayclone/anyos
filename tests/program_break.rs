//! rustc --edition 2021 --test tests/program_break.rs -o build/program-break-test
//! Exercise the production ownership table and ABI handling. Model scheduler
//! state in userspace so the killed-owner window is deterministic.
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::SeqCst};

mod arch {
    pub mod hal {
        pub const MAX_CPUS: usize = 64;
    }
}

mod sync {
    pub mod spinlock {
        pub struct Spinlock<T>(std::sync::Mutex<T>);
        impl<T> Spinlock<T> {
            pub const fn new(t: T) -> Self {
                Self(std::sync::Mutex::new(t))
            }
            pub fn lock(&self) -> std::sync::MutexGuard<'_, T> {
                self.0.lock().unwrap()
            }
        }
    }
}

mod task {
    pub mod scheduler {
        use super::super::*;
        use std::cell::Cell;
        thread_local! { static CURRENT: Cell<(u32,u64)> = const { Cell::new((0,0)) }; }
        pub struct Pd(u64);
        impl Pd {
            pub fn as_u64(&self) -> u64 {
                self.0
            }
        }
        pub static ACTIVE: AtomicU32 = AtomicU32::new(0);
        pub static LINUX_WAITING: AtomicU32 = AtomicU32::new(0);
        pub static RETRIES: AtomicU32 = AtomicU32::new(0);
        pub static BREAKS: [AtomicU64; 32] = [const { AtomicU64::new(0x10000) }; 32];
        pub fn enter(tid: u32, pd: u64) {
            CURRENT.set((tid, pd));
        }
        pub fn current_exit_info() -> (u32, Option<Pd>, bool) {
            let (tid, pd) = CURRENT.get();
            (tid, Some(Pd(pd)), false)
        }
        pub fn current_thread_brk() -> u64 {
            BREAKS[(CURRENT.get().1 >> 12) as usize].load(SeqCst)
        }
        pub fn thread_exists(tid: u32) -> bool {
            tid != 104
        }
        pub fn per_cpu_current_tid(cpu: usize) -> u32 {
            if cpu == 63 {
                ACTIVE.load(SeqCst)
            } else {
                0
            }
        }
        pub fn contention_backoff(attempts: &mut u32) {
            *attempts += 1;
            if CURRENT.get().0 == 103 {
                LINUX_WAITING.fetch_add(1, SeqCst);
            }
            if CURRENT.get().0 == 105 {
                RETRIES.fetch_add(1, SeqCst);
            }
            std::thread::yield_now()
        }
    }
}

mod guarded {
    include!("../kernel/src/syscall/handlers/process/break_guard.rs");
    pub(super) fn abandon() {
        std::mem::forget(Guard::acquire().unwrap());
    }
}
use guarded::{update, Request::*};
use task::scheduler::*;

#[test]
fn parallel_growth_claims_each_byte_once() {
    let mut threads = Vec::new();
    for tid in 1..=8 {
        threads.push(std::thread::spawn(move || {
            enter(tid, 0x1000);
            let mut grants = Vec::new();
            for _ in 0..512 {
                grants.push(update(Increment(4096), |old, delta| {
                    std::thread::yield_now();
                    BREAKS[1].store(old + delta as u64, SeqCst);
                    old
                }));
            }
            grants
        }));
    }
    let mut grants: Vec<_> = threads
        .into_iter()
        .flat_map(|t| t.join().unwrap())
        .collect();
    grants.sort_unstable();
    for (i, grant) in grants.iter().enumerate() {
        assert_eq!(*grant, 0x10000 + 4096 * i as u64);
    }
}

#[test]
fn linux_delta_is_computed_after_the_prior_native_growth() {
    use std::sync::mpsc::channel;
    let (active, started) = channel();
    let (release, proceed) = channel();
    let native = std::thread::spawn(move || {
        enter(101, 0x2000);
        update(Increment(4096), |old, delta| {
            active.send(()).unwrap();
            proceed.recv().unwrap();
            BREAKS[2].store(old + delta as u64, SeqCst);
            old
        })
    });
    started.recv().unwrap();
    // An independent address space must progress even with a paused owner.
    enter(102, 0x3000);
    assert_eq!(update(Absolute(0), |_, _| panic!()), 0x10000);
    let absolute = std::thread::spawn(|| {
        enter(103, 0x2000);
        update(Absolute(0x13000), |old, delta| {
            assert_eq!(old, 0x11000);
            assert_eq!(delta, 8192);
            BREAKS[2].store(old + delta as u64, SeqCst);
            old
        })
    });
    while LINUX_WAITING.load(SeqCst) == 0 {
        assert!(!absolute.is_finished());
        std::thread::yield_now();
    }
    release.send(()).unwrap();
    assert_eq!(native.join().unwrap(), 0x10000);
    assert_eq!(absolute.join().unwrap(), 0x13000);
}

#[test]
fn abandoned_owner_is_not_reclaimed_while_still_on_cpu() {
    enter(104, 0x4000);
    ACTIVE.store(104, SeqCst);
    guarded::abandon();
    let contender = std::thread::spawn(|| {
        enter(105, 0x4000);
        update(Increment(0), |old, _| old)
    });
    while RETRIES.load(SeqCst) < 3 {
        assert!(!contender.is_finished());
        std::thread::yield_now();
    }
    ACTIVE.store(0, SeqCst);
    assert_eq!(contender.join().unwrap(), 0x10000);
}

#[test]
fn abi_errors_release_the_guard_and_never_wrap() {
    enter(106, 0x5000);
    assert_eq!(update(Increment(-1), |_, _| u64::MAX), u64::MAX);
    assert_eq!(
        update(Absolute(0x8000), |_, d| {
            assert_eq!(d, -32768);
            u64::MAX
        }),
        0x10000
    );
    assert_eq!(update(Absolute(u64::MAX), |_, _| panic!()), 0x10000);
    assert_eq!(update(Absolute(0), |_, _| panic!()), 0x10000);
    enter(0, 0);
    assert_eq!(update(Increment(4096), |_, _| panic!()), u64::MAX);
    assert_eq!(update(Absolute(4096), |_, _| panic!()), 0);
}
