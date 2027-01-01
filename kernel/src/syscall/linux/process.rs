use super::*;
use crate::sync::spinlock::Spinlock;
use core::sync::atomic::{AtomicU32, Ordering};

static WAIT4_DEBUG_SEQ: AtomicU32 = AtomicU32::new(0);

const FUTEX_WAIT: u64 = 0;
const FUTEX_WAKE: u64 = 1;
const FUTEX_REQUEUE: u64 = 3;
const FUTEX_CMP_REQUEUE: u64 = 4;
const FUTEX_WAKE_OP: u64 = 5;
const FUTEX_LOCK_PI: u64 = 6;
const FUTEX_UNLOCK_PI: u64 = 7;
const FUTEX_TRYLOCK_PI: u64 = 8;
const FUTEX_LOCK_PI2: u64 = 13;
const FUTEX_WAIT_BITSET: u64 = 9;
const FUTEX_WAKE_BITSET: u64 = 10;
const FUTEX_CMD_MASK: u64 = 0x7f;

/// One FIFO wait queue per futex word, created on demand and dropped when the
/// last waiter leaves. Replaces the former fixed 64-slot/8-waiter hash table,
/// which returned ENOMEM once a process had more than 8 threads blocked on
/// one futex (trivially reached by a thread pool on a contended mutex) or
/// more than 64 distinct futex words system-wide. FIFO order also makes
/// wake-one fair instead of slot-index-ordered.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct FutexKey {
    space: u64,
    address: u64,
}

// Independent Linux processes routinely use identical virtual addresses.
// Only explicitly shared pages are cross-process futex keys, never CoW pages.
pub(super) fn futex_key(address: u64, private: bool) -> FutexKey {
    #[cfg(target_arch = "x86_64")]
    if !private && address < 1u64 << 47 {
        use crate::memory::{address::VirtAddr, virtual_mem as vm};
        let va = VirtAddr::new(address);
        if vm::read_pte(va) & vm::PTE_SHARED != 0 {
            if let Some(physical) = vm::virt_to_phys(va) {
                return FutexKey { space: 0, address: physical };
            }
        }
    }
    let space = crate::task::scheduler::current_thread_page_directory()
        .map_or(u64::MAX, |pd| pd.as_u64());
    FutexKey { space, address }
}

pub(super) struct LinuxFutexQueue {
    pub(super) key: FutexKey,
    pub(super) waiters: alloc::collections::VecDeque<(u32, u32)>,
}

pub(super) static LINUX_FUTEX_QUEUES: Spinlock<Vec<LinuxFutexQueue>> = Spinlock::new(Vec::new());

#[cfg(target_arch = "x86_64")]
#[inline]
fn current_hw_fs_base() -> u64 {
    unsafe { crate::arch::x86::power::rdmsr(0xC000_0100) }
}

#[cfg(not(target_arch = "x86_64"))]
#[inline]
fn current_hw_fs_base() -> u64 {
    0
}

fn log_errno_probe(tag: &str, fs_base: u64) {
    if fs_base < 0x400 || fs_base > 0x0000_8000_0000_0000 {
        return;
    }
    let mut hits = 0usize;
    let start = fs_base - 0x200;
    let end = fs_base + 0x400;
    let mut addr = start;
    while addr < end && hits < 12 {
        if handlers::helpers::is_user_range_accessible(addr, 4) {
            let value = unsafe { *(addr as *const u32) };
            if value == EINTR as u32 || value == ECHILD as u32 {
                crate::serial_verbose_println!(
                    "lxe linux errno-probe {}: fs={:#x} off={:+#x} value={}",
                    tag,
                    fs_base,
                    (addr as i64).wrapping_sub(fs_base as i64),
                    value
                );
                hits += 1;
            }
        }
        addr += 4;
    }
}

#[inline]
fn should_log_wait4_debug() -> bool {
    let seq = WAIT4_DEBUG_SEQ.fetch_add(1, Ordering::Relaxed);
    seq < 64 || (seq & 0x7f) == 0
}

pub(super) fn linux_unsupported_syscall(
    regs: &SyscallRegs,
    a1: u64,
    a2: u64,
    a3: u64,
    a4: u64,
    a5: u64,
    a6: u64,
) -> u64 {
    crate::serial_verbose_println!(
        "lxe linux: unsupported syscall nr={} rip={:#x} args={:#x},{:#x},{:#x},{:#x},{:#x},{:#x}",
        regs.rax,
        regs.rip,
        a1,
        a2,
        a3,
        a4,
        a5,
        a6
    );
    linux_err(ENOSYS)
}

fn fork_failure() -> u64 {
    if crate::task::scheduler::resources::task_limit_reached() { linux_err(EAGAIN) }
    else { linux_err(ENOMEM) }
}

// Legacy clone ignores this obsolete bit used by musl pthread_create.
// clone3 explicitly rejects it, even when creating a thread.
const CLONE_DETACHED: u64 = 0x0040_0000;

pub(super) fn linux_clone(
    regs: &SyscallRegs,
    flags: u64,
    child_stack: u64,
    parent_tidptr: u64,
    child_tidptr: u64,
    tls: u64,
) -> u64 {
    const CSIGNAL: u64 = 0xff;
    const SIGCHLD: u64 = 17;
    const CLONE_VM: u64 = 0x0000_0100;
    const CLONE_FS: u64 = 0x0000_0200;
    const CLONE_FILES: u64 = 0x0000_0400;
    const CLONE_SIGHAND: u64 = 0x0000_0800;
    const CLONE_VFORK: u64 = 0x0000_4000;
    const CLONE_THREAD: u64 = 0x0001_0000;
    const CLONE_SYSVSEM: u64 = 0x0004_0000;
    const CLONE_SETTLS: u64 = 0x0008_0000;
    const CLONE_PARENT_SETTID: u64 = 0x0010_0000;
    const CLONE_CHILD_CLEARTID: u64 = 0x0020_0000;
    const CLONE_CHILD_SETTID: u64 = 0x0100_0000;
    const SUPPORTED_THREAD_FLAGS: u64 = CSIGNAL
        | CLONE_VM
        | CLONE_FS
        | CLONE_FILES
        | CLONE_SIGHAND
        | CLONE_THREAD
        | CLONE_SYSVSEM
        | CLONE_SETTLS
        | CLONE_PARENT_SETTID
        | CLONE_CHILD_CLEARTID
        | CLONE_DETACHED
        | CLONE_CHILD_SETTID;

    // A regular fork cannot substitute for isolation. Like Linux without
    // namespace support, reject these flags before selecting any clone path.
    // CLONE_NEWNS and CLONE_NEWCGROUP through CLONE_NEWNET.
    const NAMESPACE_FLAGS: u64 = 0x0002_0000 | 0x7e00_0000;
    const CLONE_PARENT: u64 = 0x8000;
    let new_user = flags & namespace::CLONE_NEWUSER != 0;
    let new_pid = flags & namespace::CLONE_NEWPID != 0;
    let clone_parent = if flags & CLONE_PARENT != 0 {
        use crate::task::scheduler;
        let parent = scheduler::current_parent_tid();
        if new_pid || parent == 0 || !scheduler::thread_exists(parent)
            || scheduler::current_linux_identity().is_init(scheduler::linux_process_id()) {
            return linux_err(EINVAL);
        }
        Some(parent)
    } else { None };
    if (new_pid || flags & CLONE_THREAD != 0)
        && crate::task::scheduler::current_linux_identity().child_pids.is_some() {
        return linux_err(EINVAL);
    }
    let new_network = flags & netns::CLONE_NEWNET != 0;
    let new_mounts = flags & namespace::CLONE_NEWNS != 0;
    const IMPLEMENTED_NS: u64 = namespace::CLONE_NEWUSER | namespace::CLONE_NEWPID | namespace::CLONE_NEWNS | netns::CLONE_NEWNET | objects::FLAGS;
    #[cfg(not(target_arch = "x86_64"))]
    if flags & IMPLEMENTED_NS != 0 { return linux_err(EINVAL); }
    if flags & (NAMESPACE_FLAGS & !IMPLEMENTED_NS) != 0 {
        crate::serial_verbose_println!("lxe linux clone: unsupported namespaces flags={:#x}", flags);
        return linux_err(EINVAL);
    }
    if (flags & IMPLEMENTED_NS != 0) && flags & !(IMPLEMENTED_NS | CSIGNAL | CLONE_CHILD_SETTID
        | CLONE_CHILD_CLEARTID | CLONE_PARENT_SETTID) != 0 {
        return linux_err(EINVAL);
    }
    let signal = flags & CSIGNAL;
    if signal != 0 && signal != SIGCHLD {
        return linux_err(EINVAL);
    }
    // Only independent SIGCHLD children or real thread-group members.
    // Do not feed compat TLS descriptors into the x86-64 vfork path.
    let i386 = regs.cs == 0x1b;
    if i386 {
        let process_flags = CSIGNAL | CLONE_PARENT_SETTID | CLONE_CHILD_SETTID | CLONE_CHILD_CLEARTID;
        if !(signal == SIGCHLD && flags & !process_flags == 0)
            && !(signal == 0 && flags & CLONE_THREAD != 0)
        {
            return linux_err(ENOSYS);
        }
        if child_stack > u32::MAX as u64
            || (flags & CLONE_PARENT_SETTID != 0 && parent_tidptr > (1u64 << 32) - 4)
            || (flags & (CLONE_CHILD_SETTID | CLONE_CHILD_CLEARTID) != 0
                && child_tidptr > (1u64 << 32) - 4)
        {
            return linux_err(EFAULT);
        }
    }

    // glibc posix_spawn supplies its own child stack to clone3/clone.
    // Use the same isolated address space as LXE vfork. In particular
    // this must not take the pthread path or share the FD table on exec.
    // Without CLONE_SETTLS the TLS argument has no meaning, musl leaves junk.
    if flags == (CLONE_VM | CLONE_VFORK | SIGCHLD) {
        let mut child = *regs;
        if child_stack != 0 {
            if child_stack < 16 || !handlers::helpers::is_user_range_accessible(child_stack - 16, 16) {
                return linux_err(EFAULT);
            }
            child.rsp = child_stack;
        }
        return linux_vfork(&child);
    }
    // A vfork helper can share filesystem restrictions without belonging
    // to the parent's pthread group. As with posix_spawn above, use a
    // private copy of memory. TLS and the shared root are set before wake.
    #[cfg(target_arch = "x86_64")]
    if flags == (CLONE_VM | CLONE_VFORK | CLONE_FS | CLONE_SETTLS | SIGCHLD)
        || flags == (CLONE_FS | SIGCHLD)
    {
        let id = crate::task::scheduler::current_linux_identity();
        if id.root.is_none() || crate::task::scheduler::has_live_pd_siblings() {
            return linux_err(EOPNOTSUPP);
        }
        let mut child = *regs;
        if child_stack != 0 {
            if child_stack < 16 || !handlers::helpers::is_user_range_accessible(child_stack - 16, 16) {
                return linux_err(EFAULT);
            }
            child.rsp = child_stack;
        }
        let child_tls = if flags & CLONE_SETTLS != 0 {
            if tls >= 0x0000_8000_0000_0000 { return linux_err(EINVAL); }
            Some(tls)
        } else { None };
        let tid = handlers::sys_fork_scoped(&child, 0, 0, Some(id), child_tls, None);
        return if tid == u32::MAX { fork_failure() } else { tid as u64 };
    }
    if (flags & (CLONE_VM | CLONE_THREAD | CLONE_SETTLS)) != 0 {
        if (flags & !SUPPORTED_THREAD_FLAGS) != 0 {
            crate::serial_verbose_println!(
                "lxe linux clone: unsupported thread flags={:#x} child_stack={:#x} tls={:#x}",
                flags,
                child_stack,
                tls
            );
            return linux_err(ENOSYS);
        }
        if (flags & CLONE_THREAD) != 0 && ((flags & CLONE_VM) == 0 || (flags & CLONE_SIGHAND) == 0)
        {
            return linux_err(EINVAL);
        }
        if (flags & CLONE_SIGHAND) != 0 && (flags & CLONE_VM) == 0 {
            return linux_err(EINVAL);
        }
        if child_stack == 0
            || child_stack >= 0x0000_8000_0000_0000
            || !handlers::helpers::is_user_range_accessible(child_stack.saturating_sub(8), 8)
        {
            return linux_err(EFAULT);
        }
        if (flags & CLONE_PARENT_SETTID) != 0
            && (parent_tidptr == 0
                || !handlers::helpers::is_user_range_writable(parent_tidptr, 4))
        {
            return linux_err(EFAULT);
        }
        let child_set_tidptr = if (flags & CLONE_CHILD_SETTID) != 0 {
            if child_tidptr == 0 || !handlers::helpers::is_user_range_writable(child_tidptr, 4) {
                return linux_err(EFAULT);
            }
            child_tidptr
        } else {
            0
        };
        let clear_child_tidptr = if (flags & CLONE_CHILD_CLEARTID) != 0 {
            if child_tidptr == 0 || !handlers::helpers::is_user_range_writable(child_tidptr, 4) {
                return linux_err(EFAULT);
            }
            child_tidptr
        } else {
            0
        };

        let fs_base = if !i386 && (flags & CLONE_SETTLS) != 0 {
            tls
        } else {
            crate::task::scheduler::current_thread_linux_fs_base()
        };
        #[cfg(target_arch = "x86_64")]
        let gs_base = if i386 && flags & CLONE_SETTLS != 0 {
            match super::i386::tls_base(tls, false) {
                Ok(base) => u64::from(base),
                Err(errno) => return linux_err(errno),
            }
        } else {
            crate::task::scheduler::current_thread_user_gs_base()
        };
        let child_regs = crate::task::loader::ForkChildRegs {
            rbx: regs.rbx,
            rcx: regs.rcx,
            rdx: regs.rdx,
            rsi: regs.rsi,
            rdi: regs.rdi,
            rbp: regs.rbp,
            r8: regs.r8,
            r9: regs.r9,
            r10: regs.r10,
            r11: regs.r11,
            r12: regs.r12,
            r13: regs.r13,
            r14: regs.r14,
            r15: regs.r15,
            rip: regs.rip,
            cs: regs.cs,
            rflags: regs.rflags,
            rsp: child_stack,
            ss: regs.ss,
            fs_base,
            child_tidptr: child_set_tidptr,
        };
        let child_tid = crate::task::scheduler::create_linux_clone_thread(
            child_regs,
            gs_base,
            clear_child_tidptr,
            flags & CLONE_FILES != 0,
            flags & CLONE_FS != 0,
            flags & CLONE_SIGHAND != 0,
        );
        if child_tid == 0 {
            return fork_failure();
        }
        if (flags & CLONE_PARENT_SETTID) != 0 && parent_tidptr != 0 {
            unsafe {
                write_u32(parent_tidptr, 0, child_tid);
            }
        }
        // A fast child can clear the same futex at exit. Publishing its
        // TID after wakeup could leave pthread_join waiting forever.
        crate::task::scheduler::wake_thread(child_tid);
        if super::trace::enabled() {
            crate::serial_verbose_println!(
                "lxe linux clone-thread: tid={} flags={:#x} child_stack={:#x} parent_tidptr={:#x} child_tidptr={:#x} tls={:#x} -> child={}",
                crate::task::scheduler::current_tid(),
                flags,
                child_stack,
                parent_tidptr,
                child_tidptr,
                tls,
                child_tid
            );
        }
        return child_tid as u64;
    }
    // A non-VM clone can supply a private child stack too (glibc clone).
    let mut child_regs = *regs;
    if child_stack != 0 {
        if child_stack < 16 || !handlers::helpers::is_user_range_accessible(child_stack - 16, 16) {
            return linux_err(EFAULT);
        }
        child_regs.rsp = child_stack;
    }

    if (flags & CLONE_PARENT_SETTID) != 0
        && (parent_tidptr == 0 || !handlers::helpers::is_user_range_writable(parent_tidptr, 4))
    {
        return linux_err(EFAULT);
    }
    if flags & (CLONE_CHILD_SETTID | CLONE_CHILD_CLEARTID) != 0
        && (child_tidptr == 0 || !handlers::helpers::is_user_range_writable(child_tidptr, 4))
    {
        return linux_err(EFAULT);
    }
    // CLEARTID is independent of SETTID. Keep the original argument until
    // both requests have been decoded.
    let clear_child_tidptr = if flags & CLONE_CHILD_CLEARTID != 0 { child_tidptr } else { 0 };
    let child_tidptr = if flags & CLONE_CHILD_SETTID != 0 { child_tidptr } else { 0 };

    #[cfg(target_arch = "x86_64")]
    let child_tid = {
        let identity = if flags & IMPLEMENTED_NS != 0 {
            let mut id = if new_user {
                match namespace::child_identity() {
                    Ok(id) => id,
                    Err(errno) => return linux_err(errno),
                }
            } else { crate::task::scheduler::current_linux_identity().forked() };
            if let Err(errno) = objects::create(&mut id, flags) { return linux_err(errno); }
            if new_network {
                id.network = match netns::create(new_user.then_some(&id)) {
                    Ok(network) => Some(network),
                    Err(errno) => return linux_err(errno),
                };
            }
            if new_pid && !id.nest_pids(current_linux_id(true)) { return linux_err(EPERM); }
            if new_mounts && !id.copy_mounts(current_linux_id(true)) { return linux_err(EPERM); }
            Some(id)
        } else { None };
        handlers::sys_fork_scoped(&child_regs, child_tidptr, clear_child_tidptr, identity, None, clone_parent)
    };
    #[cfg(not(target_arch = "x86_64"))]
    let child_tid = handlers::sys_fork(regs);
    crate::serial_verbose_println!(
        "lxe linux clone: tid={} flags={:#x} child_stack={:#x} child_tidptr={:#x} clear_child_tidptr={:#x} -> child={}",
        crate::task::scheduler::current_tid(),
        flags,
        child_stack,
        child_tidptr,
        clear_child_tidptr,
        child_tid
    );
    if child_tid == u32::MAX {
        return fork_failure();
    }
    if (flags & CLONE_PARENT_SETTID) != 0 && parent_tidptr != 0 {
        unsafe {
            write_u32(parent_tidptr, 0, child_tid);
        }
    }
    child_tid as u64
}

