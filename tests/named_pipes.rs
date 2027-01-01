//! rustc --edition 2021 --test tests/named_pipes.rs -o build/named-pipes
//! Model interleavings between checking the inline buffer and a larger read.
#![allow(dead_code)]
extern crate alloc;

mod sync {
    pub mod spinlock {
        use std::ops::{Deref, DerefMut};
        use std::sync::{Mutex, MutexGuard};
        use std::thread::{current, ThreadId};
        pub struct Spinlock<T> {
            data: Mutex<T>,
            holder: Mutex<Option<ThreadId>>,
        }
        pub struct Guard<'a, T> {
            data: MutexGuard<'a, T>,
            holder: &'a Mutex<Option<ThreadId>>,
        }
        impl<T> Spinlock<T> {
            pub const fn new(data: T) -> Self {
                Self { data: Mutex::new(data), holder: Mutex::new(None) }
            }
            pub fn lock(&self) -> Guard<'_, T> {
                let data = self.data.lock().unwrap();
                *self.holder.lock().unwrap() = Some(current().id());
                Guard { data, holder: &self.holder }
            }
            /// Whether the calling thread holds the lock. The tests share it
            /// and run at the same time, and another one may hold it.
            pub fn is_locked(&self) -> bool {
                *self.holder.lock().unwrap() == Some(current().id())
            }
        }
        impl<T> Drop for Guard<'_, T> {
            fn drop(&mut self) {
                *self.holder.lock().unwrap() = None;
            }
        }
        impl<T> Deref for Guard<'_, T> {
            type Target = T;
            fn deref(&self) -> &T { &self.data }
        }
        impl<T> DerefMut for Guard<'_, T> {
            fn deref_mut(&mut self) -> &mut T { &mut self.data }
        }
    }
}

mod arch {
    pub mod hal {
        pub fn timer_current_ticks() -> u32 {
            0
        }
    }
}

// Deliver a write in the precise gap between blocking and scheduling.
// This also checks that notification happens outside the pipe lock.
mod task {
    pub mod scheduler {
        use std::cell::Cell;
        thread_local! {
            static TARGET: Cell<Option<u32>> = const { Cell::new(None) };
            static BLOCKED: Cell<bool> = const { Cell::new(false) };
        }
        pub fn write_on_schedule(id: u32) {
            TARGET.set(Some(id));
        }
        pub fn current_tid() -> u32 { 7 }
        /// No service of the system, so its pipes have no guard here.
        pub fn current_system_image() -> u32 { 0 }
        pub struct Process {
            pub leader: u32,
        }
        pub fn process_of(tid: u32) -> Option<Process> {
            Some(Process { leader: tid })
        }
        pub fn user_retirement_requested() -> bool { false }
        pub fn sleep_until(_: u32) {}
        pub fn current_thread_stdout_pipe() -> u32 { 0 }
        pub fn prepare_to_block_current() {
            assert!(crate::pipe::is_pipe_locked());
            assert!(!BLOCKED.replace(true));
        }
        pub fn schedule() {
            assert!(BLOCKED.get());
            assert!(!crate::pipe::is_pipe_locked());
            assert_eq!(crate::pipe::write(TARGET.take().unwrap(), b"x"), 1);
            assert!(!BLOCKED.get());
        }
        pub fn wake_thread(tid: u32) {
            assert_eq!(tid, current_tid());
            // Off the list and awake in one step, see `wake_readers`.
            assert!(crate::pipe::is_pipe_locked());
            assert!(BLOCKED.replace(false));
        }
    }
}

mod ipc {
    pub mod pty {
        pub fn input_closed(_: u32) {}
        pub fn notify_input_pipe_written(_: u32) {
            assert!(!crate::pipe::is_pipe_locked());
        }
    }
}

#[path = "../kernel/src/ipc/pipe.rs"]
mod pipe;

#[test]
fn retry_preserves_bytes_and_checks_current_pipe_identity() {
    let id = pipe::create("commands");
    let mut scratch = [0xaa; 4];
    let mut larger = [0; 20];
    assert_eq!(pipe::read_if_fits(id, &mut scratch, 20), Some(0));
    assert_eq!(pipe::write(id, b"reply"), 5);
    assert_eq!(pipe::read_if_fits(id, &mut scratch, 20), None);
    assert_eq!(scratch, [0xaa; 4]);
    // Another reader wins, then a different message arrives. Read the
    // current contents up to the caller's limit, even if they grew.
    assert_eq!(pipe::read(id, &mut larger), 5);
    assert_eq!(&larger[..5], b"reply");
    assert_eq!(pipe::write(id, b"another line"), 12);
    assert_eq!(pipe::read(id, &mut larger), 12);
    assert_eq!(&larger[..12], b"another line");

    assert_eq!(pipe::write(id, b"abcdefgh"), 8);
    assert_eq!(pipe::read_if_fits(id, &mut scratch, 2), Some(2));
    assert_eq!(&scratch, b"ab\xaa\xaa");
    assert_eq!(pipe::read_if_fits(id, &mut scratch, 20), None);
    pipe::clear(id);
    assert_eq!(pipe::read(id, &mut larger), 0);

    assert_eq!(pipe::write(id, b"old message"), 11);
    assert_eq!(pipe::read_if_fits(id, &mut scratch, 20), None);
    let replacement = pipe::create("commands");
    assert_eq!(pipe::write(replacement, b"new"), 3);
    assert_eq!(pipe::read(id, &mut larger), u32::MAX);
    assert_eq!(pipe::read_if_fits(id, &mut scratch, 20), Some(u32::MAX));
    assert_eq!(pipe::read_if_fits(replacement, &mut scratch, 20), Some(3));
    assert_eq!(&scratch[..3], b"new");
    task::scheduler::write_on_schedule(replacement);
    assert_eq!(pipe::wait_readable(replacement), 1);
    assert_eq!(pipe::read(replacement, &mut scratch), 1);
    assert_eq!(scratch[0], b'x');
    pipe::close(replacement);
    assert_eq!(pipe::wait_readable(replacement), u32::MAX);
}

#[test]
fn a_writer_learns_that_its_reader_has_ended() {
    let id = pipe::create("unread");
    assert!(pipe::write_all(id, b"text", false));
    pipe::set_reader_gone(id);
    assert!(!pipe::write_all(id, b"text", false));
    pipe::close(id);
    assert!(pipe::write_all(id, b"text", false), "output outlives a closed terminal");
    assert!(!pipe::write_all(pipe::UNREAD, b"text", false));
}
