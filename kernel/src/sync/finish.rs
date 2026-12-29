//! Work that has to come to its end, also if the program that asked for it is
//! ended meanwhile.
//!
//! A native thread that is ended from outside never runs again, also in the
//! middle of a system call, and nothing that it holds is dropped: flags, locks,
//! memory, a device in the middle of a transfer. So a thread of the kernel does
//! the work, and the caller only waits for the result.
//!
//! The caller checks the rights and copies what it got from its program. The
//! work may only use what it was given: it runs as the kernel.
use crate::sync::spinlock::Spinlock;
use crate::task::scheduler::{contention_backoff, exit_current, has_ended, pinned_current_tid, spawn};
use alloc::{boxed::Box, collections::VecDeque, sync::Arc};
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// Who asked for the work
#[derive(Clone, Copy)]
pub struct Caller(u32);
impl Caller {
    /// Nobody needs the result any more.
    pub fn gone(&self) -> bool {
        has_ended(self.0)
    }
}

struct Job {
    id: u64,
    run: Box<dyn FnOnce() + Send>,
}

/// More are refused, so that nobody fills the memory with threads.
const MOST: usize = 16;
static WAITING: Spinlock<VecDeque<Job>> = Spinlock::new(VecDeque::new());
/// Threads that work. Only they count themselves.
static WORKING: AtomicUsize = AtomicUsize::new(0);

/// Do the work and wait for its result. `None` if there is too much to do.
/// Only for threads that may sleep. A small result is best: one that is ready
/// in the moment the caller ends is lost, with its memory.
pub fn finish<R: Send + 'static>(work: impl FnOnce(Caller) -> R + Send + 'static) -> Option<R> {
    static ID: AtomicU64 = AtomicU64::new(0);
    let caller = Caller(pinned_current_tid());
    let id = ID.fetch_add(1, Ordering::Relaxed);
    let result = Arc::new(Spinlock::new(None));
    let to = result.clone();
    let run = Box::new(move || {
        let result = work(caller);
        if !caller.gone() {
            *to.lock() = Some(result);
        }
    });
    {
        let mut waiting = WAITING.lock();
        if waiting.len() + WORKING.load(Ordering::Relaxed) >= MOST {
            return None;
        }
        waiting.push_back(Job { id, run });
    }
    if spawn(worker, 100, "finish") == 0 {
        // Another thread may have taken it already.
        let mut waiting = WAITING.lock();
        let mine = waiting.iter().position(|job| job.id == id).and_then(|at| waiting.remove(at));
        drop(waiting);
        if mine.is_some() {
            return None;
        }
    }
    let mut attempts = 0;
    loop {
        let ready = result.lock().take();
        if ready.is_some() {
            return ready;
        }
        contention_backoff(&mut attempts);
    }
}

/// Takes everything that waits: a caller can end before its thread starts.
extern "C" fn worker() {
    WORKING.fetch_add(1, Ordering::Relaxed);
    loop {
        let job = WAITING.lock().pop_front();
        let Some(job) = job else { break };
        (job.run)();
    }
    WORKING.fetch_sub(1, Ordering::Relaxed);
    exit_current(0);
}
