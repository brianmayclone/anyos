//! Linux i386 system calls from the compatibility-mode INT 0x80 gate.
//! Only calls with matching data layouts may reuse the 64-bit handlers.
use super::*;
use crate::{
    arch::x86::idt::InterruptFrame,
    task::{abi::AbiPersonality, scheduler},
};

pub(crate) fn interrupt(frame: &mut InterruptFrame) {
    if frame.cs != 0x1b || scheduler::current_thread_abi() != AbiPersonality::LinuxI386 {
        frame.rax = linux_err(ENOSYS);
        return;
    }
    // The interrupt gate masked IF until after SWAPGS and the frame save.
    // Linux I/O and waits, like their SYSCALL counterparts, can sleep.
    unsafe { core::arch::asm!("sti", options(nostack)) };
    scheduler::stop_retired_user_thread();
    let args = [frame.rbx, frame.rcx, frame.rdx, frame.rsi, frame.rdi, frame.rbp]
        .map(|r| r as u32 as u64);
    let call = frame.rax as u32;
    crate::task::debug::before_interrupt_syscall(frame);
    frame.rax = seccomp::check(frame.rax as u32, frame.rip, args, None).unwrap_or_else(|| match frame.rax as u32 {
        119 => handlers::linux_sigreturn32(frame, false),
        173 => handlers::linux_sigreturn32(frame, true),
        _ => dispatch32(frame),
    }) as u32 as u64;
    handlers::deliver_pending_signal_linux32(frame, call);
    crate::memory::virtual_mem::finish_cow_writes();
    scheduler::stop_retired_user_thread();
    crate::task::debug::after_interrupt(frame, true);
    unsafe { core::arch::asm!("cli", options(nostack)) };
}

// i386 socketcall packs arguments into an array of 32-bit words. Copy only
// the words the selected operation needs. send/recv are the corresponding
// six-argument operations with no address, accept is accept4 with flags 0.
fn unpack_socketcall(call: u64, ptr: u64) -> Result<(u32, [u64; 6]), u64> {
    let (nr, words) = match call {
        1 => (359, 3),
        2 => (361, 3),
        3 => (362, 3),
        4 => (363, 2),
        5 => (364, 3),
        6 => (367, 3),
        7 => (368, 3),
        8 => (360, 4),
        9 => (369, 4),
        10 => (371, 4),
        11 => (369, 6),
        12 => (371, 6),
        13 => (373, 2),
        14 => (366, 5),
        15 => (365, 5),
        16 => (370, 3),
        17 => (372, 3),
        18 => (364, 4),
        19 => return Err(linux_err(ENOSYS)), // recvmmsg
        20 => (345, 4),
        _ => return Err(linux_err(EINVAL)),
    };
    let len = words * 4;
    if ptr + len > 1u64 << 32 {
        return Err(linux_err(EFAULT));
    }
    let input =
        handlers::helpers::copy_user_bytes(ptr, len as usize, 24).ok_or(linux_err(EFAULT))?;
    let mut args = [0; 6];
    for (arg, word) in args.iter_mut().zip(input.chunks_exact(4)) {
        *arg = u32::from_le_bytes([word[0], word[1], word[2], word[3]]) as u64;
    }
    Ok((nr, args))
}

