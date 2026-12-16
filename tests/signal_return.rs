//! rustc --edition 2021 --test tests/signal_return.rs -o build/signal_return && build/signal_return
//! Run the actual signal send, mask and return paths with a host mutex.
//! CPU IDs and the current TID are simulated. The guest tests cover switches.
#![allow(dead_code)]
extern crate alloc;

use std::cell::Cell;
use std::sync::{Barrier, Mutex, MutexGuard};

#[path = "../kernel/src/ipc/signal.rs"]
mod signal;
#[path = "../kernel/src/task/scheduler/signals.rs"]
mod signals;
use signal::*;
use signals::*;

mod ipc {
    pub(crate) use crate::signal;
}
mod task {
    pub mod thread {
        pub(crate) use crate::{Thread, ThreadState};
    }
}
mod arch {
    pub mod hal {
        pub fn timer_current_ticks() -> u32 {
            crate::TICK.get()
        }
    }
}
mod sched_diag {
    pub const PHASE_GET_THREAD_INFO: u32 = 0;
    pub fn set(_: usize, _: u32) {}
}
#[macro_export]
macro_rules! serial_verbose_println {
    ($($arg:tt)*) => { let _ = format_args!($($arg)*); };
}

const CPUS: usize = 64;
thread_local! {
    static CPU: Cell<usize> = const { Cell::new(0) };
    static LOCKS: Cell<usize> = const { Cell::new(0) };
    static SWAPPED: Cell<bool> = const { Cell::new(false) };
    static TICK: Cell<u32> = const { Cell::new(0) };
    static DEADLINE: Cell<Option<u32>> = const { Cell::new(None) };
    static WOKEN: Cell<Option<u32>> = const { Cell::new(None) };
}
fn get_cpu_id() -> usize {
    CPU.get()
}
mod accessors {
    pub fn pinned_current_tid() -> u32 {
        super::tid(super::current_index(super::get_cpu_id()))
    }
}
fn current_index(cpu: usize) -> usize {
    if SWAPPED.get() && (cpu == 31 || cpu == 63) {
        cpu ^ 32
    } else {
        cpu
    }
}
fn tid(cpu: usize) -> u32 {
    // The upper half deliberately collides with the lower half in the cache.
    1 + (cpu % 32) as u32 + 1024 * (cpu / 32) as u32
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
enum ThreadState {
    #[default]
    Running,
    Ready,
    Blocked,
    Stopped,
    Terminated,
}
impl PartialEq<ThreadState> for Cell<ThreadState> {
    fn eq(&self, rhs: &ThreadState) -> bool {
        self.get() == *rhs
    }
}
#[derive(Default)]
struct Context {
    save_complete: u32,
}
impl Default for SignalState {
    fn default() -> Self {
        Self::new()
    }
}
#[derive(Default)]
struct Thread {
    tid: u32,
    signals: SignalState,
    pty_id: u32,
    linux_retire_requested: bool,
    state: Cell<ThreadState>,
    context: Context,
    is_idle: bool,
    priority: u8,
    sleep_remaining: u32,
    parent_tid: u32,
    wake_at_tick: Option<u32>,
    exit_waiter_tid: Option<u32>,
}
struct Cpu {
    current_tid: Option<u32>,
    run_queue: Queue,
}
struct Queue;
impl Queue {
    fn enqueue(&mut self, _: u32, _: u8) {
        panic!("resuming the current thread must not enqueue a second copy")
    }
}
struct Scheduler {
    threads: Vec<Thread>,
    per_cpu: Vec<Cpu>,
}
impl Scheduler {
    fn current_idx(&self, cpu: usize) -> Option<usize> {
        let current = self.per_cpu[cpu].current_tid?;
        self.threads.iter().position(|t| t.tid == current)
    }
    fn ready_cpu_for_thread(&self, _: usize) -> usize {
        unreachable!()
    }
    fn adopt_affinity_if_movable(&mut self, _: usize, _: usize) {
        unreachable!()
    }
    fn wake_thread_inner(&mut self, tid: u32) {
        assert_eq!(WOKEN.replace(Some(tid)), None);
    }
    fn remove_from_all_queues(&mut self, _: u32) {
        unreachable!()
    }
}
fn schedule() {
    unreachable!()
}
fn note_sleeper_deadline(tick: u32) {
    DEADLINE.set(Some(tick));
}
struct Lock(Mutex<Option<Scheduler>>);
impl Lock {
    fn lock(&self) -> MutexGuard<'_, Option<Scheduler>> {
        LOCKS.set(LOCKS.get() + 1);
        self.0.lock().unwrap()
    }
}
static SCHEDULER: Lock = Lock(Mutex::new(None));

