//! Single-ID unprivileged user namespaces for LXE. Namespace capabilities
//! apply to that namespace's own maps only. Host IDs never change here.
use super::*;
use crate::task::{
    linux_identity::{LinuxIdentity, CAP_SETGID, CAP_SETUID, OVERFLOW},
    scheduler,
};
use alloc::format;
use core::sync::atomic::{AtomicBool, Ordering};

/// Set once a namespace shows its owner under another number.
static REMAPPED: AtomicBool = AtomicBool::new(false);
pub const CLONE_NEWNS: u64 = 0x0002_0000;
pub const CLONE_NEWUSER: u64 = 0x1000_0000;
pub const CLONE_NEWPID: u64 = 0x2000_0000;
const VERSION3: u32 = 0x2008_0522;

pub(super) fn child_identity() -> Result<LinuxIdentity, i32> {
    let own = |user| {
        let (r, e, s, fs) = scheduler::current_thread_linux_ids(user);
        if r == e && r == s && r == fs {
            Ok(r)
        } else {
            Err(EPERM)
        }
    };
    scheduler::current_linux_identity()
        .nest(own(true)?, own(false)?)
        .ok_or(EPERM)
}

/// The content of `max_user_namespaces`. Root gets none, see `nest`. Bubblewrap
/// reads this and then uses the rights that root has anyway.
pub(super) fn most_users() -> u32 {
    let root = scheduler::current_thread_uid() == 0 || scheduler::current_thread_gid() == 0;
    if root { 0 } else { 32768 }
}

pub(super) fn unshare(flags: u64) -> u64 {
    if flags == 0 {
        return 0;
    }
    // A worker can unshare its filesystem without changing the user
    // namespace of its peers. forked() detaches the shared umask, root state
    // and working directory before installing a copied table.
    const CLONE_FS: u64 = 0x200;
    if flags & !(CLONE_NEWUSER | CLONE_NEWNS | CLONE_NEWPID | CLONE_FS | netns::CLONE_NEWNET | objects::FLAGS) != 0
        || (flags & (CLONE_NEWUSER | CLONE_NEWPID) != 0 && scheduler::has_live_pd_siblings())
        || (flags & CLONE_NEWPID != 0 && scheduler::current_linux_identity().child_pids.is_some())
    {
        return linux_err(EINVAL);
    }
    let mut identity = if flags & CLONE_NEWUSER != 0 {
        match child_identity() {
            Ok(identity) => identity,
            Err(errno) => return linux_err(errno),
        }
    } else if flags & (CLONE_NEWNS | CLONE_FS) != 0 {
        scheduler::current_linux_identity().forked()
    } else {
        scheduler::current_linux_identity()
    };
    if flags & CLONE_NEWPID != 0 && !identity.unshare_pids(current_linux_id(true)) {
        return linux_err(EPERM);
    }
    if let Err(errno) = objects::create(&mut identity, flags) { return linux_err(errno); }
    if flags & netns::CLONE_NEWNET != 0 {
        identity.network = match netns::create((flags & CLONE_NEWUSER != 0).then_some(&identity)) {
            Ok(ns) => Some(ns),
            Err(errno) => return linux_err(errno),
        };
    }
    if flags & CLONE_NEWNS != 0 && !identity.copy_mounts(current_linux_id(true)) {
        return linux_err(EPERM);
    }
    scheduler::set_linux_identity(scheduler::current_tid(), identity);
    0
}

/// Replace a number from a program by its native ID. u32::MAX names none.
pub(super) fn native_id(value: u32, uid: bool) -> Result<u32, i32> {
    if value == u32::MAX { return Ok(value); }
    let id = scheduler::current_linux_identity();
    id.native(uid, value).map(u32::from).ok_or(if id.scope.is_some() { EPERM } else { EINVAL })
}

/// The number that the calling program sees for one of its native IDs.
pub(super) fn shown_id(native: u32, uid: bool) -> u32 {
    let id = scheduler::current_linux_identity();
    u16::try_from(native).map_or(native, |native| id.shown(uid, native))
}

/// Owners of files keep their native numbers, except for the caller itself.
pub(super) fn shown_owner(native: u32, uid: bool) -> u32 {
    if !REMAPPED.load(Ordering::Acquire) { return native; }
    let id = scheduler::current_linux_identity();
    match u16::try_from(native) {
        Ok(own) if id.scope.is_some() && own != OVERFLOW && id.display(uid, own) == own => id.shown(uid, own),
        _ => native,
    }
}