fn dispatch32(frame: &InterruptFrame) -> u64 {
    let mut args = [
        frame.rbx, frame.rcx, frame.rdx, frame.rsi, frame.rdi, frame.rbp,
    ]
    .map(|r| r as u32 as u64);
    let mut number = frame.rax as u32;
    if number == 102 {
        (number, args) = match unpack_socketcall(args[0], args[1]) {
            Ok(pair) => pair,
            Err(error) => return error,
        };
    }
    let [a, b, c, d, e, f] = args;
    let nr = match number {
        1 => LINUX_SYS_EXIT,
        2 => LINUX_SYS_FORK,
        3 => LINUX_SYS_READ,
        4 => LINUX_SYS_WRITE,
        5 => LINUX_SYS_OPEN,
        8 => LINUX_SYS_CREAT,
        6 => LINUX_SYS_CLOSE,
        7 => return waitpid(a as i32, b, c, 0),
        10 => LINUX_SYS_UNLINK,
        11 => LINUX_SYS_EXECVE,
        12 => LINUX_SYS_CHDIR,
        13 => LINUX_SYS_TIME,
        14 => LINUX_SYS_MKNOD,
        15 => LINUX_SYS_CHMOD,
        19 => {
            args[1] = b as i32 as i64 as u64;
            LINUX_SYS_LSEEK
        }
        20 => LINUX_SYS_GETPID,
        21 => LINUX_SYS_MOUNT,
        27 => LINUX_SYS_ALARM,
        29 => LINUX_SYS_PAUSE,
        30 => LINUX_SYS_UTIME,
        33 => LINUX_SYS_ACCESS,
        37 => LINUX_SYS_KILL,
        38 => LINUX_SYS_RENAME,
        39 => LINUX_SYS_MKDIR,
        40 => LINUX_SYS_RMDIR,
        41 => LINUX_SYS_DUP,
        42 => LINUX_SYS_PIPE,
        45 => LINUX_SYS_BRK,
        52 => LINUX_SYS_UMOUNT2,
        // Network ioctls handle the compat ifconf/ifreq layout explicitly.
        // Only fixed-width tty structures. The framebuffer ABI, in
        // particular, embeds unsigned long fields in fb_fix_screeninfo.
        // Drivers know the 32-bit layout of their own requests.
        48 => return linux_old_signal(a, b),
        136 => LINUX_SYS_PERSONALITY,
        54 if module_dev::is_open(a as u32) => LINUX_SYS_IOCTL,
        54 if matches!(
            b,
            0x5401..=0x5404 | 0x540e..=0x5410 | 0x5413 | 0x5414 | 0x541b | 0x5421 | 0x5450..=0x5452 | 0x802c542a | 0x402c542b..=0x402c542d
                | 0x8910 | 0x8912..=0x8915 | 0x8919 | 0x891b | 0x8927 | 0x8933
                | 0x5420 | 0x80045430 | 0x40045431 | 0x80045438 | 0x80045439 | 0x5441 // Unix98 PTY controls
        ) =>
        {
            LINUX_SYS_IOCTL
        }
        // Locks use struct flock (5..=7) or struct flock64.
        55 | 221 if matches!(b, 0..=7 | 1030..=1034) => LINUX_SYS_FCNTL,
        221 if matches!(b, 12..=14 | 36..=38) => LINUX_SYS_FCNTL,
        57 => LINUX_SYS_SETPGID,
        60 => LINUX_SYS_UMASK,
        63 => LINUX_SYS_DUP2,
        64 => LINUX_SYS_GETPPID,
        65 => LINUX_SYS_GETPGRP,
        66 => LINUX_SYS_SETSID,
        67 => return linux_old_sigaction(a, b, c),
        78 => LINUX_SYS_GETTIMEOFDAY,
        83 => LINUX_SYS_SYMLINK,
        85 => LINUX_SYS_READLINK,
        91 => LINUX_SYS_MUNMAP,
        92 | 93 => {
            // The original ABI takes a signed, 32-bit off_t.
            args[1] = b as i32 as i64 as u64;
            if number == 92 { LINUX_SYS_TRUNCATE } else { LINUX_SYS_FTRUNCATE }
        }
        94 => LINUX_SYS_FCHMOD,
        96 => LINUX_SYS_GETPRIORITY,
        97 => LINUX_SYS_SETPRIORITY,
        104 => LINUX_SYS_SETITIMER,
        105 => LINUX_SYS_GETITIMER,
        114 => return waitpid(a as i32, b, c, d),
        116 => LINUX_SYS_SYSINFO,
        117 => return ipc(a, b, c, d, e, f),
        118 => LINUX_SYS_FSYNC,
        120 => LINUX_SYS_CLONE,
        74 => LINUX_SYS_SETHOSTNAME,
        121 => LINUX_SYS_SETDOMAINNAME,
        122 => LINUX_SYS_UNAME,
        125 => LINUX_SYS_MPROTECT,
        126 => return linux_sigprocmask(a, b, c, 4),
        132 => LINUX_SYS_GETPGID,
        140 => return llseek(a as u32, b << 32 | c, d, e),
        143 => LINUX_SYS_FLOCK,
        144 => LINUX_SYS_MSYNC,
        145 => LINUX_SYS_READV,
        146 => LINUX_SYS_WRITEV,
        147 => LINUX_SYS_GETSID,
        148 => LINUX_SYS_FDATASYNC,
        150 => LINUX_SYS_MLOCK,
        151 => LINUX_SYS_MUNLOCK,
        154 => LINUX_SYS_SCHED_SETPARAM,
        155 => LINUX_SYS_SCHED_GETPARAM,
        156 => LINUX_SYS_SCHED_SETSCHEDULER,
        157 => LINUX_SYS_SCHED_GETSCHEDULER,
        158 => LINUX_SYS_SCHED_YIELD,
        159 => LINUX_SYS_SCHED_GET_PRIORITY_MAX,
        160 => LINUX_SYS_SCHED_GET_PRIORITY_MIN,
        161 => LINUX_SYS_SCHED_RR_GET_INTERVAL,
        162 => return linux_clock_nanosleep(0, 0, a, b, true),
        168 => LINUX_SYS_POLL,
        172 => LINUX_SYS_PRCTL,
        174 => LINUX_SYS_RT_SIGACTION,
        175 => LINUX_SYS_RT_SIGPROCMASK,
        176 => LINUX_SYS_RT_SIGPENDING,
        177 | 421 => {
            args[5] = u64::from(number == 177);
            LINUX_SYS_RT_SIGTIMEDWAIT
        }
        178 => LINUX_SYS_RT_SIGQUEUEINFO,
        238 => LINUX_SYS_TKILL,
        324 => {
            // Position and length, each with the low word first.
            args[2] = c | (d << 32);
            args[3] = e | (f << 32);
            LINUX_SYS_FALLOCATE
        }
        335 => LINUX_SYS_RT_TGSIGQUEUEINFO,
        179 => LINUX_SYS_RT_SIGSUSPEND,
        180 | 181 => {
            // i386 passes the signed 64-bit offset in esi (low), edi (high).
            args[3] = d | (e << 32);
            if number == 180 { LINUX_SYS_PREAD64 } else { LINUX_SYS_PWRITE64 }
        }
        183 => LINUX_SYS_GETCWD,
        186 => LINUX_SYS_SIGALTSTACK,
        75 => {
            if !handlers::helpers::is_user_range_accessible(b, 8) {
                return linux_err(EFAULT);
            }
            // The largest number stands for "no limit" there too.
            let wide = |n: u32| if n == u32::MAX { u64::MAX } else { u64::from(n) };
            let both = unsafe { read_u64(b, 0) };
            let (cur, max) = (both as u32, (both >> 32) as u32);
            return set_resource_limit(a, wide(cur), wide(max));
        }
        76 | 191 => return getrlimit(a, b),
        192 => return linux_mmap(a, b, c, d, e as u32, f << 12),
        193 | 194 => {
            // i386 passes loff_t low word first, with no alignment hole.
            args[1] = b | (c << 32);
            if number == 193 { LINUX_SYS_TRUNCATE } else { LINUX_SYS_FTRUNCATE }
        }
        195 => LINUX_SYS_STAT,
        196 => LINUX_SYS_LSTAT,
        197 => LINUX_SYS_FSTAT,
        199 => LINUX_SYS_GETUID,
        200 => LINUX_SYS_GETGID,
        201 => LINUX_SYS_GETEUID,
        202 => LINUX_SYS_GETEGID,
        212 => LINUX_SYS_CHOWN, // chown32, including -1 to preserve an ID
        217 => LINUX_SYS_PIVOT_ROOT,
        218 => LINUX_SYS_MINCORE, // Mesa checks pointers with it
        219 => LINUX_SYS_MADVISE,
        220 => LINUX_SYS_GETDENTS64,
        224 => LINUX_SYS_GETTID,
        225 => {
            args = [a, b | (c << 32), d, 0, 0, 0];
            LINUX_SYS_READAHEAD
        }
        240 => return linux_futex(a, b, c, d, e, f, true),
        241 => LINUX_SYS_SCHED_SETAFFINITY,
        242 => LINUX_SYS_SCHED_GETAFFINITY,
        243 => return set_thread_area(a),
        250 => {
            args = [a, b | (c << 32), d, e, 0, 0];
            LINUX_SYS_FADVISE64
        }
        252 => LINUX_SYS_EXIT_GROUP,
        254 => LINUX_SYS_EPOLL_CREATE,
        255 => LINUX_SYS_EPOLL_CTL,
        256 => LINUX_SYS_EPOLL_WAIT,
        258 => LINUX_SYS_SET_TID_ADDRESS,
        259 => LINUX_SYS_TIMER_CREATE,
        260 => return itimer::settime(a as i32, b as u32, c, d, true),
        261 => return itimer::gettime(a as i32, b, true),
        262 => LINUX_SYS_TIMER_GETOVERRUN,
        263 => LINUX_SYS_TIMER_DELETE,
        265 => return linux_clock_gettime(a, b, true),
        266 => return linux_clock_getres(a, b, true),
        267 => return linux_clock_nanosleep(a, b, c, d, true),
        268 | 269 if b != I386_STATFS64_SIZE => return linux_err(EINVAL),
        268 => return linux_statfs(a, c),
        269 => return linux_fstatfs(a as u32, c),
        270 => LINUX_SYS_TGKILL,
        271 => LINUX_SYS_UTIMES,
        272 => {
            args = [a, b | (c << 32), d | (e << 32), f, 0, 0];
            LINUX_SYS_FADVISE64
        }
        nr @ 277..=282 => return mqueue::syscall(nr as u64 - 37, a, b, c, d, e, true),
        nr @ 418..=419 => return mqueue::syscall(nr as u64 - 176, a, b, c, d, e, false),
        284 => LINUX_SYS_WAITID,
        290 => LINUX_SYS_IOPRIO_GET,
        295 => LINUX_SYS_OPENAT,
        296 => LINUX_SYS_MKDIRAT,
        297 => LINUX_SYS_MKNODAT,
        299 => LINUX_SYS_FUTIMESAT,
        300 => LINUX_SYS_NEWFSTATAT,
        301 => LINUX_SYS_UNLINKAT,
        302 => LINUX_SYS_RENAMEAT,
        304 => LINUX_SYS_SYMLINKAT,
        305 => LINUX_SYS_READLINKAT,
        306 => LINUX_SYS_FCHMODAT,
        307 => LINUX_SYS_FACCESSAT,
        308 => return linux_pselect6(a, b, c, d, e, f, true),
        // pollfd and the kernel sigset are fixed-width. Carry the timespec
        // layout in the unused last argument through the namespace checks.
        309 | 414 => {
            args[5] = u64::from(number == 309);
            LINUX_SYS_PPOLL
        }
        311 => LINUX_SYS_SET_ROBUST_LIST,
        312 => LINUX_SYS_GET_ROBUST_LIST,
        313 => LINUX_SYS_SPLICE,
        315 => LINUX_SYS_TEE,
        319 => LINUX_SYS_EPOLL_PWAIT,
        // Preserve the time layout in the unused fifth argument. Both forms
        // must pass the same namespace restrictions as native utimensat.
        320 | 412 => {
            args[4] = u64::from(number == 320);
            LINUX_SYS_UTIMENSAT
        }
        310 => LINUX_SYS_UNSHARE,
        346 => LINUX_SYS_SETNS,
        321 => LINUX_SYS_SIGNALFD,
        322 => LINUX_SYS_TIMERFD_CREATE,
        323 => LINUX_SYS_EVENTFD,
        325 => return event::timerfd::settime(a as u32, b as u32, c, d, true),
        326 => return event::timerfd::gettime(a as u32, b, true),
        327 => LINUX_SYS_SIGNALFD4,
        328 => LINUX_SYS_EVENTFD2,
        329 => LINUX_SYS_EPOLL_CREATE1,
        330 => LINUX_SYS_DUP3,
        331 => LINUX_SYS_PIPE2,
        340 => LINUX_SYS_PRLIMIT64,
        337 | 417 => {
            args[5] = u64::from(number == 337);
            LINUX_SYS_RECVMMSG
        }
        345 => LINUX_SYS_SENDMMSG,
        351 => LINUX_SYS_SCHED_SETATTR,
        352 => LINUX_SYS_SCHED_GETATTR,
        353 => LINUX_SYS_RENAMEAT2,
        354 => LINUX_SYS_SECCOMP,
        355 => LINUX_SYS_GETRANDOM,
        356 => LINUX_SYS_MEMFD_CREATE,
        358 => LINUX_SYS_EXECVEAT,
        359 => LINUX_SYS_SOCKET,
        360 => LINUX_SYS_SOCKETPAIR,
        361 => LINUX_SYS_BIND,
        362 => LINUX_SYS_CONNECT,
        363 => LINUX_SYS_LISTEN,
        364 => LINUX_SYS_ACCEPT4,
        365 if b == 0 && matches!(c, 4 | 11) => LINUX_SYS_GETSOCKOPT, // IP_OPTIONS, IP_RECVERR
        366 if b == 0 && matches!(c, 4 | 11) => LINUX_SYS_SETSOCKOPT,
        // TCP integer options share the same representation on both ABIs.
        365 if b == 6 || (b == 41 && c == 26) => LINUX_SYS_GETSOCKOPT, // IPV6_V6ONLY
        366 if b == 6 || (b == 41 && c == 26) => LINUX_SYS_SETSOCKOPT,
        365 if b == 1 && matches!(c, 4 | 7 | 8 | 9 | 16 | 17 | 20 | 21 | 66 | 67) => LINUX_SYS_GETSOCKOPT,
        366 if b == 1 && matches!(c, 9 | 16 | 20 | 21 | 66 | 67) => LINUX_SYS_SETSOCKOPT,
        365 | 366 => return linux_err(92), // ENOPROTOOPT
        367 => LINUX_SYS_GETSOCKNAME,
        368 => LINUX_SYS_GETPEERNAME,
        369 => LINUX_SYS_SENDTO,
        370 => LINUX_SYS_SENDMSG,
        371 => LINUX_SYS_RECVFROM,
        372 => LINUX_SYS_RECVMSG,
        373 => LINUX_SYS_SHUTDOWN,
        383 => LINUX_SYS_STATX,
        // Share the explicit ENOSYS response until the scheduler can honor
        // Linux restartable critical sections on both architectures.
        386 => LINUX_SYS_RSEQ,
        393 => LINUX_SYS_SEMGET,
        // Scalar commands only. IPC_STAT needs separate compat layouts.
        394 if matches!(c & !0x100, 0 | 11 | 12 | 14..=16) => return linux_semctl(a, b, c & !0x100, d),
        395 => LINUX_SYS_SHMGET,
        396 if b & !0x100 == 0 => return linux_shmctl(a, 0, 0),
        397 => LINUX_SYS_SHMAT,
        398 => LINUX_SYS_SHMDT,
        403 => LINUX_SYS_CLOCK_GETTIME,
        406 => LINUX_SYS_CLOCK_GETRES,
        407 => LINUX_SYS_CLOCK_NANOSLEEP,
        408 => LINUX_SYS_TIMER_GETTIME,
        409 => LINUX_SYS_TIMER_SETTIME,
        410 => LINUX_SYS_TIMERFD_GETTIME,
        411 => LINUX_SYS_TIMERFD_SETTIME,
        413 => LINUX_SYS_PSELECT6,
        420 => return linux_semop(a, b, c, d),
        422 => LINUX_SYS_FUTEX,
        423 => LINUX_SYS_SCHED_RR_GET_INTERVAL,
        434 => LINUX_SYS_PIDFD_OPEN,
        435 => LINUX_SYS_CLONE3,
        436 => LINUX_SYS_CLOSE_RANGE,
        437 => LINUX_SYS_OPENAT2,
        439 => LINUX_SYS_FACCESSAT2,
        441 => LINUX_SYS_EPOLL_PWAIT2,
        452 => LINUX_SYS_FCHMODAT2,
        442 => LINUX_SYS_MOUNT_SETATTR,
        0x4159_564e => return venus::dispatch(args),
        n => {
            crate::serial_verbose_println!("lxe i386: unsupported syscall {}", n);
            return linux_err(ENOSYS);
        }
    };
    let mut regs = SyscallRegs {
        rax: nr,
        rdi: frame.rdi,
        rsi: frame.rsi,
        rdx: frame.rdx,
        r10: frame.r10,
        r8: frame.r8,
        r9: frame.r9,
        rip: frame.rip,
        rsp: frame.rsp,
        cs: frame.cs,
        ss: frame.ss,
        rflags: frame.rflags,
        r15: frame.r15,
        r14: frame.r14,
        r13: frame.r13,
        r12: frame.r12,
        r11: frame.r11,
        rbp: frame.rbp,
        rcx: frame.rcx,
        rbx: frame.rbx,
    };
    // Fork resumes immediately after INT 0x80 with all registers except
    // EAX unchanged. Never save the x86-64 argument shuffle in the child.
    // On i386 clone takes TLS in ESI and the child TID pointer in EDI.
    match nr {
        LINUX_SYS_FORK => return linux_fork(&regs),
        LINUX_SYS_CLONE => return linux_clone(&regs, a, b, c, e, d),
        LINUX_SYS_CLONE3 => return linux_clone3(&regs, a, b),
        _ => {}
    }
    [regs.rdi, regs.rsi, regs.rdx, regs.r10, regs.r8, regs.r9] = args;
    // Both interval layouts must pass through the same namespace filter.
    dispatch_checked(&mut regs, number == 161)
}

