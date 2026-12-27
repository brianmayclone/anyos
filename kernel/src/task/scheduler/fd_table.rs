//! Per-process FD table helpers.
//!
//! The current-thread accessors reach the FD table through the per-CPU pointer
//! published at context switch (`with_current_fd_table`), so they do NOT take
//! the global scheduler lock — FD syscalls are the hottest LXE path and used
//! to serialize against scheduling on every CPU just to look up an FD. The
//! by-TID accessors still take the scheduler lock to find the thread, then
//! lock that thread's FD-table spinlock; they are cold (fork install, exit
//! cleanup) so the extra lock is irrelevant.

use super::{get_cpu_id, with_current_fd_table, SCHEDULER};
use crate::fs::fd_table::{FdEntry, FdKind, FdTable};
use crate::task::thread::{Thread, ThreadState};
use alloc::vec::Vec;

/// Pin a descriptor before publishing a copy. Do not hold the scheduler or
/// descriptor-table spinlock here. After a successful pin the caller must
/// revalidate the source and release the pin on failure.
pub(crate) fn try_retain_fd_kind(kind: FdKind) -> bool {
    use crate::{ipc::anon_pipe, syscall::linux};
    match kind {
        FdKind::File { global_id } => crate::fs::vfs::try_incref(global_id),
        FdKind::PipeRead { pipe_id } => anon_pipe::try_retain(pipe_id, true, false),
        FdKind::PipeWrite { pipe_id } => anon_pipe::try_retain(pipe_id, false, true),
        FdKind::PipeReadWrite { pipe_id } => anon_pipe::try_retain(pipe_id, true, true),
        FdKind::UnixPty { end } => end.incref(),
        FdKind::LinuxPath { id } => linux::try_path_incref(id),
        FdKind::LinuxEvent { id } => linux::try_event_incref(id),
        FdKind::LinuxSocket { socket_id } => linux::try_socket_incref(socket_id),
        FdKind::LinuxProc { file, pid, .. } => linux::retain_proc_fd(file, pid),
        FdKind::Tty | FdKind::PtySlave { .. }
        | FdKind::LinuxFramebuffer { .. } => true,
        FdKind::None => false,
    }
}

/// Allocate an FD in the current thread's FD table.
pub fn current_fd_alloc(kind: FdKind) -> Option<u32> {
    with_current_fd_table(|t| t.alloc(kind)).flatten()
}

/// The same for a file of a Windows program, which may have more of them.
pub(crate) fn current_fd_alloc_windows(kind: FdKind) -> Option<u32> {
    with_current_fd_table(|t| {
        t.limit = crate::fs::fd_table::MAX_WINDOWS_FDS;
        t.alloc(kind)
    }).flatten()
}

/// Detect an exhausted table before an open can create or truncate a file.
/// The final allocation still checks the limit under the table lock.
pub(crate) fn current_fd_table_full() -> bool {
    with_current_fd_table(|table| {
        table.entries.len() >= table.limit
            && table.entries[..table.limit].iter().all(|e| e.kind != FdKind::None)
    }).unwrap_or(true)
}

/// How many descriptors this process can have, and up to where it can raise that
pub(crate) fn current_fd_limits() -> (usize, usize) {
    with_current_fd_table(|t| (t.limit, t.hard_limit)).unwrap_or((0, 0))
}

/// False if the process may not have these limits
pub(crate) fn current_fd_set_limits(limit: usize, hard: usize) -> bool {
    with_current_fd_table(|t| t.set_limits(limit, hard)).unwrap_or(false)
}

/// This process has room for more descriptors than programs usually get. It
/// must not take the last places of tables that all programs share, or a few
/// of these could keep the desktop from opening anything. A table does not
/// shrink, so this stays true once it was.
pub(crate) fn current_fd_many() -> bool {
    current_fd_end() > crate::fs::fd_table::MAX_FDS
}

/// One more than the highest descriptor that can be open
pub(crate) fn current_fd_end() -> usize {
    with_current_fd_table(|t| t.entries.len()).unwrap_or(0)
}