#[test]
fn invalidate_across_cpus_and_abis() {
    *SCHEDULER.lock() = Some(Scheduler {
        threads: (0..CPUS)
            .map(|cpu| Thread {
                tid: tid(cpu),
                pty_id: 7,
                ..Thread::default()
            })
            .collect(),
        per_cpu: (0..CPUS)
            .map(|cpu| Cpu {
                current_tid: Some(tid(cpu)),
                run_queue: Queue,
            })
            .collect(),
    });

    CPU.set(CPUS - 1);
    assert_eq!(current_signal_dequeue(), None);
    let before = LOCKS.get();
    assert_eq!(linux_signal_for_return(), None);
    assert_eq!(current_signal_dequeue(), None);
    assert_eq!(LOCKS.get(), before, "empty returns must avoid SCHEDULER");

    // A masked wait still needs to restore its mask even without a signal.
    let blocked = 1 << SIGCHLD;
    restore_mask_after_linux_wait(blocked);
    assert_eq!(linux_signal_for_return(), None);
    assert_eq!(current_signal_get_blocked(), blocked);
    assert!(send_sigchld_to_thread(tid(63), 712, 17));
    assert_eq!(linux_signal_for_return(), None);
    assert_eq!(current_signal_pending_blocked(), blocked);
    assert_eq!(current_signal_set_blocked(0), blocked);
    // No deferred restore here. A blocked signal must not have been
    // mistaken for an empty queue, or normal unmasking would lose it.
    assert_eq!(linux_signal_for_return(), Some((SIGCHLD, 0, 0)));
    let info = current_signal_info(SIGCHLD);
    assert_eq!((info.pid, info.status), (712, 17));

    // Exercise both send paths with a warm cache and no other invalidation.
    assert!(send_sigchld_to_thread(tid(63), 713, 18));
    assert_eq!(current_signal_dequeue(), Some(SIGCHLD));
    assert!(send_signal_to_thread(tid(63), SIGUSR1));
    assert_eq!(current_signal_dequeue(), Some(SIGUSR1));
    assert!(send_sigchld_to_thread(tid(63), 714, 19));
    restore_mask_after_linux_wait(blocked);
    assert_eq!(linux_signal_for_return(), Some((SIGCHLD, 0, blocked)));
    let info = current_signal_info(SIGCHLD);
    assert_eq!((info.pid, info.status), (714, 19));
    current_signal_set_blocked(0);

    // Two TIDs which collide exchange CPUs between send and return.
    // The empty lookup on the old CPU must not hide either pending bit.
    assert!(send_signal_to_thread(tid(63), SIGUSR2));
    assert!(send_sigchld_to_thread(tid(63), 715, 20));
    SWAPPED.set(true);
    SCHEDULER.lock().as_mut().unwrap().per_cpu.swap(31, 63);
    assert_eq!(current_signal_dequeue(), None);
    CPU.set(31);
    assert_eq!(linux_signal_for_return(), Some((SIGUSR2, 0, 0)));
    assert_eq!(current_signal_dequeue(), Some(SIGCHLD));
    assert_eq!(current_signal_dequeue(), None);
    SCHEDULER.lock().as_mut().unwrap().per_cpu.swap(31, 63);
    SWAPPED.set(false);

    // Concurrent remote sends to the next CPU. A colliding reader can
    // repopulate the same cache slot while the other TID is still pending.
    let barrier = Barrier::new(CPUS);
    std::thread::scope(|scope| {
        for cpu in 0..CPUS {
            let barrier = &barrier;
            scope.spawn(move || {
                CPU.set(cpu);
                let initial = current_signal_dequeue();
                barrier.wait();
                let sent = send_signal_to_thread(tid((cpu + 1) % CPUS), SIGUSR1);
                barrier.wait();
                assert!(sent);
                assert_eq!(initial, None);
                if cpu < 32 {
                    assert_eq!(linux_signal_for_return(), Some((SIGUSR1, 0, 0)));
                } else {
                    assert_eq!(current_signal_dequeue(), Some(SIGUSR1));
                }
                assert_eq!(current_signal_dequeue(), None);
            });
        }
    });

    CPU.set(CPUS - 1);
    assert_eq!(current_signal_dequeue(), None);
    assert_eq!(send_signal_to_pty(7, SIGWINCH), CPUS as u32);
    for cpu in (0..CPUS).rev() {
        CPU.set(cpu);
        assert_eq!(current_signal_dequeue(), Some(SIGWINCH));
        assert_eq!(current_signal_dequeue(), None);
    }

    // STOP and CONT on a still-current thread cannot enqueue it twice.
    CPU.set(CPUS - 1);
    assert!(send_signal_to_thread(tid(63), SIGSTOP));
    assert!(is_thread_stopped(tid(63)));
    assert!(send_signal_to_thread(tid(63), SIGCONT));
    assert!(!is_thread_stopped(tid(63)));

    // Remote stop of a sleeper notifies its waitpid caller once. Resume
    // keeps the remaining 12 ticks across the timer's wrapping boundary.
    {
        let mut guard = SCHEDULER.lock();
        let sched = guard.as_mut().unwrap();
        sched.per_cpu[32].current_tid = None;
        let sleeper = &mut sched.threads[32];
        sleeper.state.set(ThreadState::Blocked);
        sleeper.wake_at_tick = Some(7);
        sleeper.exit_waiter_tid = Some(tid(63));
    }
    TICK.set(u32::MAX - 4);
    assert!(send_signal_to_thread(tid(32), SIGSTOP));
    assert!(send_signal_to_thread(tid(32), SIGSTOP));
    assert_eq!(WOKEN.get(), Some(tid(63)));
    TICK.set(100);
    assert!(send_signal_to_thread(tid(32), SIGCONT));
    assert_eq!(DEADLINE.get(), Some(112));
    {
        let guard = SCHEDULER.lock();
        let sleeper = &guard.as_ref().unwrap().threads[32];
        assert_eq!(sleeper.state.get(), ThreadState::Blocked);
        assert_eq!(sleeper.wake_at_tick, Some(112));
    }

    // An empty signal queue must not mask a group exit from interruptible
    // waits, and a late stop must not strand the retiring continuation.
    SCHEDULER.lock().as_mut().unwrap().threads[63].linux_retire_requested = true;
    assert!(send_signal_to_thread(tid(63), SIGSTOP));
    assert!(!is_thread_stopped(tid(63)));
    assert!(current_has_pending_signal());
    assert!(current_signal_interrupts_io());
}