// waitpid and wait4 share the same child selection and reaping rules.
fn waitpid(pid: i32, status: u64, options: u64, usage: u64) -> u64 {
    use scheduler::LinuxChildStatus;
    const WNOHANG: u64 = 1;
    if options & !(WNOHANG | 2 | 8 | 0xe000_0000) != 0 {
        return linux_err(EINVAL);
    }
    if (status != 0 && !handlers::helpers::is_user_range_writable(status, 4))
        || (usage != 0 && !handlers::helpers::is_user_range_writable(usage, 72))
    {
        return linux_err(EFAULT);
    }
    let Some(target) = scheduler::LinuxChildren::from_pid(pid) else {
        return linux_err(ECHILD);
    };
    let changes = scheduler::LinuxChanges::from_options(options, true);
    let mut used = (0, 0);
    let (pid, value) = match scheduler::linux_wait_child(target, changes, options & WNOHANG != 0, false) {
        LinuxChildStatus::Missing => return linux_err(ECHILD),
        LinuxChildStatus::Interrupted => return linux_err(ERESTARTSYS),
        LinuxChildStatus::Running => return 0,
        LinuxChildStatus::Exited { pid, code, ticks, .. } => {
            used = ticks;
            (pid, linux_wait_status(code))
        }
        LinuxChildStatus::Job { pid, event, .. } => (pid, linux_job_status(event)),
    };
    if status != 0 {
        unsafe { write_u32(status, 0, value) };
    }
    if usage != 0 && !put_rusage(usage, used) {
        return linux_err(EFAULT);
    }
    pid as u64
}