pub(super) fn linux_clone3(regs: &SyscallRegs, args_ptr: u64, size: u64) -> u64 {
    const CLONE_ARGS_MIN_SIZE: u64 = 64;
    const CLONE_ARGS_KNOWN_SIZE: u64 = 88;

    if args_ptr == 0 || size < CLONE_ARGS_MIN_SIZE {
        return linux_err(EINVAL);
    }
    let readable = size.min(CLONE_ARGS_KNOWN_SIZE);
    if !handlers::helpers::is_user_range_accessible(args_ptr, readable) {
        return linux_err(EFAULT);
    }

    let read_arg = |offset: u64| -> u64 {
        if offset + 8 <= readable {
            unsafe { read_u64(args_ptr, offset) }
        } else {
            0
        }
    };

    let flags = read_arg(0);
    if flags & CLONE_DETACHED != 0 {
        return linux_err(EINVAL);
    }
    // glibc pthread_create populates pidfd with the same address as
    // parent_tid even when no descriptor was requested. Only the flag
    // activates the output field; otherwise leave the pointer untouched.
    const CLONE_PIDFD: u64 = 0x1000;
    let child_tid = read_arg(16);
    let parent_tid = read_arg(24);
    let exit_signal = read_arg(32);
    let stack = read_arg(40);
    let stack_size = read_arg(48);
    let tls = read_arg(56);
    let set_tid = read_arg(64);
    let set_tid_size = read_arg(72);
    let cgroup = read_arg(80);

    if flags & CLONE_PIDFD != 0 || set_tid != 0 || set_tid_size != 0 || cgroup != 0 {
        crate::serial_verbose_println!(
            "lxe linux clone3: unsupported flags={:#x} set_tid={:#x} set_tid_size={} cgroup={:#x}",
            flags,
            set_tid,
            set_tid_size,
            cgroup
        );
        return linux_err(ENOSYS);
    }

    let child_stack = if stack != 0 && stack_size != 0 {
        match stack.checked_add(stack_size) {
            Some(value) => value,
            None => return linux_err(EINVAL),
        }
    } else {
        stack
    };
    // The low byte belongs to the exit signal only in legacy clone.
    // clone3's CLONE_NEWTIME flag also occupies this byte.
    if flags & 0xff != 0 || exit_signal > 0xff {
        return linux_err(EINVAL);
    }
    let clone_flags = flags | exit_signal;
    if super::trace::enabled() {
        crate::serial_verbose_println!(
            "lxe linux clone3: flags={:#x} exit_signal={} stack={:#x} size={:#x} tls={:#x}",
            flags,
            exit_signal,
            stack,
            stack_size,
            tls
        );
    }
    linux_clone(regs, clone_flags, child_stack, parent_tid, child_tid, tls)
}

pub(super) fn linux_fork(regs: &SyscallRegs) -> u64 {
    let child_tid = handlers::sys_fork(regs);
    crate::serial_verbose_println!(
        "lxe linux fork: tid={} -> child={}",
        crate::task::scheduler::current_tid(),
        child_tid
    );
    if child_tid == u32::MAX {
        fork_failure()
    } else {
        child_tid as u64
    }
}

pub(super) fn linux_vfork(regs: &SyscallRegs) -> u64 {
    // vfork's shared-address-space/suspended-parent semantics are stricter
    // than fork. A real fork is conservative for early userland tools and
    // avoids corrupting the parent while execve support matures.
    linux_fork(regs)
}

pub(super) fn linux_set_tid_address(tidptr: u64) -> u64 {
    if tidptr != 0 && !handlers::helpers::is_user_range_accessible(tidptr, 4) {
        return linux_err(EFAULT);
    }
    crate::task::scheduler::set_current_thread_linux_clear_child_tid(tidptr);
    crate::task::scheduler::linux_pid_visible(crate::task::scheduler::current_tid()) as u64
}

mod execveat;
pub(super) use execveat::linux_execveat;

pub(super) fn linux_execve(filename_ptr: u64, argv_ptr: u64, envp_ptr: u64) -> u64 {
    let filename = match handlers::helpers::read_user_str_safe(filename_ptr) {
        Some(path) if !path.is_empty() => path,
        Some(_) => return linux_err(ENOENT),
        None => return linux_err(EFAULT),
    };

    // Keep the caller's filename for AT_EXECFN, even if a symlink, shebang
    // or /proc/self/exe causes a different path to be loaded.
    let filename = alloc::string::String::from(filename);
    let mut linux_path = linux_absolute_path(&filename);
    // procfs is virtual. A self-exec (also following fork from a pthread)
    // has to follow the executable recorded by the ELF loader. argv[0] is
    // controlled by the caller and may refer to a completely different file.
    // Re-enter normal resolution inside the caller's LXE root.
    if linux_path.starts_with("/proc/") {
        let Some((LINUX_PROC_PID_EXE, tid)) = linux_proc_node(&linux_path) else {
            return linux_err(ENOENT);
        };
        linux_path = match procfs::executable_path(tid) {
            Ok(path) => path,
            Err(errno) => return linux_err(errno),
        };
    }
    let translated = linux_translate_absolute_path(&linux_path);
    let resolved = match linux_resolve_translated_path(&translated, true, false) {
        Ok(path) => path,
        Err(errno) => return linux_err(errno),
    };

    drop(translated);
    exec_target(filename, linux_path, resolved, None, argv_ptr, envp_ptr)
}

fn exec_target(
    filename: String,
    linux_path: String,
    resolved: String,
    image: Option<crate::task::loader::LinuxImage>,
    argv_ptr: u64,
    envp_ptr: u64,
) -> u64 {
    if crate::task::scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::MacX86_64
        && (image.is_some() || resolved != crate::task::loader::MXE_HOST)
    {
        return linux_err(EACCES); // the host starts every macOS program
    }
    let argv = match read_exec_string_array(argv_ptr, MAX_EXEC_ARG_ENTRIES) {
        Ok(argv) => argv,
        Err(errno) => return linux_err(errno),
    };
    let envp = match read_exec_string_array(envp_ptr, MAX_EXEC_ARG_ENTRIES) {
        Ok(envp) => envp,
        Err(errno) => return linux_err(errno),
    };
    let (exec_linux_path, exec_resolved, argv, data) =
        match resolve_linux_exec_target(linux_path, resolved, argv, image) {
            Ok(target) => target,
            Err(errno) => return linux_err(errno),
        };

    crate::serial_verbose_println!(
        "lxe linux execve: tid={} linux='{}' resolved='{}' argv0='{}' argc={} envc={}",
        crate::task::scheduler::current_tid(),
        exec_linux_path,
        exec_resolved,
        argv.first().map(|s| s.as_str()).unwrap_or(""),
        argv.len(),
        envp.len()
    );

    // Successful exec replaces this stack. Transfer ownership of the exact
    // image whose shebang was checked and release all other scratch buffers.
    drop(exec_linux_path);
    let err = crate::task::loader::exec_current_linux_process(exec_resolved, filename, data, argv, envp);
    crate::serial_verbose_println!("lxe linux execve: failed: {}", err);
    linux_err(exec_loader_errno(err))
}

fn exec_loader_errno(err: &str) -> i32 {
    match err {
        "ELF64 out of memory"
        | "Failed to allocate frame for ELF64 segment"
        | "Failed to map frame for ELF64 segment"
        | "Failed to allocate frame for page range"
        | "lxe execve: failed to create page directory" => ENOMEM,
        "Failed to read program file" | "lxe: rootfs path not found" => ENOENT,
        "Failed to read ELF64 segment" | "Short read of ELF64 segment"
        | "Failed to stat program file" => EIO,
        _ => ENOEXEC,
    }
}

