// SPDX-License-Identifier: MIT
//! Host-side Win64 ABI calls with a per-test scheduler and thread object.
extern crate alloc;
use core::{cell::Cell, ptr::null_mut};
thread_local! {
    /// Each test is a thread of its own.
    static ME: u32 = { static NEXT: AtomicU32 = AtomicU32::new(42); NEXT.fetch_add(1, Ordering::Relaxed) };
    static OWNER: Cell<Option<u64>> = const { Cell::new(Some(0x1234)) };
    static LEVEL: Cell<u8> = const { Cell::new(0) };
}
use std::sync::atomic::{AtomicU32, Ordering};
mod sync {
    pub mod spinlock {
        pub struct Spinlock<T>(std::sync::Mutex<T>);
        impl<T> Spinlock<T> {
            pub const fn new(value: T) -> Self { Self(std::sync::Mutex::new(value)) }
            pub fn lock(&self) -> std::sync::MutexGuard<'_, T> { self.0.lock().unwrap_or_else(|e| e.into_inner()) }
        }
    }
}
// No call to change a priority: the driver's wish must not get to the scheduler.
mod task {
    pub mod scheduler {
        pub fn current_tid() -> u32 {
            crate::ME.with(|me| *me)
        }
    }
}
#[path = "../../../drivers/nt/context"]
mod context {
    use super::AtomicU32;

    #[path = "critical.rs"]
    pub mod critical;

    pub struct Context {
        critical: AtomicU32,
    }
    thread_local! {
        static CURRENT: &'static Context = Box::leak(Box::new(Context { critical: AtomicU32::new(0) }));
    }
    pub fn current() -> Option<&'static Context> {
        CURRENT.with(|ctx| Some(*ctx))
    }
    pub fn irql() -> u8 {
        crate::LEVEL.get()
    }
}
mod kernel {
    pub fn own_thread(tid: u32) -> Option<u64> {
        // Threads of other tests go on.
        if tid == crate::task::scheduler::current_tid() { crate::OWNER.get() } else { Some(0x1234) }
    }
}
#[path = "../../../drivers/nt/wddm"]
mod wddm {
    use super::*;
    #[path = "threads.rs"]
    mod threads;
    use threads::{priority, query, set};
    const ME: u64 = u64::MAX - 1;
    fn change(h: u64, class: u32, value: i32) -> u32 {
        unsafe { set(h, class, (&value as *const i32).cast(), 4) }
    }
    #[test]
    fn special_apcs_follow_irql() {
        for level in [0, 1, 2, 1, 0] {
            LEVEL.set(level);
            assert_eq!(threads::apcs_disabled(), u8::from(level != 0));
        }
    }

    #[test]
    fn critical_regions_nest_without_underflow_or_changing_special_apcs() {
        use context::critical::{disabled, enter, leave};
        for level in [0, 1, 2, 0] {
            LEVEL.set(level);
            let check = |nested| {
                assert_eq!(disabled(), nested);
                assert_eq!(context::irql(), level);
                assert_eq!(threads::apcs_disabled(), u8::from(level != 0));
            };
            check(0);
            leave();
            check(0);
            enter();
            enter();
            check(1);
            leave();
            check(1);
            leave();
            check(0);
        }
    }

    #[test]
    fn critical_region_depth_is_local_to_each_thread() {
        use context::critical::{disabled, enter, leave};
        enter();
        std::thread::spawn(|| {
            assert_eq!(disabled(), 0);
            enter();
            assert_eq!(disabled(), 1);
            leave();
            assert_eq!(disabled(), 0);
        }).join().unwrap();
        assert_eq!(disabled(), 1);
        leave();
        assert_eq!(disabled(), 0);
    }

    #[test]
    fn basic_information_and_priority() {
        let mut result = [0xa5; 50];
        let mut needed = 0;
        for (class, value, rank) in [(1, 7, 7), (2, -2, 6), (2, 0, 8), (1, 1, 1), (1, 31, 31), (2, 2, 10), (1, 8, 8)] {
            assert_eq!(change(0x1234, class, value), 0);
            assert_eq!(priority(0x1234) as u64, rank);
            unsafe {
                let at = result.as_mut_ptr().add(1);
                assert_eq!(query(ME, 0, at, 48, &mut needed), 0);
                assert_eq!(needed, 48);
                assert_eq!(
                    at.cast::<[u64; 6]>().read_unaligned(),
                    [0x103, 0, 4, crate::ME.with(|me| *me).into(), 1, rank | rank << 32]
                );
            }
            assert_eq!((result[0], result[49]), (0xa5, 0xa5));
        }
    }
    #[test]
    fn no_foreign_thread() {
        for value in [i32::MIN, 0, 32, i32::MAX] {
            assert_eq!(change(ME, 1, value), 0xc000000d);
        }
        for handle in [0, crate::ME.with(|me| *me).into(), 0x1235, u64::MAX] {
            assert_eq!(change(handle, 1, 5), 0xc0000008);
            assert_eq!(
                unsafe { query(handle, 0, null_mut(), 48, null_mut()) },
                0xc0000008
            );
        }
        for value in [-3, 3] {
            assert_eq!(change(ME, 2, value), 0xc00000bb);
        }
        LEVEL.set(2);
        assert_eq!(threads::change_priority(0x1234, 3), 0);
        assert_eq!(threads::priority(0x1234), 0);
        assert_eq!(change(ME, 1, 7), 0xc0000184);
        LEVEL.set(0);
        OWNER.set(None);
        assert_eq!(change(ME, 1, 7), 0xc0000022);
        OWNER.set(Some(0x1234));
        assert_eq!(priority(0x1234), 8);
    }
    #[test]
    fn lengths_and_classes() {
        let mut result = [0xcc; 50];
        let mut needed = 0;
        unsafe {
            for bytes in [0, 47, 49] {
                assert_eq!(
                    query(0x1234, 0, result.as_mut_ptr(), bytes, &mut needed),
                    0xc0000004
                );
                assert_eq!(needed, 48);
            }
            assert_eq!(query(ME, 0, null_mut(), 48, null_mut()), 0xc000000d);
            assert_eq!(
                query(ME, 9, result.as_mut_ptr(), 48, null_mut()),
                0xc00000bb
            );
            assert_eq!(set(ME, 1, core::ptr::null(), 3), 0xc0000004);
            assert_eq!(set(ME, 1, core::ptr::null(), 4), 0xc000000d);
        }
        assert_eq!(change(ME, 9, 0), 0xc00000bb);
        assert_eq!(result, [0xcc; 50]);
        assert_eq!(priority(0x1234), 8);
    }

    #[test]
    fn ke_priority_tracks_the_same_driver_thread() {
        use threads::change_priority;
        assert_eq!(change_priority(ME, 4), 0);
        assert_eq!(change_priority(0x5678, 4), 0);
        assert_eq!(priority(0x1234), 8);
        assert_eq!(change_priority(0x1234, 5), 8);
        assert_eq!(priority(0x1234), 5);
        assert_eq!(change_priority(0x1234, 16), 5);
        assert_eq!(change_priority(0x1234, 0), 16);
        assert_eq!(priority(0x1234), 16);
        assert_eq!(change(ME, 1, 7), 0);
        assert_eq!(change_priority(0x1234, 3), 7);
        // A new thread with the same number starts afresh.
        OWNER.set(Some(0x5678));
        assert_eq!(priority(0x5678), 8);
        OWNER.set(None);
        assert_eq!(priority(0x1234), 0);
        assert_eq!(change_priority(0x1234, 1), 0);
    }
}