// A pthread passes the parent's allocated slot in its user_desc. Only
// set_thread_area may allocate the slot and write its index back.
pub(super) fn tls_base(ptr: u64, allocate: bool) -> Result<u32, i32> {
    use crate::arch::x86::gdt;
    if ptr > (1u64 << 32) - 16 || !handlers::helpers::is_user_range_accessible(ptr, 16) {
        return Err(EFAULT);
    }
    let [index, base, limit, flags] = unsafe { (ptr as *const [u32; 4]).read_unaligned() };
    if (index != gdt::TLS_INDEX && !(allocate && index == u32::MAX))
        || limit != 0xfffff
        || flags & 0x3f != 0x11
    {
        return Err(EINVAL);
    }
    Ok(base)
}

fn set_thread_area(ptr: u64) -> u64 {
    use crate::arch::{
        hal,
        x86::{gdt, power, smp},
    };
    if !handlers::helpers::is_user_range_writable(ptr, 16) {
        return linux_err(EFAULT);
    }
    let base = match tls_base(ptr, true) {
        Ok(base) => base,
        Err(errno) => return linux_err(errno),
    };
    unsafe {
        write_u32(ptr, 0, gdt::TLS_INDEX);
    }
    let irq = hal::save_and_disable_interrupts();
    scheduler::set_thread_user_gs_base(scheduler::current_tid(), base as u64);
    unsafe {
        gdt::install_user_tls(smp::current_cpu_id() as usize, base);
        power::wrmsr(0xC000_0102, base as u64);
    }
    hal::restore_interrupt_state(irq);
    0
}