fn word(bytes: &[u8], i: usize) -> u32 {
    u32::from_ne_bytes(bytes[i * 4..(i + 1) * 4].try_into().unwrap())
}

pub(super) fn bounding(bit: u64, drop: bool) -> u64 {
    use crate::task::linux_identity::{CAP_LAST, CAP_SETPCAP};
    if bit > CAP_LAST as u64 { return linux_err(EINVAL); }
    let mask = 1u64 << bit;
    let mut id = scheduler::current_linux_identity();
    if !drop { return (id.bounding & mask != 0) as u64; }
    if id.scope.is_some() || id.sealed() || current_linux_id(true) != 0
        || id.root_effective & CAP_SETPCAP == 0
    {
        return linux_err(EPERM);
    }
    id.bounding &= !mask;
    scheduler::set_linux_identity(scheduler::current_tid(), id);
    0
}

pub(super) fn capabilities(header: u64, data: u64, write: bool) -> u64 {
    let Some(h) = handlers::helpers::copy_user_bytes(header, 8, 8) else {
        return linux_err(EFAULT);
    };
    let pid = word(&h, 1);
    if word(&h, 0) != VERSION3 {
        if !handlers::helpers::copy_to_user_bytes(header, &VERSION3.to_ne_bytes(), 4) {
            return linux_err(EFAULT);
        }
        return if !write && data == 0 {
            0
        } else {
            linux_err(EINVAL)
        };
    }
    if pid != 0 && pid != scheduler::linux_pid_visible(scheduler::current_tid()) {
        return linux_err(EPERM);
    }
    let mut id = scheduler::current_linux_identity();
    // Initial LXE root is separate from the scoped capability bitmap.
    let initial_root = id.scope.is_none() && current_linux_id(true) == 0;
    if write {
        let Some(d) = handlers::helpers::copy_user_bytes(data, 24, 24) else {
            return linux_err(EFAULT);
        };
        let mask = |i| word(&d, i) as u64 | (word(&d, i + 3) as u64) << 32;
        let (eff, perm, inher) = (mask(0), mask(1), mask(2));
        let allowed = if initial_root { id.root_permitted } else { id.permitted };
        if inher != 0 || (eff & !perm) != 0 || (perm & !allowed) != 0 {
            return linux_err(EPERM);
        }
        if initial_root {
            id.root_effective = eff;
            id.root_permitted = perm;
        } else {
            id.effective = eff;
            id.permitted = perm;
        }
        scheduler::set_linux_identity(scheduler::current_tid(), id);
    } else {
        let (eff, perm) = if initial_root {
            (id.root_effective, id.root_permitted)
        } else {
            (id.effective, id.permitted)
        };
        let mut bytes = [0; 24];
        for (i, value) in [eff, perm, 0, eff >> 32, perm >> 32, 0]
            .into_iter()
            .enumerate()
        {
            bytes[i * 4..(i + 1) * 4].copy_from_slice(&(value as u32).to_ne_bytes());
        }
        if !handlers::helpers::copy_to_user_bytes(data, &bytes, 24) {
            return linux_err(EFAULT);
        }
    }
    0
}

pub(super) fn map_content(file: u16, owner: u32) -> Vec<u8> {
    let identity = scheduler::current_linux_identity();
    let ns = identity.scope.as_ref();
    if ns.map_or(0, |n| n.id) != owner {
        return Vec::new();
    }
    if file == LINUX_PROC_SETGROUPS {
        return if ns.is_some_and(|s| s.groups_denied()) {
            b"deny\n".to_vec()
        } else {
            b"allow\n".to_vec()
        };
    }
    let Some(ns) = ns else {
        return b"         0          0 4294967295\n".to_vec();
    };
    let uid = file == LINUX_PROC_UID_MAP;
    if !ns.mapped(uid) {
        return Vec::new();
    }
    let (inside, outside) = ns.mapping(uid);
    format!("{:10} {:10} {:10}\n", inside, outside, 1).into_bytes()
}