fn resolve_linux_exec_target(
    mut linux_path: String,
    mut resolved: String,
    mut argv: Vec<String>,
    mut image: Option<crate::task::loader::LinuxImage>,
) -> Result<(String, String, Vec<String>, crate::task::loader::LinuxImage), i32> {
    if argv.is_empty() {
        argv.push(linux_path.clone());
    }

    for _ in 0..4 {
        // The first execveat image was authorized and pinned by handle.
        // Subsequent shebang interpreters follow the normal pathname rules.
        let data = if let Some(data) = image.take() {
            data
        } else {
            if let Some(node) = crate::fs::vfs::tmpfs::node(&resolved) {
                if node.quota.noexec || linux_check_access(&node.stat(), 1) != 0 {
                    return Err(EACCES);
                }
            }
            // The program is named by the path that it was loaded with.
            resolved = crate::task::app_id::real_path(&resolved);
            crate::task::loader::LinuxImage::open(&resolved).map_err(exec_loader_errno)?
        };
        let Some((interpreter, interpreter_arg)) = parse_shebang(data.prefix()) else {
            return Ok((linux_path, resolved, argv, data));
        };
        if !interpreter.starts_with('/') {
            return Err(ENOEXEC);
        }

        let interpreter_linux = crate::fs::path::normalize(&interpreter);
        let interpreter_translated = linux_translate_absolute_path(&interpreter_linux);
        let interpreter_resolved =
            linux_resolve_translated_path(&interpreter_translated, true, false)?;

        let script_linux_path = linux_path;
        let mut script_argv = Vec::new();
        script_argv.push(interpreter_linux.clone());
        if let Some(arg) = interpreter_arg {
            script_argv.push(arg);
        }
        script_argv.push(script_linux_path.clone());
        for arg in argv.iter().skip(1) {
            script_argv.push(arg.clone());
        }

        crate::serial_verbose_println!(
            "lxe linux execve: shebang script='{}' interp='{}' resolved='{}' argc={}",
            script_linux_path,
            interpreter_linux,
            interpreter_resolved,
            script_argv.len()
        );

        linux_path = interpreter_linux;
        resolved = interpreter_resolved;
        argv = script_argv;
    }

    Err(ELOOP)
}

fn parse_shebang(data: &[u8]) -> Option<(String, Option<String>)> {
    if data.len() < 2 || data[0] != b'#' || data[1] != b'!' {
        return None;
    }

    let max = data.len().min(256);
    let mut end = 2;
    while end < max && data[end] != b'\n' {
        end += 1;
    }

    let mut start = 2;
    while start < end && matches!(data[start], b' ' | b'\t') {
        start += 1;
    }
    while end > start && matches!(data[end - 1], b' ' | b'\t' | b'\r') {
        end -= 1;
    }
    if start >= end {
        return None;
    }

    let mut interp_end = start;
    while interp_end < end && !matches!(data[interp_end], b' ' | b'\t' | b'\r') {
        interp_end += 1;
    }

    let interpreter = core::str::from_utf8(&data[start..interp_end]).ok()?;
    let mut arg_start = interp_end;
    while arg_start < end && matches!(data[arg_start], b' ' | b'\t') {
        arg_start += 1;
    }
    let interpreter_arg = if arg_start < end {
        Some(String::from(
            core::str::from_utf8(&data[arg_start..end]).ok()?,
        ))
    } else {
        None
    };

    Some((String::from(interpreter), interpreter_arg))
}

/// Maximum argv/envp entries accepted by execve. Linux's MAX_ARG_STRINGS is
/// effectively unbounded (0x7FFFFFFF); the real constraint is ARG_MAX bytes.
/// 64 (the old value) broke any `ls *.deb` / `dpkg --unpack <many>` /
/// `apt-extracttemplates <pkglist>` with more than 64 entries. This is a loop
/// bound; the byte limit below is the binding constraint.
pub(super) const MAX_EXEC_ARG_ENTRIES: usize = 256 * 1024;

/// Maximum combined argv+envp string bytes. Linux ARG_MAX is min(RLIMIT_STACK/4,
/// ...) ≈ 2 MiB for an 8 MiB stack; we use 2 MiB. The initial-stack builder
/// additionally bounds-checks against the actually mapped 8 MiB stack, so this
/// can never overflow the stack — it only rejects oversized arg lists cleanly.
pub(super) const MAX_EXEC_ARG_BYTES: usize = 2 * 1024 * 1024;

/// One argument, with its zero byte at most as long as on Linux. A longer one
/// is refused as there, never cut: it may be a whole script after `sh -c`.
fn read_exec_string(ptr: u64) -> Result<String, i32> {
    const MAX_ARG_STRLEN: usize = 128 * 1024;
    let mut bytes = Vec::new();
    while bytes.len() < MAX_ARG_STRLEN {
        // Up to the end of the page, the next one may not be there.
        let at = ptr.checked_add(bytes.len() as u64).ok_or(EFAULT)?;
        let done = bytes.len();
        let room = (4096 - (at & 4095) as usize).min(MAX_ARG_STRLEN - done);
        if !handlers::helpers::append_user_bytes(&mut bytes, at, room) {
            return Err(EFAULT);
        }
        if let Some(end) = bytes[done..].iter().position(|&b| b == 0) {
            bytes.truncate(done + end);
            return String::from_utf8(bytes).map_err(|_| EFAULT);
        }
    }
    Err(E2BIG)
}

fn read_exec_string_array(ptr: u64, max_entries: usize) -> Result<Vec<String>, i32> {
    if ptr == 0 {
        return Ok(Vec::new());
    }
    let mut out = Vec::<String>::new();
    let mut total = 0usize;
    let width = if compat32() { 4 } else { 8 };
    for i in 0..max_entries {
        let slot = ptr.checked_add((i as u64) * width).ok_or(EFAULT)?;
        if !handlers::helpers::is_user_range_accessible(slot, width) {
            return Err(EFAULT);
        }
        let string_ptr = if width == 4 {
            unsafe { (slot as *const u32).read_unaligned() as u64 }
        } else {
            unsafe { read_u64(slot, 0) }
        };
        if string_ptr == 0 {
            return Ok(out);
        }
        let s = read_exec_string(string_ptr)?;
        total = total.checked_add(s.len() + 1).ok_or(E2BIG)?;
        if total > MAX_EXEC_ARG_BYTES {
            return Err(E2BIG);
        }
        out.push(s);
    }
    Err(E2BIG)
}

/// Linux waitpid encodes normal exit codes and terminating signals separately.
pub(super) fn linux_wait_status(code: u32) -> u32 {
    let (reason, value) = crate::task::scheduler::linux_exit_info(code);
    if reason == 1 { value << 8 } else { value }
}

/// Status of a stopped or continued child for wait4.
pub(super) fn linux_job_status(event: u32) -> u32 {
    if event == crate::task::scheduler::LINUX_CONTINUED { event } else { event << 8 | 0x7f }
}

