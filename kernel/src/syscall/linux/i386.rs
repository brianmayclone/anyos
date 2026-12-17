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
    frame.rax = dispatch32(frame) as u32 as u64;
    crate::memory::virtual_mem::finish_cow_writes();
    scheduler::stop_retired_user_thread();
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
        18 => (364, 4),
        // msghdr, mmsghdr and ancillary data need i386 layout conversion.
        16 | 17 | 19 | 20 => return Err(linux_err(ENOSYS)),
        _ => return Err(linux_err(EINVAL)),
    };
    let len = words * 4;
    if ptr + len > 1u64 << 32 {
        return Err(linux_err(EFAULT));
    }
    let input = handlers::helpers::copy_user_bytes(ptr, len as usize, 24).ok_or(linux_err(EFAULT))?;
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
        3 => LINUX_SYS_READ,
        4 => LINUX_SYS_WRITE,
        5 => LINUX_SYS_OPEN,
        6 => LINUX_SYS_CLOSE,
        10 => LINUX_SYS_UNLINK,
        11 => LINUX_SYS_EXECVE,
        12 => LINUX_SYS_CHDIR,
        13 => LINUX_SYS_TIME,
        15 => LINUX_SYS_CHMOD,
        20 => LINUX_SYS_GETPID,
        33 => LINUX_SYS_ACCESS,
        38 => LINUX_SYS_RENAME,
        39 => LINUX_SYS_MKDIR,
        40 => LINUX_SYS_RMDIR,
        41 => LINUX_SYS_DUP,
        42 => LINUX_SYS_PIPE,
        45 => LINUX_SYS_BRK,
        // Only fixed-width tty structures. The framebuffer ABI, in
        // particular, embeds unsigned long fields in fb_fix_screeninfo.
        54 if matches!(
            b,
            0x5401..=0x5404 | 0x540f | 0x5410 | 0x5413 | 0x5414 | 0x541b | 0x5421 | 0x802c542a
        ) =>
        {
            LINUX_SYS_IOCTL
        }
        // F_DUPFD, F_GETFD, F_SETFD, F_GETFL, F_SETFL and F_DUPFD_CLOEXEC.
        // Reject both forms of struct flock until translated explicitly.
        55 | 221 if matches!(b, 0..=4 | 1030) => LINUX_SYS_FCNTL,
        60 => LINUX_SYS_UMASK,
        63 => LINUX_SYS_DUP2,
        64 => LINUX_SYS_GETPPID,
        78 => LINUX_SYS_GETTIMEOFDAY,
        85 => LINUX_SYS_READLINK,
        91 => LINUX_SYS_MUNMAP,
        94 => LINUX_SYS_FCHMOD,
        117 => return ipc(a, b, c, d, e, f),
        118 => LINUX_SYS_FSYNC,
        122 => LINUX_SYS_UNAME,
        125 => LINUX_SYS_MPROTECT,
        140 => return llseek(a as u32, b << 32 | c, d, e),
        143 => LINUX_SYS_FLOCK,
        145 => LINUX_SYS_READV,
        146 => LINUX_SYS_WRITEV,
        148 => LINUX_SYS_FDATASYNC,
        158 => LINUX_SYS_SCHED_YIELD,
        168 => LINUX_SYS_POLL,
        172 => LINUX_SYS_PRCTL,
        175 => LINUX_SYS_RT_SIGPROCMASK,
        183 => LINUX_SYS_GETCWD,
        191 => return getrlimit(a, b),
        192 => return linux_mmap(a, b, c, d, e as u32, f << 12),
        195 => LINUX_SYS_STAT,
        196 => LINUX_SYS_LSTAT,
        197 => LINUX_SYS_FSTAT,
        199 => LINUX_SYS_GETUID,
        200 => LINUX_SYS_GETGID,
        201 => LINUX_SYS_GETEUID,
        202 => LINUX_SYS_GETEGID,
        219 => LINUX_SYS_MADVISE,
        220 => LINUX_SYS_GETDENTS64,
        224 => LINUX_SYS_GETTID,
        240 => return linux_futex(a, b, c, d, e, f, true),
        242 => LINUX_SYS_SCHED_GETAFFINITY,
        243 => return set_thread_area(a),
        252 => LINUX_SYS_EXIT_GROUP,
        254 => LINUX_SYS_EPOLL_CREATE,
        255 => LINUX_SYS_EPOLL_CTL,
        256 => LINUX_SYS_EPOLL_WAIT,
        258 => LINUX_SYS_SET_TID_ADDRESS,
        265 => return linux_clock_gettime(a, b, true),
        266 => return linux_clock_getres(a, b, true),
        270 => LINUX_SYS_TGKILL,
        295 => LINUX_SYS_OPENAT,
        296 => LINUX_SYS_MKDIRAT,
        300 => LINUX_SYS_NEWFSTATAT,
        301 => LINUX_SYS_UNLINKAT,
        302 => LINUX_SYS_RENAMEAT,
        305 => LINUX_SYS_READLINKAT,
        307 => LINUX_SYS_FACCESSAT,
        319 => LINUX_SYS_EPOLL_PWAIT,
        323 => LINUX_SYS_EVENTFD,
        328 => LINUX_SYS_EVENTFD2,
        329 => LINUX_SYS_EPOLL_CREATE1,
        330 => LINUX_SYS_DUP3,
        331 => LINUX_SYS_PIPE2,
        340 => LINUX_SYS_PRLIMIT64,
        353 => LINUX_SYS_RENAMEAT2,
        355 => LINUX_SYS_GETRANDOM,
        359 => LINUX_SYS_SOCKET,
        360 => LINUX_SYS_SOCKETPAIR,
        361 => LINUX_SYS_BIND,
        362 => LINUX_SYS_CONNECT,
        363 => LINUX_SYS_LISTEN,
        364 if d == 0 => LINUX_SYS_ACCEPT,
        365 if b == 1 && matches!(c, 4 | 7 | 8 | 16) => LINUX_SYS_GETSOCKOPT,
        366 if b == 1 && c == 16 => LINUX_SYS_SETSOCKOPT,
        365 | 366 => return linux_err(92), // ENOPROTOOPT
        367 => LINUX_SYS_GETSOCKNAME,
        368 => LINUX_SYS_GETPEERNAME,
        369 => LINUX_SYS_SENDTO,
        371 => LINUX_SYS_RECVFROM,
        373 => LINUX_SYS_SHUTDOWN,
        383 => LINUX_SYS_STATX,
        393 => LINUX_SYS_SEMGET,
        // Only IPC_RMID, GETVAL and SETVAL are scalar. IPC_STAT requires
        // compat structures for both legacy IPC and IPC_64 commands.
        394 if matches!(c & !0x100, 0 | 12 | 16) => return linux_semctl(a, b, c & !0x100, d),
        395 => LINUX_SYS_SHMGET,
        396 if b & !0x100 == 0 => return linux_shmctl(a, 0, 0),
        397 => LINUX_SYS_SHMAT,
        398 => LINUX_SYS_SHMDT,
        403 => LINUX_SYS_CLOCK_GETTIME,
        406 => LINUX_SYS_CLOCK_GETRES,
        420 => return linux_semop(a, b, c, d),
        422 => LINUX_SYS_FUTEX,
        439 => LINUX_SYS_FACCESSAT2,
        n => {
            crate::serial_verbose_println!("lxe i386: unsupported syscall {}", n);
            return linux_err(ENOSYS);
        }
    };
    let mut regs = SyscallRegs {
        rax: nr,
        rdi: a,
        rsi: b,
        rdx: c,
        r10: d,
        r8: e,
        r9: f,
        rip: frame.rip,
        rsp: frame.rsp,
        cs: frame.cs,
        ss: frame.ss,
        rflags: frame.rflags,
        r15: 0,
        r14: 0,
        r13: 0,
        r12: 0,
        r11: 0,
        rbp: 0,
        rcx: 0,
        rbx: 0,
    };
    dispatch(&mut regs)
}

fn set_thread_area(ptr: u64) -> u64 {
    use crate::arch::{
        hal,
        x86::{gdt, power, smp},
    };
    if !handlers::helpers::is_user_range_writable(ptr, 16) {
        return linux_err(EFAULT);
    }
    let [index, base, limit, flags] = unsafe { (ptr as *const [u32; 4]).read_unaligned() };
    if (index != u32::MAX && index != gdt::TLS_INDEX) || limit != 0xfffff || flags & 0x3f != 0x11 {
        return linux_err(EINVAL);
    }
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
        3 if matches!(third & !0x100, 0 | 12 | 16) => {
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
