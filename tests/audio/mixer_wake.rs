// SPDX-License-Identifier: MIT
//! rustc --edition 2021 --test tests/audio/mixer_wake.rs -o build/audio-mixer-wake-test
//! The mixer sleeps without a time limit. A program can crash at any point
//! with interrupts on. If that happens between taking the sleeper and waking
//! it, no later write wakes it and all sound stays silent.
#![allow(dead_code)]
extern crate alloc;

mod sync {
    pub mod spinlock {
        use std::cell::Cell;
        use std::ops::{Deref, DerefMut};
        use std::sync::{Mutex, MutexGuard};
        thread_local! { static HELD: Cell<u32> = const { Cell::new(0) }; }
        /// Whether the calling thread holds a lock, so has interrupts off.
        pub fn held() -> bool { HELD.get() != 0 }
        pub struct Spinlock<T>(Mutex<T>);
        pub struct Guard<'a, T>(MutexGuard<'a, T>);
        impl<T> Spinlock<T> {
            pub const fn new(data: T) -> Self { Self(Mutex::new(data)) }
            pub fn lock(&self) -> Guard<'_, T> {
                HELD.set(HELD.get() + 1);
                Guard(self.0.lock().unwrap())
            }
        }
        impl<T> Drop for Guard<'_, T> {
            fn drop(&mut self) { HELD.set(HELD.get() - 1); }
        }
        impl<T> Deref for Guard<'_, T> {
            type Target = T;
            fn deref(&self) -> &T { &self.0 }
        }
        impl<T> DerefMut for Guard<'_, T> {
            fn deref_mut(&mut self) -> &mut T { &mut self.0 }
        }
    }
}

mod arch {
    pub mod x86 {
        pub mod pit {
            pub const TICK_HZ: u32 = 1000;
            pub fn get_ticks() -> u32 { 0 }
        }
    }
}

mod task {
    pub mod scheduler {
        use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
        pub static WOKEN: AtomicU32 = AtomicU32::new(0);
        pub static ASLEEP: AtomicBool = AtomicBool::new(false);
        pub fn process_leader_tid() -> u32 { 7 }
        pub fn current_tid() -> u32 { 9 }
        pub fn current_thread_uid() -> u16 { 1 }
        pub fn prepare_to_block_current() {}
        /// The mixer sleeps for good here, as after a lost wake.
        pub fn schedule() {
            assert!(!crate::sync::spinlock::held());
            ASLEEP.store(true, Ordering::Release);
            loop { std::thread::park(); }
        }
        pub fn sleep_until(_: u32) {}
        pub fn wake_thread(tid: u32) {
            assert_eq!(tid, current_tid());
            assert!(crate::sync::spinlock::held(), "a crash here leaves the mixer asleep");
            WOKEN.fetch_add(1, Ordering::Relaxed);
        }
    }
}

// What `drivers::audio` offers the mixer.
use sync::spinlock::Spinlock;
pub trait AudioDriver: Send {
    fn usb_port(&self) -> Option<u8> { None }
    fn write_pcm(&mut self, data: &[u8]) -> usize;
    fn queued_frames(&self) -> usize { 0 }
    fn stop(&mut self);
}
pub static AUDIO: Spinlock<Option<Box<dyn AudioDriver>>> = Spinlock::new(None);
pub fn with_audio<R>(f: impl FnOnce(&mut Box<dyn AudioDriver>) -> R) -> Option<R> {
    AUDIO.lock().as_mut().map(f)
}
pub fn is_available() -> bool { true }
pub fn stop() {}

#[path = "../../kernel/src/drivers/audio/mixer.rs"]
mod mixer;

#[test]
fn a_write_takes_and_wakes_the_mixer_in_one_step() {
    use std::sync::atomic::Ordering::{Acquire, Relaxed};
    use task::scheduler::{ASLEEP, WOKEN};
    std::thread::spawn(|| mixer::worker());
    while !ASLEEP.load(Acquire) {
        std::thread::yield_now();
    }
    assert_eq!(mixer::write(&[1; 3]), 0);
    assert_eq!(WOKEN.load(Relaxed), 0, "nothing to play yet");
    assert_eq!(mixer::write(&[1; 8]), 8);
    assert_eq!(mixer::write(&[1; 8]), 8);
    assert_eq!(WOKEN.load(Relaxed), 1);
}