/// waitid(P_ALL/P_PID/P_PGID/P_PIDFD, WEXITED). WNOWAIT observes an exit while leaving
/// both the status and SIGCHLD available to a subsequent reaper.
pub(super) fn linux_waitid(kind: u64, id: u64, ptr: u64, opts: u64, usage: u64) -> u64 {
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

pub(super) fn linux_wait4(
    rip: u64,
    pid: i64,
    status_ptr: u64,
    options: u64,
    rusage_ptr: u64,
) -> u64 {
    const WNOHANG: u64 = 1;
    const WUNTRACED: u64 = 2;
    const WCONTINUED: u64 = 8;
    const WNOTHREAD: u64 = 0x2000_0000;
    const WALL: u64 = 0x4000_0000;
    const WCLONE: u64 = 0x8000_0000;
    const SUPPORTED_WAIT_OPTIONS: u64 =
        WNOHANG | WUNTRACED | WCONTINUED | WNOTHREAD | WALL | WCLONE;
    if (options & !SUPPORTED_WAIT_OPTIONS) != 0 {
        return linux_err(EINVAL);
    }
    if status_ptr != 0 && !handlers::helpers::is_user_range_writable(status_ptr, 4) {
        return linux_err(EFAULT);
    }
    if rusage_ptr != 0 && !handlers::helpers::is_user_range_writable(rusage_ptr, 144) {
        return linux_err(EFAULT);
    }

    use crate::task::scheduler::{linux_wait_child, LinuxChildStatus, LinuxChildren};
    let Some(target) = LinuxChildren::from_pid(pid as i32) else { return linux_err(ECHILD) };
    let log_wait4 = super::trace::enabled() && should_log_wait4_debug();
    if log_wait4 {
        crate::serial_verbose_println!(
            "lxe linux wait4: enter tid={} rip={:#x} pid={} options={:#x} status={:#x} rusage={:#x} hw_fs={:#x}",
            crate::task::scheduler::current_tid(),
            rip,
            pid,
            options,
            status_ptr,
            rusage_ptr,
            current_hw_fs_base()
        );
        crate::task::scheduler::debug_wait4_snapshot("enter", pid, options);
    }

    let wnohang = (options & WNOHANG) != 0;
    let changes = crate::task::scheduler::LinuxChanges::from_options(options, true);
    let mut used = (0, 0);
    let (child_tid, code, status_value) = match linux_wait_child(target, changes, wnohang, false) {
        LinuxChildStatus::Missing => {
            if log_wait4 {
                log_errno_probe("wait4-echild", current_hw_fs_base());
                crate::task::scheduler::debug_wait4_snapshot("echild", pid, options);
            }
            return linux_err(ECHILD);
        }
        LinuxChildStatus::Interrupted => return linux_err(ERESTARTSYS),
        LinuxChildStatus::Running => return 0,
        LinuxChildStatus::Exited { pid, code, ticks, .. } => {
            used = ticks;
            (pid, code, linux_wait_status(code))
        }
        LinuxChildStatus::Job { pid, event, .. } => (pid, event, linux_job_status(event)),
    };

    if status_ptr != 0 {
        unsafe {
            write_u32(status_ptr, 0, status_value);
        }
    }
    if rusage_ptr != 0 && !put_rusage(rusage_ptr, used) {
        return linux_err(EFAULT);
    }
    crate::serial_verbose_println!(
        "lxe linux wait4: ok tid={} child={} code={} status_ptr={:#x} status={:#x} ret={:#x} hw_fs={:#x}",
        crate::task::scheduler::current_tid(),
        child_tid,
        code,
        status_ptr,
        status_value,
        child_tid as u64,
        current_hw_fs_base()
    );
    child_tid as u64
}

pub(super) fn linux_kill(pid: i64, sig: u64) -> u64 {
    if pid > 0 {
        return linux_send_signal(pid, sig, 0); // SI_USER
    }
    if sig > 64 { return linux_err(EINVAL); }
    // Broadcasting to every process (-1) is not supported.
    let Some(group) = i32::try_from(pid).ok().filter(|&pid| pid != -1 && pid != i32::MIN) else {
        return linux_err(ESRCH);
    };
    use crate::task::scheduler;
    let group = if group == 0 {
        scheduler::linux_job(scheduler::current_tid()).map(|job| job.pgid)
    } else {
        scheduler::linux_group_native(-group as u32)
    };
    let Some(group) = group.filter(|&group| group != 0) else { return linux_err(ESRCH) };
    // Signal the caller last. It may not survive.
    let own = scheduler::linux_process_id();
    let (mut result, mut last, mut own_group) = (linux_err(ESRCH), 0, false);
    while let Some(tid) = scheduler::linux_group_next(group, last) {
        last = tid;
        if tid == own {
            own_group = true;
        } else if result != 0 {
            result = signal_process(tid, sig, 0);
        } else {
            signal_process(tid, sig, 0);
        }
    }
    if own_group {
        signal_process(own, sig, 0);
        result = 0;
    }
    result
}

fn linux_send_signal(pid: i64, sig: u64, code: i32) -> u64 {
    if sig > 64 { return linux_err(EINVAL); }
    match crate::task::scheduler::linux_pid_native(pid as u32) {
        Some(tid) => signal_process(tid, sig, code),
        None => linux_err(ESRCH),
    }
}

/// rt_sigqueueinfo and rt_tgsigqueueinfo: kill with a value.
pub(super) fn linux_sigqueue(pid: i32, sig: u64, info: u64) -> u64 {
    use crate::task::scheduler;
    // Read only the used part of the 128 bytes: si_code and si_value. The
    // receiver sees the real sender, which is also what sigqueue fills in.
    let at = if compat32() { 20 } else { 24 };
    let Some(bytes) = handlers::helpers::copy_user_bytes(info, 32, 32) else {
        return linux_err(EFAULT);
    };
    if sig > 64 || pid <= 0 { return linux_err(EINVAL); }
    let code = i32::from_le_bytes(bytes[8..12].try_into().unwrap());
    let value = signal_word(&bytes[at..], if compat32() { 4 } else { 8 });
    let Some(tid) = scheduler::linux_pid_native(pid as u32) else { return linux_err(ESRCH) };
    // Nobody may pose as the kernel or as kill() towards another process.
    if (code >= 0 || code == crate::ipc::signal::SI_TKILL)
        && !scheduler::linux_task_ids(scheduler::linux_process_id()).contains(&tid)
    {
        return linux_err(EPERM);
    }
    signal_with_value(tid, sig, code, value)
}

fn signal_process(tid: u32, sig: u64, code: i32) -> u64 {
    signal_with_value(tid, sig, code, 0)
}

fn signal_with_value(tid: u32, sig: u64, code: i32, value: u64) -> u64 {
    match crate::task::scheduler::linux_signal_allowed(tid) {
        None => return linux_err(ESRCH),
        Some(false) => return linux_err(EPERM),
        Some(true) if sig == 0 => return 0,
        Some(true) => {}
    }
    let info = crate::ipc::signal::SignalInfo {
        code,
        pid: crate::task::scheduler::linux_process_id(),
        uid: crate::task::scheduler::current_thread_linux_ids(true).0 as u32,
        status: 0,
        value,
    };
    // Ends all threads, also those that did not ask and are not named.
    if sig == crate::ipc::signal::SIGKILL as u64
        && crate::task::scheduler::linux_task_ids(crate::task::scheduler::linux_process_id()).contains(&tid)
    {
        handlers::end_linux_program(crate::ipc::signal::SIGKILL);
    }
    if handlers::sys_kill_with_info(tid, sig as u32, info) == u32::MAX {
        // An existing receiver has no room for another real-time signal.
        linux_err(if crate::task::scheduler::thread_exists(tid) { EAGAIN } else { ESRCH })
    } else {
        0
    }
}

pub(super) fn linux_tgkill(_tgid: i32, tid: i32, sig: u64) -> u64 {
    if tid <= 0 {
        return linux_err(EINVAL);
    }
    linux_send_signal(tid as i64, sig, -6) // SI_TKILL
}

fn job_pid(pid: i32) -> Option<u32> {
    use crate::task::scheduler;
    match pid {
        0 => Some(scheduler::linux_process_id()),
        1.. => scheduler::linux_pid_native(pid as u32),
        _ => None,
    }
}

fn job_error(error: crate::task::scheduler::LinuxJobError) -> u64 {
    use crate::task::scheduler::LinuxJobError::*;
    linux_err(match error {
        Missing => ESRCH,
        Denied => EPERM,
        Executed => EACCES,
    })
}

pub(super) fn linux_setpgid(pid: i32, pgid: i32) -> u64 {
    use crate::task::scheduler;
    if pgid < 0 { return linux_err(EINVAL); }
    let Some(pid) = job_pid(pid) else { return linux_err(ESRCH) };
    let pgid = if pgid == 0 {
        pid
    } else if let Some(id) = scheduler::linux_pid_native(pgid as u32) {
        id
    } else {
        return linux_err(EPERM);
    };
    scheduler::linux_change_job(pid, Some(pgid)).map_or_else(job_error, |_| 0)
}

pub(super) fn linux_getpgid(pid: i32) -> u64 {
    use crate::task::scheduler;
    job_pid(pid).and_then(scheduler::linux_job)
        .map_or_else(|| linux_err(ESRCH), |j| scheduler::linux_pid_visible(j.pgid) as u64)
}

pub(super) fn linux_setsid() -> u64 {
    use crate::task::scheduler;
    let pid = scheduler::linux_process_id();
    scheduler::linux_change_job(pid, None)
        .map_or_else(job_error, |_| scheduler::linux_pid_visible(pid) as u64)
}

pub(super) fn linux_getsid(pid: i32) -> u64 {
    use crate::task::scheduler;
    job_pid(pid).and_then(scheduler::linux_job)
        .map_or_else(|| linux_err(ESRCH), |j| scheduler::linux_pid_visible(j.sid) as u64)
}

pub(super) fn linux_tty_detached() -> bool {
    use crate::task::scheduler;
    scheduler::linux_job(scheduler::current_tid()).is_some_and(|job| job.detached)
}

pub(super) fn linux_rt_sigpending(ptr: u64, len: u64) -> u64 {
    if len > 8 {
        return linux_err(EINVAL);
    }
    let pending = crate::task::scheduler::current_signal_pending_blocked();
    let data = internal_signal_mask(pending).to_le_bytes();
    if len == 0 || handlers::helpers::copy_to_user_bytes(ptr, &data[..len as usize], 8) {
        0
    } else {
        linux_err(EFAULT)
    }
}

pub(super) fn masked_wait(mask: u64, len: u64, wait: impl FnOnce() -> u64) -> u64 {
    use crate::task::scheduler;
    if mask == 0 {
        return wait();
    }
    if len != 8 {
        return linux_err(EINVAL);
    }
    // Both ABIs use an 8-byte kernel sigset. Read it once without a heap
    // allocation, even if the caller supplied an unaligned address.
    if (compat32() && mask > (1u64 << 32) - len)
        || !handlers::helpers::is_user_range_accessible(mask, len)
    {
        return linux_err(EFAULT);
    }
    let new = linux_signal_mask(unsafe { read_u64(mask, 0) });
    let old = scheduler::current_signal_set_blocked(new);
    let result = wait();
    // Both Linux return paths first dequeue under the temporary mask and
    // then save the pre-wait mask in the signal frame.
    if result == linux_err(EINTR) {
        scheduler::restore_mask_after_linux_wait(old);
    } else {
        scheduler::current_signal_set_blocked(old);
    }
    result
}

pub(super) fn linux_rt_sigsuspend(mask: u64, sigsetsize: u64) -> u64 {
    if mask == 0 {
        return linux_err(EFAULT);
    }
    masked_wait(mask, sigsetsize, itimer::pause)
}

pub(super) fn linux_sigaltstack(ss: u64, old_ss: u64, rsp: u64) -> u64 {
    use crate::task::scheduler::current_altstack;
    let word = if compat32() { 4 } else { 8 };
    if word == 4 && ss.max(old_ss) > (1u64 << 32) - 12 {
        return linux_err(EFAULT);
    }
    let (base, size) = current_altstack(None);
    let active = rsp.wrapping_sub(base) < size;
    let replacement = if ss == 0 {
        None
    } else {
        let Some(stack) = handlers::helpers::copy_user_bytes(ss, 3 * word, 24) else {
            return linux_err(EFAULT);
        };
        if active {
            return linux_err(EPERM);
        }
        let addr = signal_word(&stack, word);
        let flags = u32::from_le_bytes(stack[word..word + 4].try_into().unwrap());
        let len = signal_word(&stack[2 * word..], word);
        match flags {
            2 => Some((0, 0)), // SS_DISABLE
            0 if len < 2048 => return linux_err(ENOMEM),
            0 if word == 4 && addr + len > 1u64 << 32 => return linux_err(EFAULT),
            // The memory is only checked when a signal uses it, as on Linux.
            // .NET keeps a page without access at the lower end.
            0 => Some((addr, len)),
            _ => return linux_err(EINVAL),
        }
    };
    if old_ss != 0 {
        let mut old = [0u8; 24];
        old[..word].copy_from_slice(&base.to_le_bytes()[..word]);
        old[word] = if size == 0 { 2 } else { active as u8 };
        old[2 * word..3 * word].copy_from_slice(&size.to_le_bytes()[..word]);
        if !handlers::helpers::copy_to_user_bytes(old_ss, &old[..3 * word], 24) {
            return linux_err(EFAULT);
        }
    }
    if replacement.is_some() {
        current_altstack(replacement);
    }
    0
}

pub(super) fn linux_sched_yield() -> u64 {
    // Actually relinquish the CPU. glibc/pthreads and many apt/dpkg spin-then-
    // yield loops (lock fallbacks, futex spins) call sched_yield() expecting to
    // give up the timeslice; a no-op makes them busy-spin and waste CPU.
    crate::task::scheduler::schedule();
    0
}

/// Capture the CPU only once so migration during a user copy cannot
/// produce an inconsistent (cpu, node) pair. Both outputs are optional.
pub(super) fn linux_getcpu(cpu_ptr: u64, node_ptr: u64) -> u64 {
    let cpu = crate::arch::hal::cpu_id();
    #[cfg(target_arch = "x86_64")]
    let node = crate::memory::numa::cpu_node(cpu);
    #[cfg(not(target_arch = "x86_64"))]
    let node = 0usize;
    for (ptr, value) in [(cpu_ptr, cpu), (node_ptr, node)] {
        if ptr != 0 && !handlers::helpers::copy_to_user_bytes(ptr, &(value as u32).to_le_bytes(), 4) {
            return linux_err(EFAULT);
        }
    }
    0
}

fn linux_affinity(pid: i32, mask: Option<u64>) -> Result<u64, u64> {
    use crate::task::scheduler::affinity::{access, Target, Error};
    let tid = scheduling::target(pid).map_err(linux_err)?;
    access(Target::Linux(tid), mask).map_err(|e| linux_err(match e {
        Error::Missing => ESRCH,
        Error::Denied => EPERM,
        Error::Invalid => EINVAL,
    }))
}

pub(super) fn linux_sched_getaffinity(pid: i32, size: u64, ptr: u64) -> u64 {
    if size < 8 { return linux_err(EINVAL); }
    let mask = match linux_affinity(pid, None) {
        Ok(mask) => mask,
        Err(err) => return err,
    };
    if !handlers::helpers::copy_to_user_bytes(ptr, &mask.to_ne_bytes(), 8) {
        return linux_err(EFAULT);
    }
    8
}

pub(super) fn linux_sched_setaffinity(pid: i32, size: u64, ptr: u64) -> u64 {
    let n = size.min(8) as usize;
    if n == 0 { return linux_err(EINVAL); }
    let Some(bytes) = handlers::helpers::copy_user_bytes(ptr, n, 8) else {
        return linux_err(EFAULT);
    };
    let mut raw = [0; 8];
    raw[..n].copy_from_slice(&bytes);
    let mask = u64::from_ne_bytes(raw) & crate::task::scheduler::affinity::online();
    linux_affinity(pid, Some(mask)).map_or_else(|err| err, |_| 0)
}

pub(super) fn linux_setpriority(which: u64, who: i32, prio: i32) -> u64 {
    const PRIO_PROCESS: u64 = 0;
    const PRIO_PGRP: u64 = 1;
    const PRIO_USER: u64 = 2;

    match which {
        PRIO_PROCESS => {
            let tid = if who > 0 {
                let Some(tid) = crate::task::scheduler::linux_pid_native(who as u32) else { return linux_err(ESRCH) };
                tid
            } else {
                crate::task::scheduler::current_tid()
            };
            if !crate::task::scheduler::thread_exists(tid) {
                return linux_err(ESRCH);
            }
            if crate::task::scheduler::may_control(tid) != Some(true) {
                return linux_err(EPERM);
            }
            // Linux takes a value out of range as the nearest one in it.
            let wanted = scheduling::native_priority(prio.clamp(-20, 19));
            // Only an administrator raises a priority.
            if crate::task::scheduler::current_thread_uid() != 0
                && crate::task::scheduler::thread_priority(tid).is_some_and(|now| wanted > now.min(crate::task::abi::LINUX_MAX_USER_PRIORITY))
            {
                return linux_err(EACCES);
            }
            crate::task::scheduler::set_thread_priority(tid, wanted);
        }
        PRIO_PGRP | PRIO_USER => {}
        _ => return linux_err(EINVAL),
    }
    0
}

/// CPU ticks and their user part, for the calling process or thread.
fn own_ticks(thread_only: bool) -> (u64, u64) {
    use crate::task::scheduler::{current_tid, linux_task_cpu_ticks};
    let ticks = |user| linux_task_cpu_ticks(current_tid(), thread_only, user).unwrap_or(0);
    let user = ticks(true);
    (ticks(false).max(user), user)
}

/// Write a struct rusage for these CPU ticks and their user part. The kernel
/// counts nothing else, these fields are 0.
pub(super) fn put_rusage(ptr: u64, (total, user): (u64, u64)) -> bool {
    let hz = crate::arch::hal::timer_frequency_hz().max(1);
    let mut bytes = [0u8; 144];
    let (word, size) = if compat32() { (4, 72) } else { (8, 144) };
    for (at, ticks) in [(0, user), (2, total.saturating_sub(user))] {
        for (at, value) in [(at, ticks / hz), (at + 1, ticks % hz * 1_000_000 / hz)] {
            bytes[at * word..][..word].copy_from_slice(&value.to_le_bytes()[..word]);
        }
    }
    handlers::helpers::copy_to_user_bytes(ptr, &bytes[..size], 144)
}

pub(super) fn linux_getrusage(who: i32, usage_ptr: u64) -> u64 {
    let ticks = match who {
        0 | 1 => own_ticks(who == 1), // RUSAGE_SELF, RUSAGE_THREAD
        -1 => crate::task::scheduler::linux_children_cpu_ticks(),
        _ => return linux_err(EINVAL),
    };
    if usage_ptr == 0 || !put_rusage(usage_ptr, ticks) { linux_err(EFAULT) } else { 0 }
}

pub(super) fn linux_times(tms_ptr: u64) -> u64 {
    // Programs divide by sysconf(_SC_CLK_TCK), which is 100.
    let hz = crate::arch::hal::timer_frequency_hz().max(1);
    let clock = |ticks: u64| ticks * 100 / hz;
    if tms_ptr != 0 {
        let word = if compat32() { 4 } else { 8 };
        let (own, children) = (own_ticks(false), crate::task::scheduler::linux_children_cpu_ticks());
        let mut bytes = [0u8; 32];
        for (at, ticks) in [own.1, own.0 - own.1, children.1, children.0.saturating_sub(children.1)].into_iter().enumerate() {
            bytes[at * word..][..word].copy_from_slice(&clock(ticks).to_le_bytes()[..word]);
        }
        if !handlers::helpers::copy_to_user_bytes(tms_ptr, &bytes[..4 * word], 32) {
            return linux_err(EFAULT);
        }
    }
    clock(crate::arch::hal::timer_current_ticks64())
}

/// The kernel of Debian bookworm, whose programs LXE runs. Chromium for example
/// only uses getrandom from 3.17 on, and its sandbox denies the alternative.
pub(super) const RELEASE: &str = "6.1.0-lxe";

pub(super) fn linux_uname(buf_ptr: u64) -> u64 {
    if buf_ptr == 0 || !handlers::helpers::is_user_range_writable(buf_ptr, 65 * 6) {
        return linux_err(EFAULT);
    }
    unsafe {
        core::ptr::write_bytes(buf_ptr as *mut u8, 0, 65 * 6);
    }
    write_linux_uts_field(buf_ptr, 0, b"Linux");
    let names = objects::names();
    write_linux_uts_field(buf_ptr, 1, &names[0]);
    write_linux_uts_field(buf_ptr, 2, RELEASE.as_bytes());
    write_linux_uts_field(buf_ptr, 3, b"#1 anyOS lxe Linux ABI");
    write_linux_uts_field(buf_ptr, 4, personality::machine());
    write_linux_uts_field(buf_ptr, 5, &names[1]);
    0
}

pub(super) fn linux_getrandom(buf_ptr: u64, len: u64) -> u64 {
    // Linux fills large requests as well. Chromium treats a short answer as a
    // failure and then opens /dev/urandom, which its sandbox forbids.
    const LIMIT: u64 = i32::MAX as u64 & !0xFFF;
    let len = len.min(LIMIT);
    let mut done = 0;
    while done < len {
        let n = (len - done).min(256) as u32;
        let Some(at) = buf_ptr.checked_add(done) else { break };
        let written = handlers::sys_random(at, n) as u64;
        if written == 0 { break; }
        done += written;
        // Only requests above 256 bytes may end early for a signal.
        if done % 4096 == 0 && done < len && crate::task::scheduler::current_has_pending_signal() {
            break;
        }
    }
    if done == 0 && len != 0 { linux_err(EFAULT) } else { done }
}

#[inline]
pub(super) fn linux_signal_mask(mask: u64) -> u64 {
    use crate::ipc::signal::{SIGKILL, SIGSTOP};
    mask.rotate_left(1) & !((1 << SIGKILL) | (1 << SIGSTOP))
}

#[inline]
fn internal_signal_mask(mask: u64) -> u64 {
    mask.rotate_right(1)
}

fn signal_word(bytes: &[u8], width: usize) -> u64 {
    let mut word = [0; 8];
    word[..width].copy_from_slice(&bytes[..width]);
    u64::from_le_bytes(word)
}

pub(super) fn linux_rt_sigaction(sig: u64, act: u64, oldact: u64, sigsetsize: u64) -> u64 {
    use crate::ipc::signal::{SIGKILL, SIGSTOP};

    if sigsetsize != 8 {
        return linux_err(EINVAL);
    }
    // Their actions can be read. posix_spawn of bionic does so for all signals.
    if sig == 0 || sig > 64 || (act != 0 && (sig == SIGKILL as u64 || sig == SIGSTOP as u64)) {
        return linux_err(EINVAL);
    }
    // Both ABIs have three machine words and an eight-byte kernel mask.
    // Snapshot input before oldact, which may alias it.
    let word = if compat32() { 4 } else { 8 };
    let size = 3 * word + 8;
    if word == 4 && act.max(oldact) > (1u64 << 32) - size as u64 {
        return linux_err(EFAULT);
    }
    let new = if act == 0 {
        None
    } else {
        let Some(input) = handlers::helpers::copy_user_bytes(act, size, 32) else {
            return linux_err(EFAULT);
        };
        Some((
            signal_word(&input, word),
            signal_word(&input[word..], word),
            signal_word(&input[2 * word..], word),
            signal_word(&input[3 * word..], 8),
        ))
    };

    let sig = sig as u32;
    let (old_handler, old_flags, old_restorer, old_mask) =
        crate::task::scheduler::current_signal_action(sig);
    if oldact != 0 {
        let mut old = [0; 32];
        for (i, value) in [old_handler, old_flags, old_restorer].into_iter().enumerate() {
            old[i * word..(i + 1) * word].copy_from_slice(&value.to_le_bytes()[..word]);
        }
        old[3 * word..size].copy_from_slice(&internal_signal_mask(old_mask).to_le_bytes());
        if !handlers::helpers::copy_to_user_bytes(oldact, &old[..size], 32) {
            return linux_err(EFAULT);
        }
    }

    if let Some((handler, flags, restorer, raw_mask)) = new {
        let mask = linux_signal_mask(raw_mask);
        crate::task::scheduler::current_signal_set_action(
            sig,
            handler,
            flags,
            restorer,
            mask,
        );
        if super::trace::enabled() {
            crate::serial_verbose_println!(
                "lxe linux rt_sigaction: tid={} sig={} handler={:#x} flags={:#x} restorer={:#x} mask={:#x}->{:#x} old={:#x}",
                crate::task::scheduler::current_tid(),
                sig,
                handler,
                flags,
                restorer,
                raw_mask,
                mask,
                old_handler
            );
        }
    }

    0
}

/// The first i386 call has a one-word mask and another field order:
/// handler, mask, flags, restorer.
/// i386 `signal`: the handler runs once and does not block its own signal.
pub(super) fn linux_old_signal(sig: u64, handler: u64) -> u64 {
    use crate::{ipc::signal::{SIGKILL, SIGSTOP}, task::scheduler};
    if !(1..=31).contains(&sig) || sig == SIGKILL as u64 || sig == SIGSTOP as u64 {
        return linux_err(EINVAL);
    }
    let old = scheduler::current_signal_action(sig as u32).0;
    scheduler::current_signal_set_action(sig as u32, handler, 0xc000_0000, 0, 0);
    old
}

pub(super) fn linux_old_sigaction(sig: u64, act: u64, oldact: u64) -> u64 {
    use crate::{ipc::signal::{SIGKILL, SIGSTOP}, task::scheduler};
    if !(1..=31).contains(&sig) || (act != 0 && (sig == SIGKILL as u64 || sig == SIGSTOP as u64)) {
        return linux_err(EINVAL);
    }
    if act.max(oldact) > (1u64 << 32) - 16 {
        return linux_err(EFAULT);
    }
    let new = if act == 0 {
        None
    } else {
        let Some(input) = handlers::helpers::copy_user_bytes(act, 16, 16) else {
            return linux_err(EFAULT);
        };
        Some([0, 1, 2, 3].map(|i| signal_word(&input[4 * i..], 4)))
    };
    let (handler, flags, restorer, mask) = scheduler::current_signal_action(sig as u32);
    if oldact != 0 {
        let mut old = [0; 16];
        let fields = [handler, internal_signal_mask(mask), flags, restorer];
        for (i, value) in fields.into_iter().enumerate() {
            old[4 * i..4 * i + 4].copy_from_slice(&value.to_le_bytes()[..4]);
        }
        if !handlers::helpers::copy_to_user_bytes(oldact, &old, 16) {
            return linux_err(EFAULT);
        }
    }
    if let Some([handler, mask, flags, restorer]) = new {
        let mask = linux_signal_mask(mask);
        scheduler::current_signal_set_action(sig as u32, handler, flags, restorer, mask);
    }
    0
}

pub(super) fn linux_rt_sigprocmask(how: u64, set: u64, oldset: u64, sigsetsize: u64) -> u64 {
    if sigsetsize != 8 { return linux_err(EINVAL); }
    linux_sigprocmask(how, set, oldset, 8)
}

pub(super) fn linux_sigprocmask(how: u64, set: u64, oldset: u64, width: usize) -> u64 {
    const SIG_BLOCK: u64 = 0;
    const SIG_UNBLOCK: u64 = 1;
    const SIG_SETMASK: u64 = 2;

    if compat32() && set.max(oldset) > (1u64 << 32) - width as u64 {
        return linux_err(EFAULT);
    }
    if set != 0 && how != SIG_BLOCK && how != SIG_UNBLOCK && how != SIG_SETMASK {
        return linux_err(EINVAL);
    }

    let mut mask = [0; 8];
    if set != 0 {
        if !handlers::helpers::is_user_range_accessible(set, width as u64) {
            return linux_err(EFAULT);
        }
        unsafe { core::ptr::copy_nonoverlapping(set as *const u8, mask.as_mut_ptr(), width) };
    }
    let old_mask = crate::task::scheduler::current_signal_get_blocked();
    if oldset != 0 && !handlers::helpers::copy_to_user_bytes(
        oldset, &internal_signal_mask(old_mask).to_le_bytes()[..width], 8,
    ) {
        return linux_err(EFAULT);
    }
    if set != 0 {
        let set_mask = linux_signal_mask(u64::from_le_bytes(mask));
        let new_mask = match how {
            SIG_BLOCK => old_mask | set_mask,
            SIG_UNBLOCK => old_mask & !set_mask,
            // The old i386 call only replaces the classic signals.
            SIG_SETMASK if width == 4 => old_mask & !linux_signal_mask(u32::MAX as u64) | set_mask,
            SIG_SETMASK => set_mask,
            _ => old_mask,
        };
        crate::task::scheduler::current_signal_set_blocked(new_mask);
        if super::trace::enabled() {
            crate::serial_verbose_println!(
                "lxe linux rt_sigprocmask: tid={} how={} set={:#x} old={:#x} new={:#x}",
                crate::task::scheduler::current_tid(),
                how,
                set_mask,
                old_mask,
                new_mask
            );
        }
    }
    0
}

pub(super) fn linux_gettimeofday(tv_ptr: u64, tz_ptr: u64) -> u64 {
    if tv_ptr != 0 {
        let us = crate::time::wall_clock_unix_ns() / 1000;
        let time32 = compat32();
        if !handlers::helpers::is_user_range_writable(tv_ptr, if time32 { 8 } else { 16 }) {
            return linux_err(EFAULT);
        }
        unsafe {
            if time32 {
                write_u32(tv_ptr, 0, (us / 1_000_000) as u32);
                write_u32(tv_ptr, 4, (us % 1_000_000) as u32);
            } else {
                write_u64(tv_ptr, 0, us / 1_000_000);
                write_u64(tv_ptr, 8, us % 1_000_000);
            }
        }
    }
    if tz_ptr != 0 {
        if !handlers::helpers::is_user_range_writable(tz_ptr, 8) {
            return linux_err(EFAULT);
        }
        unsafe {
            write_u64(tz_ptr, 0, 0);
        }
    }
    0
}

pub(super) fn linux_time(time_ptr: u64) -> u64 {
    let sec = linux_now_seconds();
    if time_ptr != 0 {
        let time32 = compat32();
        if !handlers::helpers::is_user_range_writable(time_ptr, if time32 { 4 } else { 8 }) {
            return linux_err(EFAULT);
        }
        unsafe {
            if time32 {
                write_u32(time_ptr, 0, sec as u32);
            } else {
                write_u64(time_ptr, 0, sec);
            }
        }
    }
    sec
}

pub(super) fn linux_clock_gettime(clock_id: u64, ts_ptr: u64, time32: bool) -> u64 {
    const CLOCK_REALTIME: u64 = 0;
    const CLOCK_MONOTONIC: u64 = 1;
    const CLOCK_MONOTONIC_RAW: u64 = 4;
    const CLOCK_REALTIME_COARSE: u64 = 5;
    const CLOCK_MONOTONIC_COARSE: u64 = 6;
    const CLOCK_BOOTTIME: u64 = 7;

    if ts_ptr == 0 || !handlers::helpers::is_user_range_writable(ts_ptr, if time32 { 8 } else { 16 }) {
        return linux_err(EFAULT);
    }
    let (sec, nsec) = match clock_id {
        CLOCK_REALTIME | CLOCK_REALTIME_COARSE => {
            let ns = crate::time::wall_clock_unix_ns();
            (ns / 1_000_000_000, ns % 1_000_000_000)
        }
        CLOCK_MONOTONIC | CLOCK_MONOTONIC_RAW | CLOCK_MONOTONIC_COARSE | CLOCK_BOOTTIME => {
            linux_monotonic_time()
        }
        _ => match itimer::cpu_time(clock_id as i32) {
            Some(ns) => ((ns / 1_000_000_000) as u64, (ns % 1_000_000_000) as u64),
            None => return linux_err(EINVAL),
        },
    };
    // The coarse clocks advance in the steps that clock_getres reports.
    let nsec = if matches!(clock_id, CLOCK_REALTIME_COARSE | CLOCK_MONOTONIC_COARSE) {
        nsec - nsec % 1_000_000
    } else {
        nsec
    };
    unsafe {
        if time32 {
            write_u32(ts_ptr, 0, sec as u32);
            write_u32(ts_ptr, 4, nsec as u32);
        } else {
            write_u64(ts_ptr, 0, sec);
            write_u64(ts_ptr, 8, nsec);
        }
    }
    0
}

pub(super) fn linux_clock_getres(clock_id: u64, ts_ptr: u64, time32: bool) -> u64 {
    const CLOCK_REALTIME: u64 = 0;
    const CLOCK_MONOTONIC: u64 = 1;
    const CLOCK_PROCESS_CPUTIME_ID: u64 = 2;
    const CLOCK_THREAD_CPUTIME_ID: u64 = 3;
    const CLOCK_MONOTONIC_RAW: u64 = 4;
    const CLOCK_REALTIME_COARSE: u64 = 5;
    const CLOCK_MONOTONIC_COARSE: u64 = 6;
    const CLOCK_BOOTTIME: u64 = 7;

    match clock_id {
        CLOCK_REALTIME
        | CLOCK_MONOTONIC
        | CLOCK_PROCESS_CPUTIME_ID
        | CLOCK_THREAD_CPUTIME_ID
        | CLOCK_MONOTONIC_RAW
        | CLOCK_REALTIME_COARSE
        | CLOCK_MONOTONIC_COARSE
        | CLOCK_BOOTTIME => {}
        // The CPU time of a certain process or thread
        _ if itimer::cpu_time(clock_id as i32).is_some() => {}
        _ => return linux_err(EINVAL),
    }
    if ts_ptr != 0 {
        if !handlers::helpers::is_user_range_writable(ts_ptr, if time32 { 8 } else { 16 }) {
            return linux_err(EFAULT);
        }
        let nsec = match clock_id {
            CLOCK_REALTIME_COARSE | CLOCK_MONOTONIC_COARSE => 1_000_000,
            CLOCK_REALTIME | CLOCK_MONOTONIC | CLOCK_MONOTONIC_RAW | CLOCK_BOOTTIME => 1,
            _ => 1_000_000_000 / crate::arch::hal::timer_frequency_hz().max(1),
        };
        unsafe {
            if time32 {
                write_u32(ts_ptr, 0, 0);
                write_u32(ts_ptr, 4, nsec.max(1) as u32);
            } else {
                write_u64(ts_ptr, 0, 0);
                write_u64(ts_ptr, 8, nsec.max(1));
            }
        }
    }
    0
}

pub(super) fn linux_nanosleep(req_ptr: u64, rem_ptr: u64) -> u64 {
    linux_clock_nanosleep(0, 0, req_ptr, rem_ptr, false)
}

pub(super) fn linux_clock_nanosleep(
    clock_id: u64, flags: u64, req_ptr: u64, rem_ptr: u64, time32: bool,
) -> u64 {
    const CLOCK_REALTIME: u64 = 0;
    const CLOCK_MONOTONIC: u64 = 1;
    const CLOCK_MONOTONIC_RAW: u64 = 4;
    const TIMER_ABSTIME: u64 = 1;

    if flags & !TIMER_ABSTIME != 0 {
        return linux_err(EINVAL);
    }
    match clock_id {
        CLOCK_REALTIME | CLOCK_MONOTONIC | CLOCK_MONOTONIC_RAW => {}
        _ => return linux_err(EINVAL),
    }

    let absolute = flags & TIMER_ABSTIME != 0;
    let [sec, nsec] = match read_timespec(req_ptr, time32) {
        Ok(duration) => duration,
        Err(errno) => return linux_err(errno),
    };

    let hz = crate::arch::hal::timer_frequency_hz().max(1) as u128;
    let duration_ns = if absolute {
        let target_ns = (sec as u128)
            .saturating_mul(1_000_000_000)
            .saturating_add(nsec as u128);
        let now_ns = if clock_id == 0 {
            crate::time::wall_clock_unix_ns() as u128
        } else {
            linux_monotonic_ns()
        };
        target_ns.saturating_sub(now_ns)
    } else {
        (sec as u128)
            .saturating_mul(1_000_000_000)
            .saturating_add(nsec as u128)
    };

    if duration_ns != 0 {
        let exact = crate::arch::hal::timer_exact_end(duration_ns);
        let end = deadline_tick(duration_ns);
        if crate::task::scheduler::sleep_exactly_until_signal(end as u32, exact) {
            let left = end.saturating_sub(crate::arch::hal::timer_current_ticks64());
            if left == 0 {
                return 0;
            }
            // An absolute deadline stays valid, so only this form reports it.
            if !absolute && rem_ptr != 0 {
                let ns = left as u128 * 1_000_000_000 / hz;
                let (sec, nsec) = ((ns / 1_000_000_000) as u64, (ns % 1_000_000_000) as u64);
                let word = if time32 { 4 } else { 8 };
                let mut out = [0; 16];
                out[..word].copy_from_slice(&sec.to_le_bytes()[..word]);
                out[word..2 * word].copy_from_slice(&nsec.to_le_bytes()[..word]);
                if (compat32() && rem_ptr > (1u64 << 32) - 2 * word as u64)
                    || !handlers::helpers::copy_to_user_bytes(rem_ptr, &out[..2 * word], 16)
                {
                    return linux_err(EFAULT);
                }
            }
            return linux_err(EINTR);
        }
    }
    0
}

/// The tick at which a wait of `ns` from now has passed in full. Capped, as
/// the scheduler compares deadlines with a sign.
pub(super) fn deadline_tick(ns: u128) -> u64 {
    let hz = crate::arch::hal::timer_frequency_hz().max(1) as u128;
    let longest = (i32::MAX / 2) as u128 * 1_000_000_000 / hz;
    crate::arch::hal::timer_tick_after_ns(ns.min(longest) as u64)
}

pub(super) fn ns_to_ticks(ns: u128, hz: u128) -> u128 {
    if ns == 0 {
        0
    } else {
        ns.saturating_mul(hz).saturating_add(999_999_999) / 1_000_000_000
    }
}

pub(super) fn linux_sysinfo(info_ptr: u64) -> u64 {
    // Linux struct sysinfo uses ABI-sized longs, except for procs (u16)
    // and mem_unit (u32). Both structs include explicit trailing padding.
    let (width, size) = if compat32() { (4, 64) } else { (8, 112) };
    if width == 4 && info_ptr > (1u64 << 32) - size as u64 {
        return linux_err(EFAULT);
    }
    let mut info = [0u8; 112];
    let hz = crate::arch::hal::timer_frequency_hz().max(1) as u64;
    let uptime = crate::arch::hal::timer_current_ticks64().div_ceil(hz);
    let swap = crate::memory::swap::stats();
    // Counts are in frames, as on x86-64, so i386 can report RAM above
    // 4 GiB. Keep unaccounted load averages, shmem and highmem zeroed.
    for (slot, value) in [
        (0, uptime),
        (4, crate::memory::physical::total_frames() as u64),
        (5, crate::memory::physical::free_frame_count() as u64),
        (7, crate::fs::blockcache::buffer_frames() as u64),
        (8, swap.total_pages),
        (9, swap.free_pages),
    ] {
        let value = if width == 4 { value.min(u32::MAX as u64) } else { value };
        let offset = slot * width;
        info[offset..offset + width].copy_from_slice(&value.to_le_bytes()[..width]);
    }
    let tasks = crate::task::scheduler::live_task_count().min(u16::MAX as usize) as u16;
    info[10 * width..10 * width + 2].copy_from_slice(&tasks.to_le_bytes());
    info[13 * width..13 * width + 4].copy_from_slice(&(crate::memory::FRAME_SIZE as u32).to_le_bytes());
    if handlers::helpers::copy_to_user_bytes(info_ptr, &info[..size], size) {
        0
    } else {
        linux_err(EFAULT)
    }
}

pub(super) fn linux_getgroups(size: i32, list_ptr: u64) -> u64 {
    if size < 0 {
        return linux_err(EINVAL);
    }
    let id = crate::task::scheduler::current_linux_identity();
    let Some(groups) = id.groups.as_deref() else {
        if size != 0 && !handlers::helpers::copy_to_user_bytes(list_ptr, &namespace::shown_id(current_linux_id(false), false).to_ne_bytes(), 4) {
            return linux_err(EFAULT);
        }
        return 1;
    };
    if size == 0 || groups.is_empty() {
        return groups.len() as u64;
    }
    if (size as usize) < groups.len() {
        return linux_err(EINVAL);
    }
    let mut bytes = Vec::new();
    if bytes.try_reserve_exact(groups.len() * 4).is_err() {
        return linux_err(ENOMEM);
    }
    for &gid in groups {
        bytes.extend_from_slice(&id.shown(false, gid).to_ne_bytes());
    }
    if !handlers::helpers::copy_to_user_bytes(list_ptr, &bytes, bytes.len()) {
        return linux_err(EFAULT);
    }
    groups.len() as u64
}

fn may_set_ids(uid: bool) -> bool {
    use crate::task::linux_identity::{CAP_SETGID, CAP_SETUID};
    let identity = crate::task::scheduler::current_linux_identity();
    let bit = if uid { CAP_SETUID } else { CAP_SETGID };
    identity.scope.is_none() && current_linux_id(true) == 0 && identity.root_effective & bit != 0
}

pub(super) fn linux_setgroups(size: i32, list_ptr: u64) -> u64 {
    use crate::task::scheduler;
    let mut id = scheduler::current_linux_identity();
    if !may_set_ids(false) {
        return linux_err(EPERM);
    }
    if !(0..=1024).contains(&size) {
        return linux_err(EINVAL);
    }
    // Validate the full array before publishing anything. The initial
    // namespace uses native 16-bit GIDs. Never truncate an unmappable ID.
    let mut groups = Vec::new();
    if size != 0 {
        let Some(bytes) = handlers::helpers::copy_user_bytes(list_ptr, size as usize * 4, 4096) else {
            return linux_err(EFAULT);
        };
        if groups.try_reserve_exact(size as usize).is_err() {
            return linux_err(ENOMEM);
        }
        for g in bytes.chunks_exact(4) {
            let Ok(gid) = u16::try_from(u32::from_ne_bytes(g.try_into().unwrap())) else {
                return linux_err(EINVAL);
            };
            groups.push(gid);
        }
        groups.sort_unstable();
        let wanted: Vec<u32> = groups.iter().map(|&gid| gid.into()).collect();
        if !may_use_admin(&wanted, false) {
            return linux_err(EPERM);
        }
    }
    id.groups = Some(groups.into());
    scheduler::set_linux_identity(scheduler::current_tid(), id);
    0
}

pub(super) fn linux_setre_id(real: u32, effective: u32, uid: bool) -> u64 {
    linux_setres_id(real, effective, u32::MAX, uid)
}

pub(super) fn linux_setres_id(real: u32, effective: u32, saved: u32, uid: bool) -> u64 {
    let mut ids = [real, effective, saved];
    for value in &mut ids {
        *value = match namespace::native_id(*value, uid) {
            Ok(id) => id,
            Err(errno) => return linux_err(errno),
        };
    }
    let [real, effective, saved] = ids;

    if [real, effective, saved].iter().all(|v| *v == u32::MAX) { return 0; }
    let (old_real, old_effective, old_saved, _old_fs) = current_linux_ids(uid);
    let privileged = may_set_ids(uid);
    if !may_use_admin(&[real, effective, saved], uid) {
        return linux_err(EPERM);
    }
    if !privileged {
        for value in [real, effective, saved] {
            if value != u32::MAX
                && value != old_real
                && value != old_effective
                && value != old_saved
            {
                return linux_err(EPERM);
            }
        }
    }

    let next_real = linux_id_or_old(real, old_real);
    let next_effective = linux_id_or_old(effective, old_effective);
    let next_saved = linux_id_or_old(saved, old_saved);
    set_current_linux_ids(
        uid,
        Some(next_real),
        Some(next_effective),
        Some(next_saved),
        Some(next_effective),
    );
    0
}

pub(super) fn linux_getres_id(real_ptr: u64, effective_ptr: u64, saved_ptr: u64, uid: bool) -> u64 {
    if real_ptr == 0 || effective_ptr == 0 || saved_ptr == 0 {
        return linux_err(EFAULT);
    }
    let (real, effective, saved, _fs) = current_linux_ids(uid);
    let shown = |id| namespace::shown_id(id, uid);
    unsafe {
        write_u32(real_ptr, 0, shown(real));
        write_u32(effective_ptr, 0, shown(effective));
        write_u32(saved_ptr, 0, shown(saved));
    }
    0
}

pub(super) fn linux_setfs_id(id: u32, uid: bool) -> u64 {
    let (real, effective, saved, old) = current_linux_ids(uid);
    let shown = namespace::shown_id(old, uid) as u64;
    let Ok(id) = namespace::native_id(id, uid) else { return shown };
    if id == u32::MAX || id == old || !may_use_admin(&[id], uid) {
        return shown;
    }
    if may_set_ids(uid) || id == real || id == effective || id == saved || id == old {
        set_current_linux_ids(uid, None, None, None, Some(id as u16));
    }
    shown
}

pub(super) fn current_linux_id(uid: bool) -> u32 {
    let (_real, effective, _saved, _fs) = current_linux_ids(uid);
    effective as u32
}

pub(super) fn current_linux_real_id(uid: bool) -> u32 {
    let (real, _effective, _saved, _fs) = current_linux_ids(uid);
    real as u32
}

fn current_linux_ids(uid: bool) -> (u32, u32, u32, u32) {
    let (real, effective, saved, fs) = crate::task::scheduler::current_thread_linux_ids(uid);
    (real as u32, effective as u32, saved as u32, fs as u32)
}

pub(super) fn linux_set_root_or_current(id: u32, uid: bool) -> u64 {
    let id = match namespace::native_id(id, uid) {
        Ok(u32::MAX) => return linux_err(EINVAL),
        Ok(id) => id,
        Err(errno) => return linux_err(errno),
    };
    let (real, effective, saved, _fs) = current_linux_ids(uid);
    if !may_use_admin(&[id], uid) {
        return linux_err(EPERM);
    }
    if may_set_ids(uid) {
        return set_current_linux_ids(
            uid,
            Some(id as u16),
            Some(id as u16),
            Some(id as u16),
            Some(id as u16),
        );
    }
    if id == real || id == effective || id == saved {
        set_current_linux_ids(uid, None, Some(id as u16), None, Some(id as u16));
        0
    } else {
        linux_err(EPERM)
    }
}

/// See `linux_admin::may_use`. `wanted` are native numbers.
pub(super) fn may_use_admin(wanted: &[u32], uid: bool) -> bool {
    let (real, effective, saved, _) = current_linux_ids(uid);
    let program = crate::task::scheduler::current_linux_identity();
    crate::task::users::linux_admin::may_use(wanted, &[real, effective, saved], &program)
}

fn linux_id_or_old(value: u32, old: u32) -> u16 {
    if value == u32::MAX {
        old as u16
    } else {
        value as u16
    }
}

fn set_current_linux_ids(
    uid: bool,
    real: Option<u16>,
    effective: Option<u16>,
    saved: Option<u16>,
    fs: Option<u16>,
) -> u64 {
    let tid = crate::task::scheduler::current_tid();
    crate::task::scheduler::set_process_linux_ids(tid, uid, real, effective, saved, fs);
    0
}

pub(super) fn linux_prctl(option: u64, arg2: u64) -> u64 {
    match option {
        1 => { // PR_SET_PDEATHSIG
            // The Linux argument is an int. Zero disarms the notification.
            let sig = arg2 as u32;
            if sig > 64 {
                return linux_err(EINVAL);
            }
            if sig >= 32 {
                return linux_err(EOPNOTSUPP); // No realtime signal queue yet.
            }
            crate::task::scheduler::current_linux_pdeathsig(Some(sig as u8));
            0
        }
        2 => { // PR_GET_PDEATHSIG
            let sig = crate::task::scheduler::current_linux_pdeathsig(None) as u32;
            if !handlers::helpers::copy_to_user_bytes(arg2, &sig.to_le_bytes(), 4) {
                return linux_err(EFAULT);
            }
            0
        }
        7 => crate::task::scheduler::current_linux_identity().keep_caps as u64,
        8 if arg2 <= 1 => {
            use crate::task::scheduler;
            let mut id = scheduler::current_linux_identity();
            id.keep_caps = arg2 == 1;
            scheduler::set_linux_identity(scheduler::current_tid(), id);
            0
        }
        23 | 24 => namespace::bounding(arg2, option == 24),
        3 => crate::task::scheduler::current_linux_identity().dumpable as u64,
        4 if arg2 <= 1 => {
            let mut id = crate::task::scheduler::current_linux_identity();
            id.dumpable = arg2 == 1;
            crate::task::scheduler::set_linux_identity(crate::task::scheduler::current_tid(), id);
            0
        }
        15 => {
            if arg2 == 0 {
                return linux_err(EFAULT);
            }
            if let Some(name) = handlers::helpers::read_user_str_safe(arg2) {
                let tid = crate::task::scheduler::current_tid();
                crate::task::scheduler::set_thread_name(tid, name);
                0
            } else {
                linux_err(EFAULT)
            }
        }
        16 => {
            if arg2 == 0 {
                return linux_err(EFAULT);
            }
            let name_buf = crate::task::scheduler::current_thread_name();
            let len = name_buf.iter().position(|&b| b == 0).unwrap_or(32);
            let limit = len.min(15);
            // Linux always writes 16 bytes.
            let mut write_buf = [0u8; 16];
            write_buf[..limit].copy_from_slice(&name_buf[..limit]);
            if !super::handlers::helpers::copy_to_user_bytes(arg2, &write_buf, write_buf.len()) {
                return linux_err(EFAULT);
            }
            0
        }
        36 => { // PR_SET_CHILD_SUBREAPER
            crate::task::scheduler::current_linux_subreaper(Some(arg2 != 0));
            0
        }
        37 => { // PR_GET_CHILD_SUBREAPER
            let value = crate::task::scheduler::current_linux_subreaper(None) as u32;
            if !handlers::helpers::copy_to_user_bytes(arg2, &value.to_le_bytes(), 4) {
                return linux_err(EFAULT);
            }
            0
        }
        38 if arg2 == 1 => {
            let mut id = crate::task::scheduler::current_linux_identity();
            id.no_new_privs = true;
            crate::task::scheduler::set_linux_identity(crate::task::scheduler::current_tid(), id);
            0
        }
        39 => crate::task::scheduler::current_linux_identity().no_new_privs as u64,
        _ => linux_err(EINVAL),
    }
}

/// One more than the highest descriptor that a process can get
const RLIMIT_NOFILE: u64 = 7;
/// Kinds of limits that Linux has
const RLIM_NLIMITS: u64 = 16;

pub(super) fn resource_limits(resource: u64) -> (u64, u64) {
    match resource {
        3 => (8 * 1024 * 1024, 8 * 1024 * 1024), // RLIMIT_STACK
        RLIMIT_NOFILE => {
            let (limit, hard) = crate::task::scheduler::current_fd_limits();
            (limit as u64, hard as u64)
        }
        8 => (8 * 1024 * 1024, 8 * 1024 * 1024), // RLIMIT_MEMLOCK, not for the administrator
        _ => (u64::MAX, u64::MAX),
    }
}

/// Only the limit of open files counts. The others are accepted without effect.
pub(super) fn set_resource_limit(resource: u64, cur: u64, max: u64) -> u64 {
    if cur > max || resource >= RLIM_NLIMITS {
        return linux_err(EINVAL);
    }
    if resource != RLIMIT_NOFILE {
        return 0;
    }
    let size = |n: u64| usize::try_from(n).unwrap_or(usize::MAX);
    // The administrator may ask for more than there is and gets what there is.
    let most = if crate::task::scheduler::current_thread_uid() == 0 {
        crate::task::scheduler::current_fd_limits().1
    } else {
        usize::MAX
    };
    if crate::task::scheduler::current_fd_set_limits(size(cur).min(most), size(max).min(most)) { 0 } else { linux_err(EPERM) }
}

pub(super) fn linux_prlimit64(pid: i32, resource: u64, new_limit: u64, old_limit: u64) -> u64 {
    if new_limit != 0 && !handlers::helpers::is_user_range_accessible(new_limit, 16)
        || old_limit != 0 && !handlers::helpers::is_user_range_writable(old_limit, 16) {
        return linux_err(EFAULT);
    }
    // Both can be the same memory.
    let wanted = (new_limit != 0).then(|| unsafe { (read_u64(new_limit, 0), read_u64(new_limit, 8)) });
    let (cur, max) = resource_limits(resource);
    // Any thread of this process stands for it. Others cannot be asked yet.
    if pid != 0 {
        let Some(tid) = job_pid(pid).filter(|&tid| crate::task::scheduler::thread_exists(tid)) else {
            return linux_err(ESRCH);
        };
        if !crate::task::scheduler::linux_owns_fds(tid) {
            return linux_err(EPERM);
        }
    }
    if resource >= RLIM_NLIMITS {
        return linux_err(EINVAL);
    }
    if let Some((cur, max)) = wanted {
        let result = set_resource_limit(resource, cur, max);
        if result != 0 {
            return result;
        }
    }
    if old_limit == 0 {
        return 0;
    }
    unsafe {
        write_u64(old_limit, 0, cur);
        write_u64(old_limit, 8, max);
    }
    0
}

pub(super) fn linux_setrlimit(resource: u64, limit_ptr: u64) -> u64 {
    if limit_ptr == 0 || !handlers::helpers::is_user_range_accessible(limit_ptr, 16) {
        return linux_err(EFAULT);
    }
    let (cur, max) = unsafe { (read_u64(limit_ptr, 0), read_u64(limit_ptr, 8)) };
    set_resource_limit(resource, cur, max)
}

fn futex_read_u32(uaddr: u64) -> Result<u32, i32> {
    if (uaddr & 0x3) != 0 {
        return Err(EINVAL);
    }
    if !handlers::helpers::is_user_range_accessible(uaddr, 4) {
        return Err(EFAULT);
    }
    Ok(unsafe { core::ptr::read_volatile(uaddr as *const u32) })
}

pub(super) fn futex_add_waiter_locked(queues: &mut Vec<LinuxFutexQueue>, key: FutexKey, tid: u32, mask: u32) {
    if let Some(queue) = queues.iter_mut().find(|q| q.key == key) {
        if !queue.waiters.iter().any(|&(t, _)| t == tid) {
            queue.waiters.push_back((tid, mask));
        }
        return;
    }
    let mut waiters = alloc::collections::VecDeque::with_capacity(4);
    waiters.push_back((tid, mask));
    queues.push(LinuxFutexQueue { key, waiters });
}

/// Remove `tid` from whichever futex queue it is on. Needed after a blocking
/// wait returns: FUTEX_REQUEUE may have moved the waiter to a different
/// uaddr, so removal must search by tid — removing by the original uaddr
/// would leak the entry and let a later wake on the requeue target hit a
/// thread that is no longer waiting.
pub(super) fn futex_remove_tid_locked(queues: &mut Vec<LinuxFutexQueue>, tid: u32) -> bool {
    for pos in 0..queues.len() {
        if let Some(idx) = queues[pos].waiters.iter().position(|(t, _)| *t == tid) {
            queues[pos].waiters.remove(idx);
            if queues[pos].waiters.is_empty() {
                queues.swap_remove(pos);
            }
            return true;
        }
    }
    false
}

/// Forced termination can skip the normal return from linux_futex_wait.
/// A dead waiter would consume the next wake-one, even after requeueing.
/// As in the wait path, take the futex lock outside the scheduler lock.
pub(crate) fn cancel_futex_wait(tid: u32) {
    futex_remove_tid_locked(&mut LINUX_FUTEX_QUEUES.lock(), tid);
}

pub(crate) fn futex_wake_addr(uaddr: u64, max_waiters: u32) -> u32 {
    futex_wake_masked(uaddr, max_waiters, u32::MAX, false)
}

fn futex_wake_masked(uaddr: u64, max_waiters: u32, mask: u32, private: bool) -> u32 {
    let key = futex_key(uaddr, private);
    if uaddr == 0 || max_waiters == 0 {
        return 0;
    }

    let mut tids: Vec<u32> = Vec::new();
    {
        let mut queues = LINUX_FUTEX_QUEUES.lock();
        if let Some(pos) = queues.iter().position(|q| q.key == key) {
            queues[pos].waiters.retain(|&(tid, bits)| {
                if bits & mask == 0 || tids.len() >= max_waiters as usize {
                    return true;
                }
                tids.push(tid);
                false
            });
            if queues[pos].waiters.is_empty() {
                queues.swap_remove(pos);
            }
        }
    }

    for tid in &tids {
        crate::task::scheduler::wake_thread(*tid);
    }
    tids.len() as u32
}

pub(super) fn read_timespec(timeout_ptr: u64, time32: bool) -> Result<[i64; 2], i32> {
    let len = if time32 { 8 } else { 16 };
    if timeout_ptr == 0 || (compat32() && timeout_ptr > (1u64 << 32) - len)
        || !handlers::helpers::is_user_range_accessible(timeout_ptr, len)
    {
        return Err(EFAULT);
    }
    let [sec, nsec] = if time32 {
        unsafe { (timeout_ptr as *const [i32; 2]).read_unaligned().map(i64::from) }
    } else {
        let [sec, nsec] = unsafe { (timeout_ptr as *const [i64; 2]).read_unaligned() };
        // i386 time64 uses a 64-bit time_t, a 32-bit long and a padding word.
        [sec, if compat32() { nsec as i32 as i64 } else { nsec }]
    };
    if sec < 0 || !(0..1_000_000_000).contains(&nsec) {
        return Err(EINVAL);
    }
    Ok([sec, nsec])
}

pub(super) fn futex_deadline(timeout_ptr: u64, absolute: bool, realtime: bool, time32: bool) -> Result<Option<u32>, i32> {
    if timeout_ptr == 0 {
        return Ok(None);
    }
    let [sec, nsec] = read_timespec(timeout_ptr, time32)?;

    let ns = (sec as u128)
        .saturating_mul(1_000_000_000)
        .saturating_add(nsec as u128);
    let remaining = if !absolute {
        ns
    } else {
        let clock_ns = if realtime {
            // Match CLOCK_REALTIME in clock_gettime and clock_nanosleep.
            // Dropping the fractional second turns a short wait into a
            // delay of up to an extra 999 ms on every retry.
            crate::time::wall_clock_unix_ns() as u128
        } else {
            linux_monotonic_ns()
        };
        ns.saturating_sub(clock_ns)
    };
    if remaining == 0 { return Err(ETIMEDOUT); }
    Ok(Some(deadline_tick(remaining) as u32))
}

fn linux_futex_wait(uaddr: u64, expected: u64, timeout_ptr: u64, op: u64, mask: u32, time32: bool) -> u64 {
    let expected = expected as u32;
    match futex_read_u32(uaddr) {
        Ok(value) if value == expected => {}
        Ok(_) => return linux_err(EAGAIN),
        Err(errno) => return linux_err(errno),
    }

    let key = futex_key(uaddr, op & 128 != 0);
    let absolute = op & FUTEX_CMD_MASK == FUTEX_WAIT_BITSET;
    let deadline = match futex_deadline(timeout_ptr, absolute, op & 256 != 0, time32) {
        Ok(deadline) => deadline,
        Err(errno) => return linux_err(errno),
    };
    futex_sleep(uaddr, expected, key, mask, deadline)
}

/// The same for native programs, see `syscall::word`: without a limit or for
/// some milliseconds.
pub(crate) fn futex_wait_word(uaddr: u64, expected: u32, ms: Option<u32>) -> u64 {
    let deadline = ms.map(|ms| deadline_tick(ms as u128 * 1_000_000) as u32);
    futex_sleep(uaddr, expected, futex_key(uaddr, false), u32::MAX, deadline)
}

fn futex_sleep(uaddr: u64, expected: u32, key: FutexKey, mask: u32, deadline: Option<u32>) -> u64 {
    use crate::{arch::hal, task::scheduler};
    let tid = scheduler::current_tid();
    let mut waited = false;
    loop {
        {
            let mut queues = LINUX_FUTEX_QUEUES.lock();
            // Search by tid, not uaddr: FUTEX_REQUEUE may have moved this
            // waiter to a different futex while it was blocked.
            let place = if waited {
                match queues.iter().find(|q| q.waiters.iter().any(|w| w.0 == tid)) {
                    Some(queue) => Some(queue.key),
                    None => return 0, // A wake has taken it off the queue.
                }
            } else {
                None
            };
            let now = hal::timer_current_ticks();
            let result = 'done: {
                match futex_read_u32(uaddr) {
                    Ok(value) if value == expected => {}
                    // The first word no longer matters on another queue.
                    _ if place.is_some_and(|other| other != key) => {}
                    // A wake may have missed this thread.
                    Ok(_) => break 'done if waited { 0 } else { linux_err(EAGAIN) },
                    Err(errno) => break 'done linux_err(errno),
                }
                if deadline.is_some_and(|end| now.wrapping_sub(end) as i32 >= 0) {
                    break 'done linux_err(ETIMEDOUT);
                }
                if place.is_none() {
                    futex_add_waiter_locked(&mut queues, key, tid, mask);
                }
                // Look at the word every 100 ms, but never report that as a
                // wake. Programs that wait without a loop, as with GLib's
                // g_cond_wait(), would go on too early.
                let check = (hal::timer_frequency_hz() / 10).max(1) as u32;
                let wait = deadline.map_or(check, |end| end.wrapping_sub(now).min(check));
                if scheduler::arm_signal_sleep(Some(now.wrapping_add(wait))) {
                    break 'done linux_err(if deadline.is_some() { EINTR } else { ERESTARTSYS });
                }
                u64::MAX
            };
            if result != u64::MAX {
                futex_remove_tid_locked(&mut queues, tid);
                return result;
            }
        }
        scheduler::schedule();
        scheduler::arm_signal_sleep(None);
        waited = true;
    }
}

