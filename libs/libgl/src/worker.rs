//! What a drawing thread is doing, how it is called and how it ends.
use crate::syscall;
use core::sync::atomic::{AtomicU32, Ordering};

/// Worker state machine.
pub const WORKER_IDLE: u32 = 0;
pub const WORKER_WORK: u32 = 1;
pub const WORKER_BUSY: u32 = 2;
pub const WORKER_EXIT: u32 = 3;
/// Idle, and only a wake-up brings it back.
pub const WORKER_ASLEEP: u32 = 4;
/// Does not touch the pool any more, only its own stack.
pub const WORKER_GONE: u32 = 5;

/// Per-worker control block.
#[repr(C)]
pub struct WorkerCtl {
    pub state: AtomicU32,
}

impl WorkerCtl {
    /// Work or the end, for a worker that may be asleep.
    pub fn call(&self, state: u32) {
        if self.state.swap(state, Ordering::AcqRel) == WORKER_ASLEEP {
            syscall::wake_word(&self.state);
        }
    }

    /// Sleeps until `call`. May return early.
    pub fn sleep(&self) {
        let _ = self.state.compare_exchange(WORKER_IDLE, WORKER_ASLEEP, Ordering::AcqRel, Ordering::Acquire);
        syscall::wait_word(&self.state, WORKER_ASLEEP);
    }

    /// Waits for the end after `call(WORKER_EXIT)`. False if the thread may
    /// still run on its stack: an app needs a right to wait for the end itself.
    /// The pool is free in both cases.
    pub fn ended(&self, tid: u32) -> bool {
        if syscall::wait_thread(tid) {
            return true;
        }
        while self.state.load(Ordering::Acquire) != WORKER_GONE {
            syscall::sleep_ms(1);
        }
        false
    }
}
