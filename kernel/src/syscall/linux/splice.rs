//! Linux splice and tee on stream pipes.
use super::*;
use crate::fs::fd_table::FdKind;
use crate::ipc::{
    anon_pipe::transfer::{prefix, Error},
    watch::{Source, Waiter},
};
use crate::task::scheduler;

const NONBLOCK: u32 = 2;

pub(super) fn transfer(src: u32, dst: u32, len: u64, flags: u32, keep: bool, offsets: bool) -> u64 {
    // MOVE, MORE and GIFT have no effect on a byte copy between pipes.
    // Linux splice short-circuits zero length before checking flags, tee after.
    if flags & !15 != 0 && (keep || len != 0) {
        return linux_err(EINVAL);
    }
    if len == 0 {
        return 0;
    }
    let (Some(a), Some(b)) = (
        scheduler::current_fd_get(src),
        scheduler::current_fd_get(dst),
    ) else {
        return linux_err(EBADF);
    };
    let from = match a.kind {
        FdKind::PipeRead { pipe_id } | FdKind::PipeReadWrite { pipe_id } => pipe_id,
        FdKind::PipeWrite { .. } | FdKind::LinuxPath { .. } => return linux_err(EBADF),
        _ => return linux_err(if keep { EINVAL } else { ENOSYS }),
    };
    let to = match b.kind {
        FdKind::PipeWrite { pipe_id } | FdKind::PipeReadWrite { pipe_id } => pipe_id,
        FdKind::PipeRead { .. } | FdKind::LinuxPath { .. } => return linux_err(EBADF),
        _ => return linux_err(if keep { EINVAL } else { ENOSYS }),
    };
    if offsets {
        return linux_err(ESPIPE);
    }
    if from == to {
        return linux_err(EINVAL);
    }
    let mut waiting = None;
    loop {
        // Never follow a descriptor onto a different pipe after sleeping.
        let (Some(input), Some(output)) = (
            scheduler::current_fd_get(src),
            scheduler::current_fd_get(dst),
        ) else {
            return linux_err(EBADF);
        };
        if input.kind != a.kind || output.kind != b.kind {
            return linux_err(EBADF);
        }
        let nonblock = match prefix(from, to, len as usize, keep) {
            Ok(n) => return n as u64,
            Err(Error::Gone) => return linux_err(EBADF),
            Err(Error::Unsupported) => return linux_err(ENOSYS),
            Err(Error::NoMemory) => return linux_err(ENOMEM),
            Err(Error::Broken) => {
                scheduler::send_signal_to_thread(
                    scheduler::current_tid(),
                    crate::ipc::signal::SIGPIPE,
                );
                return linux_err(EPIPE);
            }
            Err(Error::Empty | Error::Full) => input.flags.nonblock || output.flags.nonblock,
        };
        if nonblock || flags & NONBLOCK != 0 {
            return linux_err(EAGAIN);
        }
        if scheduler::current_signal_interrupts_io() {
            return linux_err(ERESTARTSYS);
        }
        if let Some((waiter, registered)) = &waiting {
            data_wait::sleep_for(waiter, *registered, None);
        } else {
            // Register before rechecking both conditions to avoid a lost wake.
            let mut waiter = Waiter::default();
            let registered = waiter.add(Source::Data(from)) && waiter.add(Source::Room(to));
            waiting = Some((waiter, registered));
        }
    }
}