/// FUTEX_REQUEUE / FUTEX_CMP_REQUEUE: wake up to `max_wake` waiters of
/// `uaddr`, move up to `max_requeue` of the remaining ones onto `uaddr2`.
/// Keep remaining waiters on the original word and preserve each bitset.
fn futex_requeue(
    uaddr: u64,
    max_wake: u32,
    max_requeue: u32,
    uaddr2: u64,
    expected: Option<u32>,
    private: bool,
) -> u64 {
    let (key, dest) = (futex_key(uaddr, private), futex_key(uaddr2, private));
    if uaddr == 0 || uaddr2 == 0 || uaddr == uaddr2 {
        return linux_err(EINVAL);
    }
    if let Some(expected) = expected {
        match futex_read_u32(uaddr) {
            Ok(value) if value == expected => {}
            Ok(_) => return linux_err(EAGAIN),
            Err(errno) => return linux_err(errno),
        }
    }

    let mut wake_tids: Vec<u32> = Vec::new();
    let mut requeued = 0u32;
    {
        let mut queues = LINUX_FUTEX_QUEUES.lock();
        if let Some(pos) = queues.iter().position(|q| q.key == key) {
            // Detach the whole source queue first; the borrow must end before
            // futex_add_waiter_locked touches the target queue.
            let mut src = queues.swap_remove(pos);
            let take = (max_wake as usize).min(src.waiters.len());
            wake_tids.extend(src.waiters.drain(..take).map(|(tid, _)| tid));
            while requeued < max_requeue {
                match src.waiters.pop_front() {
                    Some((tid, mask)) => {
                        futex_add_waiter_locked(&mut queues, dest, tid, mask);
                        requeued += 1;
                    }
                    None => break,
                }
            }
            if !src.waiters.is_empty() {
                queues.push(src);
            }
        }
    }
    for tid in &wake_tids {
        crate::task::scheduler::wake_thread(*tid);
    }
    wake_tids.len() as u64 + requeued as u64
}