/// Publish both endpoints and their initial flags together. A fork must
/// not observe half a pair or a temporary clear close-on-exec bit.
pub(crate) fn current_fd_alloc_pair(
    kinds: [FdKind; 2],
    flags: crate::fs::fd_table::FdFlags,
) -> Option<[u32; 2]> {
    with_current_fd_table(|table| {
        let first = table.alloc(kinds[0])?;
        let Some(second) = table.alloc(kinds[1]) else {
            table.close(first);
            return None;
        };
        for fd in [first, second] {
            table.entries[fd as usize].flags = flags;
        }
        Some([first, second])
    }).flatten()
}

/// Roll back a failed copy to userspace without closing a descriptor a
/// sibling may already have reused. The caller releases the removed kind.
pub(crate) fn current_fd_close_if(fd: u32, kind: FdKind) -> bool {
    with_current_fd_table(|table| {
        if table.get(fd).is_some_and(|entry| entry.kind == kind) {
            table.close(fd);
            true
        } else {
            false
        }
    }).unwrap_or(false)
}

/// Publish descriptor and flags together. A concurrent fork or exec must
/// never observe a newly accepted socket before its close-on-exec bit.
pub(crate) fn current_fd_alloc_flags(kind: FdKind, flags: crate::fs::fd_table::FdFlags) -> Option<u32> {
    with_current_fd_table(|table| {
        let fd = table.alloc(kind)?;
        table.entries[fd as usize].flags = flags;
        Some(fd)
    }).flatten()
}

/// Close an FD in the current thread's FD table.
/// Returns the old FdKind for cleanup (decref, etc.), or None if invalid.
pub fn current_fd_close(fd: u32) -> Option<FdKind> {
    with_current_fd_table(|t| t.close(fd)).flatten()
}

/// Look up an FD in the current thread's FD table.
#[inline]
pub fn current_fd_get(fd: u32) -> Option<FdEntry> {
    with_current_fd_table(|t| t.get(fd).copied()).flatten()
}

/// Compare native IDs and namespace objects, never values rendered as the
/// overflow UID. A fork copies its root seal but keeps the mount namespace.
fn linux_metadata_view(caller: &Thread, target: &Thread) -> bool {
    if !caller.abi.is_linux() || !target.abi.is_linux()
        || target.state == ThreadState::Terminated || target.page_directory.is_none()
    {
        return false;
    }
    if caller.page_directory == target.page_directory {
        return true;
    }
    let (a, b) = (&caller.linux_identity, &target.linux_identity);
    b.dumpable && b.permitted & !a.effective == 0
        && [target.uid, target.linux_real_uid, target.linux_saved_uid, target.linux_fs_uid]
            == [caller.linux_fs_uid; 4]
        && [target.gid, target.linux_real_gid, target.linux_saved_gid, target.linux_fs_gid]
            == [caller.linux_fs_gid; 4]
        && a.scope.as_deref().map(core::ptr::from_ref) == b.scope.as_deref().map(core::ptr::from_ref)
        && a.sealed() == b.sealed() && caller.linux_rootfs == target.linux_rootfs
}

fn linux_socket_view(caller: &Thread, target: &Thread) -> bool {
    let (a, b) = (&caller.linux_identity, &target.linux_identity);
    linux_metadata_view(caller, target) && (caller.page_directory == target.page_directory
        || (a.pids.as_deref().map(core::ptr::from_ref) == b.pids.as_deref().map(core::ptr::from_ref)
            && a.mounts.as_deref().map(core::ptr::from_ref) == b.mounts.as_deref().map(core::ptr::from_ref)))
}

/// Address space of a process whose memory layout the caller may see, as a
/// debugger does: its own, or one of the same user in the same namespaces
/// with no more rights that did not withdraw the permission.
pub(crate) fn linux_visible_space(tid: u32) -> Option<crate::memory::address::PhysAddr> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let caller = &sched.threads[sched.current_idx(get_cpu_id())?];
    let target = &sched.threads[sched.find_idx(tid)?];
    let (a, b) = (&caller.linux_identity, &target.linux_identity);
    let own = caller.page_directory == target.page_directory;
    let more = target.uid == 0 && b.root_permitted & !a.root_effective != 0;
    if !linux_socket_view(caller, target) || (!own && more) {
        return None;
    }
    target.page_directory
}

