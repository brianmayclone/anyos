//! Non-consuming process observations for Linux pidfds. A handle never
//! registers as an exit waiter or extends the lifetime of a zombie.
use super::{priority::translate_pid, Scheduler, SCHEDULER};
use crate::task::thread::{Thread, ThreadState};

#[derive(Clone, Copy)]
pub(crate) struct Target {
    tid: u32,
    serial: u64,
    pub(crate) thread_only: bool,
}

pub(crate) enum State {
    Live,
    Exited,
    Reaped,
}

pub(crate) enum Error {
    Missing,
    NotLeader,
}

pub(crate) fn open(pid: u32, thread_only: bool) -> Result<Target, Error> {
    use crate::task::abi::AbiPersonality::{LinuxI386, LinuxX86_64};
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref().ok_or(Error::Missing)?;
    let tid = translate_pid(sched, pid, true).ok_or(Error::Missing)?;
    let task = &sched.threads[sched.find_idx(tid).ok_or(Error::Missing)?];
    if !task.is_user || !matches!(task.abi, LinuxX86_64 | LinuxI386) {
        return Err(Error::Missing);
    }
    if task.pd_shared {
        if task.state == ThreadState::Terminated {
            return Err(Error::Missing);
        }
        if !thread_only {
            return Err(Error::NotLeader);
        }
    }
    let target = Target {
        tid,
        serial: if thread_only {
            task.task_serial
        } else {
            task.process_serial
        },
        thread_only,
    };
    if matches!(target.observe(sched), State::Reaped) {
        return Err(Error::Missing);
    }
    Ok(target)
}

// Exec retires the former leader with an internal exit code and no parent.
// Its deferred cleanup must not keep the replacement process readable as a zombie.
fn has_status(t: &Thread) -> bool {
    !t.pd_shared && t.exit_code.is_some() && !(t.linux_retire_requested && t.parent_tid == 0)
}

impl Target {
    /// Compare under the scheduler lock on every wait, including after wakeup.
    /// A process survives exec by a worker, an individual thread does not.
    pub(super) fn matches_child(&self, t: &Thread) -> bool {
        if self.thread_only {
            t.task_serial == self.serial
        } else {
            t.process_serial == self.serial
        }
    }

    pub(crate) fn state(&self) -> State {
        let guard = SCHEDULER.lock();
        guard.as_ref().map_or(State::Reaped, |s| self.observe(s))
    }

    /// Even a thread descriptor for the leader waits for the process status.
    /// The caller already matched the descriptor and checked parenthood.
    pub(super) fn child_still_live(sched: &Scheduler, leader: &Thread) -> bool {
        sched.threads.iter().any(|t| {
            t.process_serial == leader.process_serial && t.state != ThreadState::Terminated
        })
    }

    fn observe(&self, sched: &Scheduler) -> State {
        let task = sched.find_idx(self.tid).map(|i| &sched.threads[i]);
        if self.thread_only {
            return match task.filter(|t| t.task_serial == self.serial) {
                Some(t) if t.state != ThreadState::Terminated => State::Live,
                Some(t) if has_status(t) => State::Exited,
                _ => State::Reaped,
            };
        }
        if task
            .is_some_and(|t| t.process_serial == self.serial && t.state != ThreadState::Terminated)
        {
            return State::Live;
        }
        // A leader can exit before the last worker. A worker that execs
        // becomes leader under its own TID but keeps the process serial.
        let mut state = State::Reaped;
        for t in sched
            .threads
            .iter()
            .filter(|t| t.process_serial == self.serial)
        {
            if t.state != ThreadState::Terminated {
                return State::Live;
            }
            if has_status(t) {
                state = State::Exited;
            }
        }
        state
    }
}

#[cfg(feature = "kunit")]
pub(crate) fn test(ctx: &mut crate::kunit::TestContext) {
    use super::kunit_make_pinned_user_thread as make;
    let mut sched = Scheduler::new();
    let mut leader = make(ThreadState::Blocked, 0, 0);
    let tid = leader.tid;
    let serial = leader.task_serial;
    let process = Target {
        tid,
        serial,
        thread_only: false,
    };
    let thread = Target {
        tid,
        serial,
        thread_only: true,
    };
    leader.exit_code = Some(0);
    let a = sched.threads.len();
    sched.threads.push(leader);
    ctx.expect_true(
        matches!(process.observe(&sched), State::Live),
        "exit requested only",
    );
    let mut worker = make(ThreadState::Ready, 0, 0);
    worker.process_serial = serial;
    worker.pd_shared = true;
    let b = sched.threads.len();
    sched.threads.push(worker);
    sched.threads[a].state.set(ThreadState::Terminated);
    ctx.expect_true(
        matches!(process.observe(&sched), State::Live),
        "worker still live",
    );
    ctx.expect_true(
        matches!(thread.observe(&sched), State::Exited),
        "leader stopped",
    );
    ctx.expect_true(
        thread.matches_child(&sched.threads[a]) && Target::child_still_live(&sched, &sched.threads[a]),
        "thread descriptor cannot reap a leader with a live worker",
    );
    sched.threads[b].state.set(ThreadState::Terminated);
    ctx.expect_true(
        !Target::child_still_live(&sched, &sched.threads[a]),
        "leader status available after last worker",
    );
    ctx.expect_true(
        matches!(process.observe(&sched), State::Exited),
        "group stopped",
    );
    sched.threads[a].exit_code = None;
    ctx.expect_true(
        matches!(process.observe(&sched), State::Reaped),
        "exit consumed",
    );
    let mut next = make(ThreadState::Ready, 0, 0);
    next.tid = tid;
    next.created_ticks = sched.threads[a].created_ticks;
    sched.threads[a] = next;
    ctx.expect_true(
        matches!(process.observe(&sched), State::Reaped),
        "recycled PID",
    );
    ctx.expect_true(
        matches!(thread.observe(&sched), State::Reaped),
        "recycled TID",
    );

    ctx.expect_true(!process.matches_child(&sched.threads[a]), "wait rejects reused PID");
    ctx.expect_true(!thread.matches_child(&sched.threads[a]), "wait rejects reused TID");

    // Independent process: a live worker execs while the old leader retires.
    let mut old = make(ThreadState::Blocked, 0, 0);
    let group = Target {
        tid: old.tid,
        serial: old.process_serial,
        thread_only: false,
    };
    let mut replacement = make(ThreadState::Ready, 0, 0);
    replacement.process_serial = old.process_serial;
    replacement.pd_shared = true;
    old.linux_retire_requested = true;
    old.parent_tid = 0;
    old.exit_code = Some(9);
    old.state.set(ThreadState::Terminated);
    sched.threads.push(old);
    let active = sched.threads.len();
    sched.threads.push(replacement);
    sched.threads[active].pd_shared = false;
    ctx.expect_true(group.matches_child(&sched.threads[active]), "wait follows exec");
    ctx.expect_true(matches!(group.observe(&sched), State::Live), "worker exec");
    sched.threads[active].state.set(ThreadState::Terminated);
    sched.threads[active].exit_code = Some(0);
    ctx.expect_true(
        matches!(group.observe(&sched), State::Exited),
        "new leader exited",
    );
    sched.threads[active].exit_code = None;
    ctx.expect_true(
        matches!(group.observe(&sched), State::Reaped),
        "superseded leader ignored",
    );
}