/// FUTEX_WAKE_OP: atomically read-modify-write *uaddr2 per the encoded op,
/// wake `max_wake1` waiters on uaddr, and if the old value of *uaddr2
/// satisfies the encoded comparison, wake `max_wake2` waiters on uaddr2.
/// glibc uses this for pthread condition variable signalling.
fn linux_futex_wake_op(uaddr: u64, max_wake1: u32, max_wake2: u32, uaddr2: u64, val3: u64, private: bool) -> u64 {
    const FUTEX_OP_OPARG_SHIFT: u32 = 8;
    let mut op = ((val3 >> 28) & 0xf) as u32;
    let cmp = ((val3 >> 24) & 0xf) as u32;
    let mut oparg = ((val3 >> 12) & 0xfff) as u32;
    let cmparg = (val3 & 0xfff) as u32;
    if op & FUTEX_OP_OPARG_SHIFT != 0 {
        oparg = 1u32.wrapping_shl(oparg & 31);
        op &= !FUTEX_OP_OPARG_SHIFT;
    }

    // The RMW runs under the futex lock so it is at least serialized against
    // every other futex operation in the system.
    let old = {
        let _queues = LINUX_FUTEX_QUEUES.lock();
        let old = match futex_read_u32(uaddr2) {
            Ok(value) => value,
            Err(errno) => return linux_err(errno),
        };
        let new = match op {
            0 => oparg,                   // FUTEX_OP_SET
            1 => old.wrapping_add(oparg), // FUTEX_OP_ADD
            2 => old | oparg,             // FUTEX_OP_OR
            3 => old & !oparg,            // FUTEX_OP_ANDN
            4 => old ^ oparg,             // FUTEX_OP_XOR
            _ => return linux_err(ENOSYS),
        };
        if !handlers::helpers::copy_to_user_bytes(uaddr2, &new.to_le_bytes(), 4) {
            return linux_err(EFAULT);
        }
        old
    };

    let mut woken = futex_wake_masked(uaddr, max_wake1, u32::MAX, private) as u64;
    let old_signed = old as i32;
    let cmparg_signed = cmparg as i32;
    let cond = match cmp {
        0 => old == cmparg,          // FUTEX_OP_CMP_EQ
        1 => old != cmparg,          // FUTEX_OP_CMP_NE
        2 => old_signed < cmparg_signed,  // FUTEX_OP_CMP_LT
        3 => old_signed <= cmparg_signed, // FUTEX_OP_CMP_LE
        4 => old_signed > cmparg_signed,  // FUTEX_OP_CMP_GT
        5 => old_signed >= cmparg_signed, // FUTEX_OP_CMP_GE
        _ => return linux_err(ENOSYS),
    };
    if cond {
        woken += futex_wake_masked(uaddr2, max_wake2, u32::MAX, private) as u64;
    }
    woken
}

