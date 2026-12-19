//! Restricted AXE process interface for the read-only system runtime.
use super::*;
pub(super) mod binder;

fn system_member(path: &str) -> bool {
    let Some(name) = path
        .strip_prefix("/system/lib64/")
        .or_else(|| path.strip_prefix("/system/bin/"))
    else {
        return false;
    };
    !name.is_empty()
        && !name.starts_with('.')
        && name.len() <= 120
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
}

fn runtime_fd(fd: u64) -> bool {
    (3..=u32::MAX as u64).contains(&fd)
        && linux_fd_path(fd as u32)
            .is_ok_and(|p| p.strip_prefix("/System/axe").is_some_and(system_member))
}

fn open(ptr: u64, flags: u64) -> u64 {
    const CLOEXEC: u64 = 0o2000000;
    const NOFOLLOW: u64 = 0o400000;
    const DIRECTORY: u64 = 0o200000;
    let Some(raw) = handlers::helpers::read_user_str_safe(ptr) else {
        return linux_err(EFAULT);
    };
    if raw == "/dev/binder" {
        return binder::open(flags).unwrap_or_else(linux_err);
    }
    if flags & !(CLOEXEC | NOFOLLOW | DIRECTORY | opath::O_PATH) != 0 {
        return linux_err(EACCES);
    }
    let path = String::from(raw);
    if !system_member(&path) && !(path == "/system/lib64" && flags & opath::O_PATH != 0) {
        return linux_err(ENOENT);
    }
    let native = alloc::format!("/System/axe{}", path);
    if !crate::fs::vfs::tmpfs::native_path(&native)
        || !matches!(linux_resolve_translated_path(&native, true, false),Ok(real) if real == native)
    {
        return linux_err(ENOENT);
    }
    fs::linux_open_translated(&native, flags, &path, 0)
}

fn readlink(ptr: u64, dst: u64, len: u64) -> u64 {
    let Some(path) = handlers::helpers::read_user_str_safe(ptr) else {
        return linux_err(EFAULT);
    };
    let Some(fd) = path
        .strip_prefix("/proc/self/fd/")
        .and_then(|v| v.parse::<u32>().ok())
    else {
        return linux_err(ENOENT);
    };
    if fd < 3 || len == 0 {
        return linux_err(EINVAL);
    }
    if let Some(Ok(target)) = linux_proc_readlink(path) {
        if system_member(&target) || target == "/system/lib64" {
            return linux_copy_readlink_target(&target, dst, len);
        }
    }
    linux_err(ENOENT)
}

pub(in crate::syscall) fn dispatch(regs: &mut SyscallRegs) -> u64 {
    if let Some(result) = binder::dispatch(regs) {
        return result.unwrap_or_else(linux_err);
    }
    // Only the trusted system runtime is visible during bootstrap.
    let allowed = match regs.rax {
        LINUX_SYS_OPENAT => return open(regs.rsi, regs.rdx),
        LINUX_SYS_READLINKAT => return readlink(regs.rsi, regs.rdx, regs.r10),
        LINUX_SYS_READ => regs.rdi == 0 || runtime_fd(regs.rdi),
        LINUX_SYS_CLOSE | LINUX_SYS_FSTAT | LINUX_SYS_FSTATFS => regs.rdi >= 3,
        LINUX_SYS_PREAD64 => runtime_fd(regs.rdi),
        LINUX_SYS_FCNTL => regs.rsi == 3, // F_GETFL
        LINUX_SYS_RT_SIGACTION | LINUX_SYS_RT_SIGPROCMASK | LINUX_SYS_GETUID => true,
        LINUX_SYS_SCHED_GETAFFINITY => regs.rdi == 0,
        LINUX_SYS_FUTEX => regs.rsi & 128 != 0, // private to this process
        LINUX_SYS_WRITE | LINUX_SYS_WRITEV => matches!(regs.rdi, 1 | 2),
        // Bionic sets up thread-local storage, alternate signal stack and
        // read-only relocations before invoking an activity.
        LINUX_SYS_ARCH_PRCTL => regs.rdi == LINUX_ARCH_SET_FS && regs.rsi < (1u64 << 47),
        LINUX_SYS_MPROTECT => regs.rdx & !(LINUX_PROT_READ | LINUX_PROT_WRITE) == 0,
        LINUX_SYS_SET_TID_ADDRESS | LINUX_SYS_SIGALTSTACK => true,
        LINUX_SYS_SCHED_GETSCHEDULER => regs.rdi == 0,
        LINUX_SYS_MMAP => {
            const MAP_NORESERVE: u64 = 0x4000;
            let flags = regs.r10 & !(MAP_NORESERVE | LINUX_MAP_FIXED);
            let rw = LINUX_PROT_READ | LINUX_PROT_WRITE;
            if flags == (LINUX_MAP_PRIVATE | LINUX_MAP_ANONYMOUS) {
                regs.rdx & !rw == 0
            } else {
                flags == LINUX_MAP_PRIVATE
                    && (regs.rdx & !rw == 0 || regs.rdx == (LINUX_PROT_READ | LINUX_PROT_EXEC))
                    && runtime_fd(regs.r8)
            }
        }
        LINUX_SYS_MUNMAP
        | LINUX_SYS_BRK
        | LINUX_SYS_EXIT
        | LINUX_SYS_EXIT_GROUP
        | LINUX_SYS_GETPID
        | LINUX_SYS_GETTID
        | LINUX_SYS_CLOCK_GETTIME
        | LINUX_SYS_NANOSLEEP
        | LINUX_SYS_GETRANDOM
        | LINUX_SYS_SCHED_YIELD => true,
        _ => false,
    };
    if !allowed {
        crate::serial_verbose_println!("axe: denied syscall {}", regs.rax);
        return linux_err(ENOSYS);
    }
    super::dispatch(regs)
}
