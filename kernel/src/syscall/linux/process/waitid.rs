use super::*;

/// waitid(P_ALL/P_PID/P_PGID/P_PIDFD, WEXITED). WNOWAIT observes an exit while leaving
/// both the status and SIGCHLD available to a subsequent reaper.
pub(in super::super) fn linux_waitid(kind: u64, id: u64, ptr: u64, opts: u64, usage: u64) -> u64 {
    use crate::task::scheduler::{self, LinuxChildStatus};
    const WEXITED: u64 = 4;
    const WNOHANG: u64 = 1;
    const WNOWAIT: u64 = 0x0100_0000;
    let compat = compat32();
    let usage_size = if compat { 72 } else { 144 };
    if opts & (WEXITED | 2 | 8) == 0 || opts & !(WEXITED | 2 | 8 | WNOHANG | WNOWAIT | 0xe000_0000) != 0 {
        return linux_err(EINVAL);
    }
    if !handlers::helpers::is_user_range_writable(ptr, 128)
        || (usage != 0 && !handlers::helpers::is_user_range_writable(usage, usage_size))
    {
        return linux_err(EFAULT);
    }
    use scheduler::LinuxChildren;
    let mut fd_nonblock = false;
    let target = match (kind, id as i32) {
        (0, _) => Some(LinuxChildren::Any),
        (1, id @ 1..) => LinuxChildren::from_pid(id),
        (3, fd @ 0..) => match event::pidfd_wait(fd as u32) {
            Ok((child, nonblock)) => {
                fd_nonblock = nonblock;
                Some(child)
            }
            Err(errno) => return linux_err(errno),
        },
        (2, 0) => LinuxChildren::from_pid(0),
        (2, id @ 1..) => scheduler::linux_group_native(id as u32).map(LinuxChildren::Group),
        _ => return linux_err(EINVAL),
    };
    let Some(target) = target else {
        return linux_err(ECHILD);
    };
    let keep = opts & WNOWAIT != 0;
    let mut info = [0u8; 128];
    let mut used = (0, 0);
    let changes = scheduler::LinuxChanges::from_options(opts, opts & WEXITED != 0);
    let nohang = opts & WNOHANG != 0;
    let (reason, pid, uid, value) = match scheduler::linux_wait_child(target, changes, nohang || fd_nonblock, keep) {
        LinuxChildStatus::Missing => return linux_err(ECHILD),
        LinuxChildStatus::Interrupted => return linux_err(ERESTARTSYS),
        LinuxChildStatus::Running if !nohang => return linux_err(EAGAIN),
        LinuxChildStatus::Running => (0, 0, 0, 0),
        LinuxChildStatus::Exited { pid, uid, code, ticks } => {
            used = ticks;
            let (reason, value) = scheduler::linux_exit_info(code);
            (reason, pid, uid, value)
        }
        LinuxChildStatus::Job { pid, uid, event: scheduler::LINUX_CONTINUED } => (6, pid, uid, 18), // CLD_CONTINUED
        LinuxChildStatus::Job { pid, uid, event } => (5, pid, uid, event), // CLD_STOPPED
    };
    if pid != 0 {
        // The i386 siginfo union starts immediately after si_code.
        let base = if compat { 12 } else { 16 };
        for (off, field) in [(0, 17u32), (8, reason), (base, pid), (base + 4, uid), (base + 8, value)] {
            info[off..off + 4].copy_from_slice(&field.to_le_bytes());
        }
    }
    if !handlers::helpers::copy_to_user_bytes(ptr, &info, 128)
        || (usage != 0 && !put_rusage(usage, used))
    {
        return linux_err(EFAULT);
    }
    0
}