/// The working directory of a process that the caller may inspect, as a
/// path in the root directory that both have.
pub(crate) fn linux_visible_cwd(tid: u32) -> Option<alloc::string::String> {
    linux_visible_space(tid)?;
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let caller = &sched.threads[sched.current_idx(get_cpu_id())?];
    let target = &sched.threads[sched.find_idx(tid)?];
    let text = |bytes: &[u8]| {
        let len = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        core::str::from_utf8(&bytes[..len]).ok().map(alloc::string::String::from)
    };
    if text(&caller.linux_rootfs) != text(&target.linux_rootfs) { return None; }
    text(&target.cwd).map(|cwd| if cwd.is_empty() { "/".into() } else { cwd })
}

/// A supervisor may inspect a direct child's standard streams even
/// after CLONE_NEWPID and CLONE_NEWNS. Never return an open description.
pub(crate) fn linux_child_stdio(tid: u32, fd: u32) -> Option<FdKind> {
    if fd > 2 { return None; }
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let caller = &sched.threads[sched.current_idx(get_cpu_id())?];
    let target = &sched.threads[sched.find_idx(tid)?];
    let parent = &sched.threads[sched.find_idx(target.parent_tid)?];
    let (a, b) = (&caller.linux_identity, &target.linux_identity);
    if parent.page_directory != caller.page_directory || caller.page_directory.is_none()
        || caller.page_directory == target.page_directory || !linux_metadata_view(caller, target)
        || a.sealed() || (target.uid == 0 && b.root_permitted & !a.root_effective != 0)
        || a.pids.as_ref().is_some_and(|p| !p.contains(b.pids.as_deref()))
    {
        return None;
    }
    let table = target.fd_table.lock();
    Some(table.get(fd)?.kind)
}

/// Validate credentials and namespace membership again on every access.
/// A descriptor inherited from another process does not confer authority.
pub(crate) fn linux_oom_adjustment(tid: u32, change: Option<i16>) -> Option<i16> {
    use crate::task::linux_identity::CAP_SYS_RESOURCE;
    use core::sync::atomic::Ordering;
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let caller = &sched.threads[sched.current_idx(get_cpu_id())?];
    let target = &sched.threads[sched.find_idx(tid)?];
    if !linux_socket_view(caller, target) { return None; }
    let id = &caller.linux_identity;
    let adj = target.linux_identity.oom_adj.as_ref()?;
    let old = adj.load(Ordering::Acquire);
    if let Some(value) = change {
        if !(-1000..=1000).contains(&value) { return None; }
        if value < old && (caller.uid != 0 || id.scope.is_some() || id.sealed()
            || id.root_effective & CAP_SYS_RESOURCE == 0) { return None; }
        adj.store(value, Ordering::Release);
    }
    Some(old)
}

/// One pass for /proc/net/tcp{,6}. Threads usually share the same table.
/// No socket lock may be held across this scheduler snapshot.
pub(crate) fn linux_visible_socket_ids(slots: usize) -> alloc::vec::Vec<bool> {
    let mut ids = alloc::vec![false; slots];
    let guard = SCHEDULER.lock();
    let Some(sched) = guard.as_ref() else { return ids };
    let Some(me) = sched.current_idx(get_cpu_id()) else { return ids };
    let mut previous = None;
    for thread in &sched.threads {
        let ptr = alloc::sync::Arc::as_ptr(&thread.fd_table);
        if previous == Some(ptr) || !linux_socket_view(&sched.threads[me], thread) {
            continue;
        }
        previous = Some(ptr);
        for entry in &thread.fd_table.lock().entries {
            if let FdKind::LinuxSocket { socket_id } = entry.kind {
                if let Some(slot) = ids.get_mut(socket_id.wrapping_sub(1) as usize) {
                    *slot = true;
                }
            }
        }
    }
    ids
}

/// Keep credential checks and FD selection in the same scheduler snapshot.
/// This view never gives another address space an open file description.
fn proc_fds<T>(tid: u32, inspect: impl FnOnce(&FdTable, bool) -> T) -> Option<T> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let caller = &sched.threads[sched.current_idx(get_cpu_id())?];
    let target = &sched.threads[sched.find_idx(tid)?];
    if !linux_socket_view(caller, target) { return None; }
    let table = target.fd_table.lock();
    Some(inspect(&table, caller.page_directory == target.page_directory))
}

pub(crate) fn linux_proc_fd_visible(tid: u32, fd: Option<u32>) -> bool {
    proc_fds(tid, |table, own| fd.is_none_or(|fd| {
        table.get(fd).is_some_and(|e| own || matches!(e.kind, FdKind::LinuxSocket { .. }))
    })).unwrap_or(false)
}