pub(super) fn linux_futex(
    uaddr: u64,
    op: u64,
    val: u64,
    timeout_ptr: u64,
    uaddr2: u64,
    val3: u64,
    time32: bool,
) -> u64 {
    let cmd = op & FUTEX_CMD_MASK;
    let private = op & 128 != 0;
    let mask = if matches!(cmd, FUTEX_WAIT_BITSET | FUTEX_WAKE_BITSET) {
        if val3 as u32 == 0 { return linux_err(EINVAL); }
        val3 as u32
    } else { u32::MAX };
    if op & 256 != 0 && !matches!(cmd, FUTEX_WAIT_BITSET | FUTEX_LOCK_PI2) {
        return linux_err(ENOSYS);
    }
    match cmd {
        FUTEX_WAIT | FUTEX_WAIT_BITSET => linux_futex_wait(uaddr, val, timeout_ptr, op, mask, time32),
        FUTEX_WAKE | FUTEX_WAKE_BITSET => futex_wake_masked(uaddr, val as u32, mask, private) as u64,
        // For REQUEUE ops the 4th argument is val2 (max requeue count), not
        // a timeout pointer.
        FUTEX_REQUEUE => futex_requeue(uaddr, val as u32, timeout_ptr as u32, uaddr2, None, private),
        FUTEX_CMP_REQUEUE => {
            futex_requeue(uaddr, val as u32, timeout_ptr as u32, uaddr2, Some(val3 as u32), private)
        }
        // For WAKE_OP the 4th argument is val2 (max wakes on uaddr2).
        FUTEX_WAKE_OP => linux_futex_wake_op(uaddr, val as u32, timeout_ptr as u32, uaddr2, val3, private),
        // The limit of the older call is always a time of CLOCK_REALTIME.
        FUTEX_LOCK_PI | FUTEX_LOCK_PI2 | FUTEX_TRYLOCK_PI => super::futex_pi::lock(
            uaddr, timeout_ptr, cmd == FUTEX_LOCK_PI || op & 256 != 0, private, time32, cmd == FUTEX_TRYLOCK_PI,
        ),
        FUTEX_UNLOCK_PI => super::futex_pi::unlock(uaddr, private),
        _ => linux_err(ENOSYS),
    }
}

pub(super) fn linux_now_seconds() -> u64 {
    crate::time::wall_clock_unix_secs()
}

pub(super) fn linux_monotonic_ns() -> u128 {
    crate::arch::hal::timer_elapsed_ns() as u128
}

fn linux_monotonic_time() -> (u64, u64) {
    let total_ns = linux_monotonic_ns();
    (
        (total_ns / 1_000_000_000) as u64,
        (total_ns % 1_000_000_000) as u64,
    )
}
