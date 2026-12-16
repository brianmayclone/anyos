//! rustc --edition=2021 --test tests/fork_pending.rs -o /tmp/fork_pending && /tmp/fork_pending
//! Exercise the kernel's frame handoff with a host mutex and simulated CPU IDs.

use std::cell::Cell;
use std::sync::{Arc, Mutex, MutexGuard};

#[path = "../kernel/src/task/scheduler/fork/pending.rs"]
mod pending;
use pending::{store_pending_fork, take_current_fork};

mod task {
    pub mod loader {
        pub(crate) use crate::ForkChildRegs;
    }
    pub mod thread {
        pub(crate) use crate::ThreadState;
    }
    pub mod scheduler {
        pub(crate) use crate::{get_cpu_id, SCHEDULER};
    }
}

const N: usize = 512;
const CPUS: usize = 8;
thread_local! { static CPU: Cell<usize> = const { Cell::new(0) }; }
fn get_cpu_id() -> usize {
    CPU.get()
}

#[derive(PartialEq)]
enum ThreadState {
    Blocked,
    Stopped,
    Running,
    Terminated,
}

// A token lets the test detect a frame that outlives its child.
struct ForkChildRegs(u32, Arc<()>);
struct Child {
    tid: u32,
    state: ThreadState,
    is_user: bool,
    page_directory: Option<()>,
    pending_fork: Option<ForkChildRegs>,
}

struct Scheduler {
    threads: Vec<Child>,
    current: [Option<usize>; CPUS],
}
impl Scheduler {
    fn find_idx(&self, tid: u32) -> Option<usize> {
        self.threads.iter().position(|t| t.tid == tid)
    }
    fn current_idx(&self, cpu: usize) -> Option<usize> {
        self.current[cpu]
    }
}
struct Lock(Mutex<Option<Scheduler>>);
impl Lock {
    fn lock(&self) -> MutexGuard<'_, Option<Scheduler>> {
        self.0.lock().unwrap()
    }
}
static SCHEDULER: Lock = Lock(Mutex::new(None));

#[test]
fn cancel_before_first_run_and_start_concurrently() {
    let token = Arc::new(());
    for generation in 0..4 {
        // Reuse every TID. Previous children must leave no orphaned frames.
        *SCHEDULER.lock() = Some(Scheduler {
            threads: (1..=N as u32)
                .map(|tid| Child {
                    tid,
                    state: if tid == 2 {
                        ThreadState::Stopped // SIGSTOP during parent setup
                    } else {
                        ThreadState::Blocked
                    },
                    is_user: true,
                    page_directory: Some(()),
                    pending_fork: None,
                })
                .collect(),
            current: [None; CPUS],
        });
        assert!(take_current_fork().is_none());
        assert!(!store_pending_fork(0, ForkChildRegs(0, token.clone())));
        for tid in 1..=N as u32 {
            let marker = generation * N as u32 + tid;
            assert!(store_pending_fork(
                tid,
                ForkChildRegs(marker, token.clone())
            ));
            assert!(!store_pending_fork(tid, ForkChildRegs(0, token.clone())));
        }
        assert_eq!(Arc::strong_count(&token), 1 + N);

        std::thread::scope(|s| {
            for cpu in 0..CPUS {
                let token = &token;
                s.spawn(move || {
                    CPU.set(cpu);
                    for idx in (cpu..N).step_by(CPUS) {
                        let tid = idx as u32 + 1;
                        let cancelled = idx % 2 == 0;
                        {
                            let mut guard = SCHEDULER.lock();
                            let sched = guard.as_mut().unwrap();
                            sched.current[cpu] = Some(idx);
                            sched.threads[idx].state = if cancelled {
                                ThreadState::Terminated
                            } else {
                                ThreadState::Running
                            };
                        }
                        if cancelled {
                            assert!(take_current_fork().is_none());
                        } else {
                            let (owner, frame) = take_current_fork().unwrap();
                            assert_eq!(owner, tid);
                            assert_eq!(frame.0, generation * N as u32 + tid);
                            assert!(Arc::ptr_eq(&frame.1, token));
                            assert!(take_current_fork().is_none());
                        }
                        assert!(!store_pending_fork(tid, ForkChildRegs(0, token.clone())));
                    }
                });
            }
        });
        assert_eq!(Arc::strong_count(&token), 1 + N / 2);
        SCHEDULER.lock().as_mut().unwrap().threads.clear();
        assert_eq!(Arc::strong_count(&token), 1);
        assert!(!store_pending_fork(1, ForkChildRegs(0, token.clone())));
    }
}