pub(crate) fn linux_proc_socket_id(tid: u32, fd: u32) -> Option<u32> {
    proc_fds(tid, |table, _| match table.get(fd)?.kind {
        FdKind::LinuxSocket { socket_id } => Some(socket_id),
        _ => None,
    })?
}

pub(crate) fn linux_proc_fd_numbers(tid: u32) -> Vec<u32> {
    proc_fds(tid, |table, own| table.entries.iter().enumerate().filter_map(|(fd, entry)| {
        match entry.kind {
            FdKind::None => None,
            FdKind::LinuxSocket { .. } => Some(fd as u32),
            _ if own => Some(fd as u32),
            _ => None,
        }
    }).collect()).unwrap_or_default()
}

/// Look up an FD in another thread's FD table.
pub fn thread_fd_get(tid: u32, fd: u32) -> Option<FdEntry> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let thread = sched.threads.iter().find(|thread| thread.tid == tid)?;
    let entry = thread.fd_table.lock().get(fd).copied();
    entry
}

#[derive(Clone, Copy)]
pub(crate) enum DupTarget {
    Exact(u32),
    AtLeast(u32),
}

pub(crate) enum DupError {
    BadFd,
    Full,
}

/// Publish a complete descriptor in a single critical section. A concurrent
/// fork or F_GETFD sees the old entry or the replacement with its final flags.
/// Never take a backing-resource lock while holding the table spinlock.
pub(crate) fn current_fd_duplicate(
    src: u32,
    dest: DupTarget,
    cloexec: bool,
) -> Result<u32, DupError> {
    use super::release_fd_kind;
    use DupError::{BadFd, Full};
    use DupTarget::{AtLeast, Exact};
    if let Exact(fd) = dest {
        if src == fd {
            return current_fd_get(src).map(|_| fd).ok_or(BadFd);
        }
        if fd as usize >= current_fd_limits().0 {
            return Err(BadFd);
        }
    }

    loop {
        let kind = current_fd_get(src).ok_or(BadFd)?.kind;
        if !try_retain_fd_kind(kind) {
            if current_fd_get(src).is_some_and(|entry| entry.kind != kind) {
                continue;
            }
            return Err(BadFd);
        }
        // A competing close or dup2 may have changed the source while
        // acquiring its reference. Retry only when a new source appeared.
        let result = with_current_fd_table(|table| {
            let Some(mut entry) = table.get(src).copied() else {
                return Some(Err(BadFd));
            };
            if entry.kind != kind {
                return None;
            }
            entry.flags.cloexec = cloexec;
            let (fd, replaced) = match dest {
                Exact(fd) => {
                    if !table.ensure_slot(fd as usize) {
                        return Some(Err(Full));
                    }
                    (fd, table.close(fd).unwrap_or(FdKind::None))
                }
                AtLeast(min) => {
                    let Some(fd) = table.alloc_above(min, kind) else {
                        return Some(Err(Full));
                    };
                    (fd, FdKind::None)
                }
            };
            table.entries[fd as usize] = entry;
            Some(Ok((fd, replaced)))
        }).unwrap_or(Some(Err(BadFd)));
        match result {
            Some(Ok((fd, replaced))) => {
                if let FdKind::File { global_id } = replaced {
                    crate::fs::vfs::ofd::closing(global_id);
                }
                release_fd_kind(&replaced);
                return Ok(fd);
            }
            Some(Err(error)) => {
                release_fd_kind(&kind);
                return Err(error);
            }
            None => release_fd_kind(&kind),
        }
    }
}

/// Allocate an FD at a specific slot in the current thread's FD table.
pub fn current_fd_alloc_at(fd: u32, kind: FdKind) -> bool {
    with_current_fd_table(|t| t.alloc_at(fd, kind)).unwrap_or(false)
}

/// Set or clear the CLOEXEC flag on an FD in the current thread's FD table.
pub fn current_fd_set_cloexec(fd: u32, cloexec: bool) {
    with_current_fd_table(|t| t.set_cloexec(fd, cloexec));
}