pub(super) fn write_map(file: u16, owner: u32, ptr: u64, len: u64) -> u64 {
    if !(1..=64).contains(&len) {
        return linux_err(EINVAL);
    }
    let identity = scheduler::current_linux_identity();
    let Some(ns) = identity.scope.as_ref() else {
        return linux_err(EPERM);
    };
    if owner != ns.id {
        return linux_err(EPERM);
    }
    let Some(bytes) = handlers::helpers::copy_user_bytes(ptr, len as usize, 64) else {
        return linux_err(EFAULT);
    };
    let Ok(data) = core::str::from_utf8(&bytes) else {
        return linux_err(EINVAL);
    };
    let line = data.strip_suffix('\n').unwrap_or(data);
    let ok = if file == LINUX_PROC_SETGROUPS {
        if line != "deny" {
            return linux_err(EINVAL);
        }
        identity.effective & CAP_SETGID != 0 && ns.deny_groups()
    } else {
        let user = file == LINUX_PROC_UID_MAP;
        let need = if user { CAP_SETUID } else { CAP_SETGID };
        if identity.effective & need == 0 {
            return linux_err(EPERM);
        }
        if line.contains('\n') {
            return linux_err(EINVAL);
        }
        let mut words = line.split_ascii_whitespace();
        let mut num = || words.next().and_then(|w| w.parse::<u32>().ok());
        let (Some(a), Some(b), Some(count)) = (num(), num(), num()) else {
            return linux_err(EINVAL);
        };
        if words.next().is_some() {
            return linux_err(EINVAL);
        }
        let mapped = ns.map(user, a, b, count);
        if mapped && a != if user { ns.uid } else { ns.gid } as u32 {
            REMAPPED.store(true, Ordering::Release);
        }
        mapped
    };
    if ok {
        len
    } else {
        linux_err(EPERM)
    }
}

pub(super) fn task_exists(pid: u32) -> bool {
    scheduler::linux_pid_native(pid).is_some_and(scheduler::thread_exists)
}

/// LXE currently supports a deliberately narrow chroot target. The
/// process-private procfs fdinfo directory cannot contain subdirectories
/// or allow file creation. Seal the root permanently for its CLONE_FS users.
pub(super) fn chroot(path_ptr: u64) -> u64 {
    let identity = scheduler::current_linux_identity();
    let Some(root) = identity.root.as_ref() else {
        return linux_err(EPERM);
    };
    let allowed = if identity.scope.is_some() {
        identity.effective & crate::task::linux_identity::CAP_SYS_CHROOT != 0
    } else {
        scheduler::linux_capable(crate::task::linux_identity::CAP_SYS_CHROOT)
    };
    if !allowed {
        return linux_err(EPERM);
    }
    let Some(path) = handlers::helpers::read_user_str_safe(path_ptr) else {
        return linux_err(EFAULT);
    };
    if path.trim_end_matches('/') != "/proc/self/fdinfo" {
        return linux_err(EOPNOTSUPP);
    }
    root.seal();
    0
}

