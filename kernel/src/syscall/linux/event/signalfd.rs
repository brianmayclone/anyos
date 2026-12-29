//! signalfd and signalfd4 share the native signal queue. A duplicated
//! descriptor shares its mask and status flags, never the reader's pending set.
use super::*;
use core::sync::atomic::{AtomicBool, AtomicU64};

const RECORD: usize = 128;

pub(super) struct SignalFd {
    mask: AtomicU64,
    pub(super) nonblock: AtomicBool,
}

pub(in crate::syscall::linux) fn configure(fd: i32, ptr: u64, len: u64, flags: u32) -> u64 {
    if len != 8 || flags & !(CLOEXEC | NONBLOCK) != 0 {
        return linux_err(EINVAL);
    }
    let Some(bytes) = copy_user_bytes(ptr, 8, 8) else {
        return linux_err(EFAULT);
    };
    // Same conversion as rt_sigprocmask, including unmaskable KILL and STOP.
    let mask = linux_signal_mask(u64::from_le_bytes(bytes[..].try_into().unwrap()));
    if fd == -1 {
        return install(Arc::new(Object::Signal(SignalFd {
            mask: AtomicU64::new(mask),
            nonblock: AtomicBool::new(flags & NONBLOCK != 0),
        })), flags);
    }
    let Some(entry) = scheduler::current_fd_get(fd as u32) else {
        return linux_err(EBADF);
    };
    let FdKind::LinuxEvent { id } = entry.kind else { return linux_err(EINVAL) };
    let Some(obj) = lookup(id) else { return linux_err(EBADF) };
    let Object::Signal(signal) = obj.as_ref() else { return linux_err(EINVAL) };
    // Reconfiguration never changes O_NONBLOCK or FD_CLOEXEC.
    signal.mask.store(mask, Ordering::Release);
    super::notify(crate::ipc::watch::Source::Event(id));
    fd as u64
}

impl SignalFd {
    pub(super) fn mask(&self) -> u64 {
        self.mask.load(Ordering::Acquire)
    }

    pub(super) fn ready(&self, events: i16) -> (i16, u64) {
        let (ready, sequence) = scheduler::current_signalfd_ready(self.mask.load(Ordering::Acquire));
        (if ready { events & 1 } else { 0 }, sequence)
    }

    pub(super) fn read(&self, ptr: u64, len: u64) -> u64 {
        if len < RECORD as u64 { return linux_err(EINVAL); }
        let mut done = 0u64;
        // Bound each batch even if another CPU continually refills the queue.
        while done + RECORD as u64 <= len && done < 31 * RECORD as u64 {
            let mask = self.mask.load(Ordering::Acquire);
            let Some((sig, info)) = scheduler::current_signalfd_dequeue(mask) else {
                if done != 0 { break; }
                if self.nonblock.load(Ordering::Acquire) { return linux_err(EAGAIN); }
                if scheduler::current_signal_interrupts_io() { return linux_err(EINTR); }
                crate::net::wait_for_poll_progress();
                continue;
            };
            // Linux fixes these offsets across the i386 and x86-64 ABIs.
            let mut record = [0u8; RECORD];
            record[0..4].copy_from_slice(&sig.to_le_bytes());
            record[8..12].copy_from_slice(&info.code.to_le_bytes());
            if info.code == crate::ipc::signal::SI_TIMER {
                record[24..28].copy_from_slice(&info.pid.to_le_bytes()); // timer ID
                record[32..36].copy_from_slice(&info.uid.to_le_bytes()); // overruns
            } else {
                record[12..16].copy_from_slice(&info.pid.to_le_bytes());
                record[16..20].copy_from_slice(&info.uid.to_le_bytes());
            }
            if info.has_value() {
                record[44..48].copy_from_slice(&(info.value as u32).to_le_bytes());
                record[48..56].copy_from_slice(&info.value.to_le_bytes());
            }
            if sig == crate::ipc::signal::SIGCHLD && info.code > 0 {
                record[40..44].copy_from_slice(&(info.status & 0xff).to_le_bytes());
            }
            if !ptr.checked_add(done).is_some_and(|p| copy_to_user_bytes(p, &record, RECORD)) {
                return if done == 0 { linux_err(EFAULT) } else { done };
            }
            done += RECORD as u64;
        }
        done
    }
}