fn getrlimit(resource: u64, ptr: u64) -> u64 {
    if !handlers::helpers::is_user_range_writable(ptr, 8) {
        return linux_err(EFAULT);
    }
    let (cur, max) = resource_limits(resource);
    unsafe {
        write_u32(ptr, 0, cur as u32);
        write_u32(ptr, 4, max as u32);
    }
    0
}

fn llseek(fd: u32, offset: u64, result: u64, whence: u64) -> u64 {
    if !handlers::helpers::is_user_range_writable(result, 8) {
        return linux_err(EFAULT);
    }
    let pos = linux_lseek(fd, offset, whence);
    if linux_is_err(pos) {
        return pos;
    }
    unsafe {
        write_u64(result, 0, pos);
    }
    0
}

// The original i386 syscall multiplexes System V IPC. SEMCTL receives a
// pointer to a 32-bit union, SHMAT writes back the address via its third arg.
fn ipc(call: u64, first: u64, second: u64, third: u64, ptr: u64, fifth: u64) -> u64 {
    match call & 0xffff {
        1 => linux_semop(first, ptr, second, 0),
        2 => linux_semget(first, second, third),
        3 if matches!(third & !0x100, 0 | 11 | 12 | 14..=16) => {
            if !handlers::helpers::is_user_range_accessible(ptr, 4) {
                return linux_err(EFAULT);
            }
            let arg = unsafe { (ptr as *const u32).read_unaligned() };
            linux_semctl(first, second, third & !0x100, arg as u64)
        }
        4 if fifth == 0 => linux_semop(first, ptr, second, 0),
        21 => {
            if !handlers::helpers::is_user_range_writable(third, 4) {
                return linux_err(EFAULT);
            }
            let addr = linux_shmat(first, ptr, second);
            if linux_is_err(addr) {
                return addr;
            }
            unsafe {
                write_u32(third, 0, addr as u32);
            }
            0
        }
        22 => linux_shmdt(ptr),
        23 => linux_shmget(first, second, third),
        24 if second & !0x100 == 0 => linux_shmctl(first, 0, 0),
        _ => linux_err(ENOSYS),
    }
}