/// Mark a range in one critical section. An exec must see the whole change.
pub(crate) fn current_fd_mark_cloexec(first: usize, last: usize) {
    with_current_fd_table(|table| {
        let end = last.saturating_add(1).min(table.entries.len());
        if first >= end { return; }
        for entry in &mut table.entries[first..end] {
            if entry.kind != FdKind::None {
                entry.flags.cloexec = true;
            }
        }
    });
}

/// A CLONE_FILES peer can hold this table even in a different address space.
pub(crate) fn current_fd_table_is_private() -> bool {
    let guard = SCHEDULER.lock();
    let Some(sched) = guard.as_ref() else { return false };
    let Some(i) = sched.current_idx(get_cpu_id()) else { return false };
    alloc::sync::Arc::strong_count(&sched.threads[i].fd_table) == 1
}

/// Set or clear O_NONBLOCK on an FD in the current thread's FD table.
pub fn current_fd_set_nonblock(fd: u32, nonblock: bool) {
    with_current_fd_table(|t| t.set_nonblock(fd, nonblock));
}

/// Update the read/write cursor for an lxe Linux framebuffer FD.
pub fn current_fd_set_linux_fb_position(fd: u32, position: u32) -> bool {
    with_current_fd_table(|t| t.set_linux_fb_position(fd, position)).unwrap_or(false)
}

/// Update the cursor for a lxe Linux proc pseudo-file in the current FD table.
pub fn current_fd_set_linux_proc_position(fd: u32, position: u32) -> bool {
    with_current_fd_table(|t| t.set_linux_proc_position(fd, position)).unwrap_or(false)
}

/// Set the FD table on a thread (for fork child setup). The child is not yet
/// running, so replacing its `Arc` here is safe — the per-CPU pointer is only
/// published when the thread is first switched in.
pub fn set_thread_fd_table(tid: u32, table: FdTable) {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_GET_THREAD_INFO);
    let mut guard = SCHEDULER.lock();
    let sched = match guard.as_mut() {
        Some(s) => s,
        None => return,
    };
    if let Some(thread) = sched.threads.iter_mut().find(|t| t.tid == tid) {
        thread.fd_table = alloc::sync::Arc::new(crate::sync::spinlock::Spinlock::new(table));
    }
}

/// Owner of the POSIX record locks of this process. A fork gets a new one.
pub(crate) fn current_lock_owner(create: bool) -> u64 {
    with_current_fd_table(|table| {
        if create && table.lock_owner == 0 {
            table.lock_owner = crate::fs::vfs::ofd::new_owner();
        }
        table.lock_owner
    }).unwrap_or(0)
}

/// Return the old table so the caller can release resources outside the lock.
pub fn current_fd_close_all() -> Vec<FdEntry> {
    with_current_fd_table(FdTable::close_all).unwrap_or_default()
}

pub fn current_fd_close_cloexec() -> Vec<FdKind> {
    with_current_fd_table(FdTable::close_cloexec).unwrap_or_default()
}

/// Only the final owner detaches storage. No large exit buffer is needed.
pub fn close_all_fds_for_thread(tid: u32) -> Vec<FdEntry> {
    let mut out = Vec::new();
    let mut owner = 0;
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_GET_THREAD_INFO);
    let mut guard = SCHEDULER.lock();
    if let Some(sched) = guard.as_mut() {
        if let Some(idx) = sched.threads.iter().position(|t| t.tid == tid) {
            if sched.threads[idx].fd_table_released {
                return out;
            }
            // Serialize the last-owner decision with clone and other exits.
            // Keep the Arc alive for the per-CPU pointer until switched out.
            sched.threads[idx].fd_table_released = true;
            let table = &sched.threads[idx].fd_table;
            if alloc::sync::Arc::strong_count(table) == 1
                || !sched.threads.iter().any(|t| {
                    !t.fd_table_released && alloc::sync::Arc::ptr_eq(&t.fd_table, table)
                })
            {
                let mut table = table.lock();
                owner = table.lock_owner;
                out = table.close_all();
            }
        }
    }
    drop(guard);
    crate::fs::vfs::ofd::release_owner(owner);
    out
}

/// Install a received descriptor and its flags in the same critical
/// section. A concurrent exec must never observe an unset CLOEXEC bit.
pub(crate) fn current_fd_install(entry: FdEntry) -> Option<u32> {
    with_current_fd_table(|table| {
        let fd = table.alloc(entry.kind)?;
        table.entries[fd as usize] = entry;
        Some(fd)
    }).flatten()
}
