//! A thread that runs only while there is something to do, so that the window
//! never waits and an idle game does not wake the processor.

use anyos_std::lock::Lock;
use anyos_std::process::Thread;
use core::sync::atomic::{AtomicBool, Ordering};

struct Kept(Thread);
// Only the owner of the lock touches the handle.
unsafe impl Send for Kept {}

pub struct Worker {
    name: &'static str,
    /// Calls [`Worker::run`] of this worker.
    entry: fn(),
    running: AtomicBool,
    last: Lock<Option<Kept>>,
}

impl Worker {
    pub const fn new(name: &'static str, entry: fn()) -> Self {
        Self { name, entry, running: AtomicBool::new(false), last: Lock::new(None) }
    }

    /// There is work. False if there can be no thread: do it yourself then.
    pub fn wake(&self) -> bool {
        if self.running.swap(true, Ordering::AcqRel) {
            return true;
        }
        self.last.with(|last| {
            // It has ended, and gives its stack back here.
            *last = None;
            *last = Thread::spawn_with_stack(self.entry, 256 * 1024, self.name).ok().map(Kept);
            let runs = last.is_some();
            if !runs {
                self.running.store(false, Ordering::Release);
            }
            runs
        })
    }

    pub fn runs(&self) -> bool {
        self.running.load(Ordering::Acquire)
    }

    /// `step` does one piece of work, `open` says whether there is another one.
    pub fn run(&self, open: impl Fn() -> bool, mut step: impl FnMut()) {
        loop {
            while open() {
                step();
            }
            self.running.store(false, Ordering::Release);
            // Work that came in just now found the thread still running.
            if !open() || self.running.swap(true, Ordering::AcqRel) {
                return;
            }
        }
    }
}
