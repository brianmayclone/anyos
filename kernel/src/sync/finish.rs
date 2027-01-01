//! Work that has to come to its end, also if the program that asked for it is
//! ended meanwhile.
//!
//! A native thread that is ended from outside never runs again, also in the
//! middle of a system call, and nothing that it holds is dropped: flags, locks,
//! memory, a device in the middle of a transfer. So a thread of the kernel does
//! the work, and the caller only waits for the result. The list below owns the
//! work and the result, and cleans up for callers that are gone.
//!
//! The caller checks the rights and copies what it got from its program. The
//! work may only use what it was given: it runs as the kernel. The caller must
//! not hold a lock.
use crate::arch::hal::{timer_current_ticks, timer_frequency_hz};
use crate::sync::spinlock::Spinlock;
use crate::task::scheduler::{contention_backoff, current_tid, has_ended, sleep_until, wake_thread};
use alloc::{boxed::Box, vec::Vec};
use core::any::Any;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// Who asked for the work
#[derive(Clone, Copy)]
pub struct Caller(u32);
impl Caller {
    /// Nobody needs the result any more.
    pub fn gone(&self) -> bool {
        has_ended(self.0)
    }
}

type Outcome = Box<dyn Any + Send>;
enum State {
    Waiting(Box<dyn FnOnce() -> Outcome + Send>),
    Running,
    Done(Outcome),
}
struct Task {
    id: u64,
    caller: Caller,
    state: State,
}

/// More are refused. Each has a caller that waits, or is cleaned up.
const MOST: usize = 16;
/// Never held while something is dropped: closing a file may wait.
static TASKS: Spinlock<Vec<Task>> = Spinlock::new(Vec::new());
/// Threads that work, as soon as they run. The start of the system makes them.
static WORKERS: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

/// Do the work and wait for its result. `None` if there is too much to do.
/// What nobody waits for any more is not begun.
pub fn finish<R: Send + 'static>(work: impl FnOnce(Caller) -> R + Send + 'static) -> Option<R> {
    static ID: AtomicU64 = AtomicU64::new(0);
    let caller = Caller(current_tid());
    if WORKERS.iter().all(|w| w.load(Ordering::Acquire) == 0) {
        // Early in the start nobody ends a program.
        return Some(work(caller));
    }
    let id = ID.fetch_add(1, Ordering::Relaxed);
    let task = Task { id, caller, state: State::Waiting(Box::new(move || Box::new(work(caller)))) };
    let refused = {
        let mut tasks = TASKS.lock();
        if tasks.len() < MOST {
            tasks.push(task);
            None
        } else {
            Some(task)
        }
    };
    if refused.is_some() {
        crate::serial_println!("Started work: too much to do, refused");
        return None;
    }
    let mut attempts = 0;
    loop {
        let begun = {
            let mut tasks = TASKS.lock();
            let Some(at) = tasks.iter().position(|t| t.id == id) else {
                // Only callers that are gone lose their work.
                crate::serial_println!("Started work: lost, thread {} counts as ended", caller.0);
                return None;
            };
            match tasks[at].state {
                State::Done(_) => {
                    let State::Done(result) = tasks.swap_remove(at).state else { return None };
                    drop(tasks);
                    return result.downcast().ok().map(|r| *r);
                }
                State::Running => true,
                State::Waiting(_) => false,
            }
        };
        if !begun {
            // Again each time: one that is about to sleep misses it.
            WORKERS.iter().for_each(|w| wake_thread(w.load(Ordering::Relaxed)));
        }
        contention_backoff(&mut attempts);
    }
}

/// Forget what belongs to callers that are gone.
fn clean_up() {
    loop {
        let mut tasks = TASKS.lock();
        let lost = |t: &Task| !matches!(t.state, State::Running) && t.caller.gone();
        let Some(at) = tasks.iter().position(lost) else { return };
        let task = tasks.swap_remove(at);
        drop(tasks);
        drop(task);
    }
}

/// One thing to do, if there is any
fn step() -> bool {
    clean_up();
    let next = {
        let mut tasks = TASKS.lock();
        // The oldest first
        let waiting = tasks.iter_mut().filter(|t| matches!(t.state, State::Waiting(_)));
        waiting.min_by_key(|t| t.id).map(|t| (t.id, core::mem::replace(&mut t.state, State::Running)))
    };
    let Some((id, State::Waiting(work))) = next else { return false };
    let result = work();
    if let Some(task) = TASKS.lock().iter_mut().find(|t| t.id == id) {
        task.state = State::Done(result);
    }
    true
}

pub extern "C" fn worker() {
    let me = current_tid();
    let free = |w: &&AtomicU32| w.compare_exchange(0, me, Ordering::AcqRel, Ordering::Relaxed).is_ok();
    if WORKERS.iter().find(free).is_none() {
        crate::task::scheduler::exit_current(0);
    }
    loop {
        if !step() {
            // Callers wake it. After a second it cleans up by itself.
            sleep_until(timer_current_ticks().wrapping_add(timer_frequency_hz() as u32));
        }
    }
}