/// A sealed filesystem has no path-addressable files. Existing descriptors
/// remain usable. A pre-opened procfs directory only permits inspection of
/// the caller's own threads and open descriptors, never opening their targets.
/// New syscalls fail closed until reviewed for path access.
pub(super) fn restricted(nr: u64, a: u64, b: u64, c: u64, d: u64) -> Option<u64> {
    use crate::fs::fd_table::FdKind;
    Some(match nr {
        LINUX_SYS_GETCWD => {
            if b < 2 {
                linux_err(34)
            } else if handlers::helpers::copy_to_user_bytes(a, b"/\0", 2) {
                2
            } else {
                linux_err(EFAULT)
            }
        }
        LINUX_SYS_CHDIR => {
            if handlers::helpers::read_user_str_safe(a) == Some("/") {
                0
            } else {
                linux_err(ENOENT)
            }
        }
        LINUX_SYS_OPENAT | LINUX_SYS_NEWFSTATAT => {
            let Some(name) = handlers::helpers::read_user_str_safe(b) else {
                return Some(linux_err(EFAULT));
            };
            let fd = a as u32;
            let name = String::from(name);
            if nr == LINUX_SYS_NEWFSTATAT && name.is_empty() && d & LINUX_AT_EMPTY_PATH != 0 {
                return Some(linux_fstat(fd, c));
            }
            let Some(FdKind::LinuxProc { file, pid, .. }) =
                scheduler::current_fd_get(fd).map(|f| f.kind)
            else {
                return Some(linux_err(ENOENT));
            };
            if nr == LINUX_SYS_OPENAT {
                const LINUX_O_DIRECTORY: u64 = 0x1_0000;
                const LINUX_O_CLOEXEC: u64 = 0x8_0000;
                if file == LINUX_PROC_ROOT_DIR
                    && name == "."
                    && c & LINUX_O_DIRECTORY != 0
                    && c & !(LINUX_O_DIRECTORY | LINUX_O_CLOEXEC) == 0
                {
                    // A fresh description of this SAME pre-opened directory,
                    // with an independent offset. No pathname resolution.
                    linux_open_proc_file("/proc", LINUX_PROC_ROOT_DIR, 0, c)
                } else if file == LINUX_PROC_ROOT_DIR
                    && name.trim_end_matches('/') == "self/fd"
                    && c & 3 == 0
                {
                    linux_open_proc_file(
                        "/proc/self/fd",
                        LINUX_PROC_PID_FD_DIR,
                        scheduler::current_tid(),
                        c,
                    )
                } else {
                    linux_err(ENOENT)
                }
            } else if !handlers::helpers::is_user_range_accessible(c, 144) {
                linux_err(EFAULT)
            } else if file == LINUX_PROC_ROOT_DIR && name.trim_end_matches('/') == "self/task" {
                linux_write_proc_stat(c, LINUX_PROC_TASK, scheduler::current_tid())
            } else if file == LINUX_PROC_PID_FD_DIR && pid == scheduler::current_tid() {
                match name.parse::<u32>() {
                    Ok(target) => linux_fstat(target, c),
                    Err(_) => linux_err(ENOENT),
                }
            } else {
                linux_err(ENOENT)
            }
        }
        // An anonymous non-executable buffer has no filesystem target.
        // Leave validation, quotas and fd allocation to memfd_create.
        LINUX_SYS_MEMFD_CREATE if b as u32 & io::MFD_NOEXEC_SEAL != 0 => return None,
        LINUX_SYS_READ
        | LINUX_SYS_WRITE
        | LINUX_SYS_CLOSE
        | LINUX_SYS_FSTAT
        | LINUX_SYS_LSEEK
        | LINUX_SYS_PREAD64
        | LINUX_SYS_PWRITE64
        | LINUX_SYS_READV
        | LINUX_SYS_WRITEV
        | LINUX_SYS_PREADV
        | LINUX_SYS_PWRITEV
        | LINUX_SYS_PREADV2
        | LINUX_SYS_PWRITEV2
        | LINUX_SYS_DUP
        | LINUX_SYS_DUP2
        | LINUX_SYS_DUP3
        | LINUX_SYS_FCNTL
        | LINUX_SYS_IOCTL
        | LINUX_SYS_FLOCK
        | LINUX_SYS_FTRUNCATE
        | LINUX_SYS_FALLOCATE
        | LINUX_SYS_FSYNC
        | LINUX_SYS_FDATASYNC
        | LINUX_SYS_FADVISE64
        | LINUX_SYS_GETDENTS
        | LINUX_SYS_GETDENTS64
        | LINUX_SYS_EPOLL_CREATE
        | LINUX_SYS_EPOLL_CREATE1
        | LINUX_SYS_EPOLL_CTL
        | LINUX_SYS_EPOLL_WAIT
        | LINUX_SYS_EPOLL_PWAIT
        | LINUX_SYS_EVENTFD
        | LINUX_SYS_EVENTFD2
        | LINUX_SYS_SIGNALFD
        | LINUX_SYS_SIGNALFD4
        | LINUX_SYS_PIPE
        | LINUX_SYS_PIPE2
        | LINUX_SYS_POLL
        | LINUX_SYS_PPOLL
        | LINUX_SYS_SELECT
        | LINUX_SYS_PSELECT6
        | LINUX_SYS_SOCKETPAIR
        | LINUX_SYS_SENDTO
        | LINUX_SYS_RECVFROM
        | LINUX_SYS_SENDMSG
        | LINUX_SYS_RECVMSG
        | LINUX_SYS_RECVMMSG
        | LINUX_SYS_EPOLL_PWAIT2
        | LINUX_SYS_SENDMMSG
        | LINUX_SYS_SHUTDOWN
        | LINUX_SYS_GETSOCKNAME
        | LINUX_SYS_GETPEERNAME
        | LINUX_SYS_SETSOCKOPT
        | LINUX_SYS_GETSOCKOPT
        | LINUX_SYS_BRK
        | LINUX_SYS_MMAP
        | LINUX_SYS_MPROTECT
        | LINUX_SYS_MUNMAP
        | LINUX_SYS_MREMAP
        | LINUX_SYS_MSYNC
        | LINUX_SYS_MINCORE
        | LINUX_SYS_MLOCK
        | LINUX_SYS_MLOCK2
        | LINUX_SYS_MUNLOCK
        | LINUX_SYS_MADVISE
        | LINUX_SYS_FUTEX
        | LINUX_SYS_SIGALTSTACK
        | LINUX_SYS_RT_SIGACTION
        | LINUX_SYS_RT_SIGPROCMASK
        | LINUX_SYS_RT_SIGRETURN
        | LINUX_SYS_RT_SIGPENDING
        | LINUX_SYS_RT_SIGTIMEDWAIT
        | LINUX_SYS_RT_SIGSUSPEND
        | LINUX_SYS_KILL
        | LINUX_SYS_TGKILL
        | LINUX_SYS_TKILL
        | LINUX_SYS_RT_SIGQUEUEINFO
        | LINUX_SYS_RT_TGSIGQUEUEINFO
        | LINUX_SYS_SCHED_YIELD
        | LINUX_SYS_NANOSLEEP
        | LINUX_SYS_PAUSE
        | LINUX_SYS_ALARM
        | LINUX_SYS_GETITIMER
        | LINUX_SYS_SETITIMER
        | LINUX_SYS_TIMER_CREATE
        | LINUX_SYS_TIMER_SETTIME
        | LINUX_SYS_TIMER_GETTIME
        | LINUX_SYS_TIMER_GETOVERRUN
        | LINUX_SYS_TIMER_DELETE
        | LINUX_SYS_ARCH_PRCTL
        | LINUX_SYS_GETPID
        | LINUX_SYS_GETTID
        | LINUX_SYS_GETPPID
        | LINUX_SYS_SET_TID_ADDRESS
        | LINUX_SYS_SET_ROBUST_LIST
        | LINUX_SYS_GET_ROBUST_LIST
        | LINUX_SYS_CLONE
        | LINUX_SYS_CLONE3
        | LINUX_SYS_FORK
        | LINUX_SYS_VFORK
        | LINUX_SYS_UNAME
        | LINUX_SYS_SYSINFO
        | LINUX_SYS_WAIT4
        | LINUX_SYS_WAITID
        | LINUX_SYS_EXIT
        | LINUX_SYS_EXIT_GROUP
        | LINUX_SYS_GETTIMEOFDAY
        | LINUX_SYS_GETRLIMIT
        | LINUX_SYS_GETRUSAGE
        | LINUX_SYS_TIMES
        | LINUX_SYS_GETUID
        | LINUX_SYS_GETGID
        | LINUX_SYS_GETEUID
        | LINUX_SYS_GETEGID
        | LINUX_SYS_GETGROUPS
        | LINUX_SYS_GETRESUID
        | LINUX_SYS_GETRESGID
        | LINUX_SYS_GETPGID
        | LINUX_SYS_GETPGRP
        | LINUX_SYS_GETSID
        | LINUX_SYS_SETSID
        | LINUX_SYS_GETPRIORITY
        | LINUX_SYS_CAPGET
        | LINUX_SYS_CAPSET
        | LINUX_SYS_PRCTL
        | LINUX_SYS_SETRLIMIT
        | LINUX_SYS_TIME
        | LINUX_SYS_GETCPU
        | LINUX_SYS_SCHED_GETAFFINITY
        | LINUX_SYS_CLOCK_GETTIME
        | LINUX_SYS_CLOCK_GETRES
        | LINUX_SYS_CLOCK_NANOSLEEP
        | LINUX_SYS_PRLIMIT64
        | LINUX_SYS_GETRANDOM
        | LINUX_SYS_RSEQ => return None,
        _ => linux_err(ENOENT),
    })
}
