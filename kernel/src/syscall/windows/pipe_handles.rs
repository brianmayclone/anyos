//! Copies of the ends of anonymous pipes, whose handles are descriptors.
//! An end has the rights of its direction, and every copy has the same.
use super::handles::Life;
use crate::fs::fd_table::{FdKind, FdTable};
use crate::sync::spinlock::Spinlock;
use crate::task::scheduler;
use alloc::sync::Arc;

const READ: u32 = 0x12_0189; // FILE_GENERIC_READ, FILE_WRITE_ATTRIBUTES
const WRITE: u32 = 0x12_0196; // FILE_GENERIC_WRITE, FILE_READ_ATTRIBUTES

fn end(fd: u32) -> Option<FdKind> {
    scheduler::current_fd_get(fd).map(|entry| entry.kind)
        .filter(|kind| matches!(kind, FdKind::PipeRead { .. } | FdKind::PipeWrite { .. }))
}

/// Whether the descriptor is a pipe end that has the desired rights.
pub(super) fn grants(fd: u32, desired: u32) -> Option<bool> {
    let rights = match end(fd)? {
        FdKind::PipeRead { .. } => READ,
        _ => WRITE,
    };
    Some(super::sharing::granted(desired) & !rights == 0)
}

/// Copy the end into the table of another Windows process. The source stays.
#[cfg(target_arch = "x86_64")]
pub(super) fn send(
    fd: u32, inherit: bool, child_pd: u64, token: &Arc<Life>, files: &Spinlock<FdTable>,
) -> Result<u32, u32> {
    let kind = end(fd).ok_or(6u32)?;
    // The reference is taken without a lock on a table. Look again after it.
    if !scheduler::try_retain_fd_kind(kind) {
        return Err(6);
    }
    let install = || {
        if end(fd) != Some(kind) {
            return Err(6u32);
        }
        // As for files: a process that ends has left the list before its
        // table is drained.
        let processes = super::WXE_PROCESSES.lock();
        if !processes.iter().any(|p| p.pd == child_pd && Arc::ptr_eq(&p.handles.status, token)) {
            return Err(5);
        }
        let mut table = files.lock();
        if table.entries.is_empty() {
            return Err(5);
        }
        let copy = table.alloc_above(3, kind).ok_or(4u32)?;
        table.set_cloexec(copy, !inherit);
        Ok(copy)
    };
    let result = install();
    if result.is_err() {
        scheduler::release_fd_kind(&kind);
    }
    result
}
