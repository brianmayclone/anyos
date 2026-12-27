//! A process descriptor for poll and epoll. MXE uses it for EVFILT_PROC.
//! The existing event file description survives dup and fork. Observing
//! the exit leaves the status for wait4 and waitid.
use super::*;
use core::sync::atomic::AtomicBool;

const POLLIN: i16 = 1;
const POLLHUP: i16 = 0x10;
const POLLRDNORM: i16 = 0x40;

pub(super) struct Process {
    tid: u32,
    created: u64,
    pub(super) nonblock: AtomicBool,
}

pub(in crate::syscall::linux) fn open(pid: i32, flags: u32) -> u64 {
    // Only process leaders are supported. PIDFD_THREAD is not implemented.
    if pid <= 0 || flags & !NONBLOCK != 0 {
        return linux_err(EINVAL);
    }
    let Some(tid) = scheduler::linux_pid_native(pid as u32) else {
        return linux_err(ESRCH);
    };
    let Some((created, _)) = scheduler::linux_pidfd_status(tid) else {
        return linux_err(ESRCH);
    };
    let process = Process { tid, created, nonblock: AtomicBool::new(flags & NONBLOCK != 0) };
    install(Arc::new(Object::Process(process)), flags | CLOEXEC)
}

impl Process {
    // Kind::Other makes DataWait recheck each tick, including after a
    // different thread reaps the process. A reused TID is a new process.
    pub(super) fn ready(&self, events: i16) -> (i16, u64) {
        let status = scheduler::linux_pidfd_status(self.tid);
        let readable = events & (POLLIN | POLLRDNORM);
        let result = match status {
            Some((created, exited)) if created == self.created => {
                if exited { readable } else { 0 }
            }
            _ => readable | POLLHUP,
        };
        (result, 0)
    }
}
