//! Linux AArch64 LP64 syscall numbers to the x86-64 numbers used by LXE.
//! Based on the Linux UAPI asm-generic/unistd.h (AArch64 selections) and
//! asm/unistd_64.h for x86-64, through rseq_slice_yield (471).
//!
//! Number translation only. Keep the guest number for tracing and seccomp.
//! A known number does not imply an implemented handler or compatible structs.
//! In particular, stat records, signal frames and register sets need ABI handling.
//!
//! * clone (220): AArch64 passes flags, stack, parent_tid, tls, child_tid.
//!   Swap the last two for x86-64 clone (56). Do not swap fields in clone3.
//! * openat (56): keep dirfd, path, flags, mode. Do not shift these into open.
//! * ppoll (73): keep the timespec pointer, signal mask and size, unlike poll.
//! * renameat (38) takes two dirfd/path pairs. renameat2 (276) adds flags.
//! * mmap (222) uses a byte offset, unlike the 32-bit mmap2 ABI.
//! * sync_file_range (84) takes flags last, not the sync_file_range2 order.

/// Return None for reserved, unassigned or unknown numbers. The caller must
/// not fall back to interpreting the original number as an x86-64 syscall.
pub(super) fn to_x86_64(nr: u64) -> Option<u64> {
    match nr {
        0..=243 => Some(LOW[nr as usize] as u64),
        // 244..259 are reserved for architecture-specific calls.
        260..=294 => Some(HIGH[(nr - 260) as usize] as u64),
        // 295..423 include the 32-bit time64 calls, absent from AArch64.
        424..=471 => Some(nr),
        _ => None,
    }
}

const LOW: [u16; 244] = [
    206, // 0: io_setup
    207, // 1: io_destroy
    209, // 2: io_submit
    210, // 3: io_cancel
    208, // 4: io_getevents
    188, // 5: setxattr
    189, // 6: lsetxattr
    190, // 7: fsetxattr
    191, // 8: getxattr
    192, // 9: lgetxattr
    193, // 10: fgetxattr
    194, // 11: listxattr
    195, // 12: llistxattr
    196, // 13: flistxattr
    197, // 14: removexattr
    198, // 15: lremovexattr
    199, // 16: fremovexattr
    79, // 17: getcwd
    212, // 18: lookup_dcookie
    290, // 19: eventfd2
    291, // 20: epoll_create1
    233, // 21: epoll_ctl
    281, // 22: epoll_pwait
    32, // 23: dup
    292, // 24: dup3
    72, // 25: fcntl
    294, // 26: inotify_init1
    254, // 27: inotify_add_watch
    255, // 28: inotify_rm_watch
    16, // 29: ioctl
    251, // 30: ioprio_set
    252, // 31: ioprio_get
    73, // 32: flock
    259, // 33: mknodat
    258, // 34: mkdirat
    263, // 35: unlinkat
    266, // 36: symlinkat
    265, // 37: linkat
    264, // 38: renameat
    166, // 39: umount2
    165, // 40: mount
    155, // 41: pivot_root
    180, // 42: nfsservctl
    137, // 43: statfs
    138, // 44: fstatfs
    76, // 45: truncate
    77, // 46: ftruncate
    285, // 47: fallocate
    269, // 48: faccessat
    80, // 49: chdir
    81, // 50: fchdir
    161, // 51: chroot
    91, // 52: fchmod
    268, // 53: fchmodat
    260, // 54: fchownat
    93, // 55: fchown
    257, // 56: openat
    3, // 57: close
    153, // 58: vhangup
    293, // 59: pipe2
    179, // 60: quotactl
    217, // 61: getdents64
    8, // 62: lseek
    0, // 63: read
    1, // 64: write
    19, // 65: readv
    20, // 66: writev
    17, // 67: pread64
    18, // 68: pwrite64
    295, // 69: preadv
    296, // 70: pwritev
    40, // 71: sendfile
    270, // 72: pselect6
    271, // 73: ppoll
    289, // 74: signalfd4
    278, // 75: vmsplice
    275, // 76: splice
    276, // 77: tee
    267, // 78: readlinkat
    262, // 79: newfstatat
    5, // 80: fstat
    162, // 81: sync
    74, // 82: fsync
    75, // 83: fdatasync
    277, // 84: sync_file_range
    283, // 85: timerfd_create
    286, // 86: timerfd_settime
    287, // 87: timerfd_gettime
    280, // 88: utimensat
    163, // 89: acct
    125, // 90: capget
    126, // 91: capset
    135, // 92: personality
    60, // 93: exit
    231, // 94: exit_group
    247, // 95: waitid
    218, // 96: set_tid_address
    272, // 97: unshare
    202, // 98: futex
    273, // 99: set_robust_list
    274, // 100: get_robust_list
    35, // 101: nanosleep
    36, // 102: getitimer
    38, // 103: setitimer
    246, // 104: kexec_load
    175, // 105: init_module
    176, // 106: delete_module
    222, // 107: timer_create
    224, // 108: timer_gettime
    225, // 109: timer_getoverrun
    223, // 110: timer_settime
    226, // 111: timer_delete
    227, // 112: clock_settime
    228, // 113: clock_gettime
    229, // 114: clock_getres
    230, // 115: clock_nanosleep
    103, // 116: syslog
    101, // 117: ptrace
    142, // 118: sched_setparam
    144, // 119: sched_setscheduler
    145, // 120: sched_getscheduler
    143, // 121: sched_getparam
    203, // 122: sched_setaffinity
    204, // 123: sched_getaffinity
    24, // 124: sched_yield
    146, // 125: sched_get_priority_max
    147, // 126: sched_get_priority_min
    148, // 127: sched_rr_get_interval
    219, // 128: restart_syscall
    62, // 129: kill
    200, // 130: tkill
    234, // 131: tgkill
    131, // 132: sigaltstack
    130, // 133: rt_sigsuspend
    13, // 134: rt_sigaction
    14, // 135: rt_sigprocmask
    127, // 136: rt_sigpending
    128, // 137: rt_sigtimedwait
    129, // 138: rt_sigqueueinfo
    15, // 139: rt_sigreturn
    141, // 140: setpriority
    140, // 141: getpriority
    169, // 142: reboot
    114, // 143: setregid
    106, // 144: setgid
    113, // 145: setreuid
    105, // 146: setuid
    117, // 147: setresuid
    118, // 148: getresuid
    119, // 149: setresgid
    120, // 150: getresgid
    122, // 151: setfsuid
    123, // 152: setfsgid
    100, // 153: times
    109, // 154: setpgid
    121, // 155: getpgid
    124, // 156: getsid
    112, // 157: setsid
    115, // 158: getgroups
    116, // 159: setgroups
    63, // 160: uname
    170, // 161: sethostname
    171, // 162: setdomainname
    97, // 163: getrlimit
    160, // 164: setrlimit
    98, // 165: getrusage
    95, // 166: umask
    157, // 167: prctl
    309, // 168: getcpu
    96, // 169: gettimeofday
    164, // 170: settimeofday
    159, // 171: adjtimex
    39, // 172: getpid
    110, // 173: getppid
    102, // 174: getuid
    107, // 175: geteuid
    104, // 176: getgid
    108, // 177: getegid
    186, // 178: gettid
    99, // 179: sysinfo
    240, // 180: mq_open
    241, // 181: mq_unlink
    242, // 182: mq_timedsend
    243, // 183: mq_timedreceive
    244, // 184: mq_notify
    245, // 185: mq_getsetattr
    68, // 186: msgget
    71, // 187: msgctl
    70, // 188: msgrcv
    69, // 189: msgsnd
    64, // 190: semget
    66, // 191: semctl
    220, // 192: semtimedop
    65, // 193: semop
    29, // 194: shmget
    31, // 195: shmctl
    30, // 196: shmat
    67, // 197: shmdt
    41, // 198: socket
    53, // 199: socketpair
    49, // 200: bind
    50, // 201: listen
    43, // 202: accept
    42, // 203: connect
    51, // 204: getsockname
    52, // 205: getpeername
    44, // 206: sendto
    45, // 207: recvfrom
    54, // 208: setsockopt
    55, // 209: getsockopt
    48, // 210: shutdown
    46, // 211: sendmsg
    47, // 212: recvmsg
    187, // 213: readahead
    12, // 214: brk
    11, // 215: munmap
    25, // 216: mremap
    248, // 217: add_key
    249, // 218: request_key
    250, // 219: keyctl
    56, // 220: clone
    59, // 221: execve
    9, // 222: mmap
    221, // 223: fadvise64
    167, // 224: swapon
    168, // 225: swapoff
    10, // 226: mprotect
    26, // 227: msync
    149, // 228: mlock
    150, // 229: munlock
    151, // 230: mlockall
    152, // 231: munlockall
    27, // 232: mincore
    28, // 233: madvise
    216, // 234: remap_file_pages
    237, // 235: mbind
    239, // 236: get_mempolicy
    238, // 237: set_mempolicy
    256, // 238: migrate_pages
    279, // 239: move_pages
    297, // 240: rt_tgsigqueueinfo
    298, // 241: perf_event_open
    288, // 242: accept4
    299, // 243: recvmmsg
];

const HIGH: [u16; 35] = [
    61, // 260: wait4
    302, // 261: prlimit64
    300, // 262: fanotify_init
    301, // 263: fanotify_mark
    303, // 264: name_to_handle_at
    304, // 265: open_by_handle_at
    305, // 266: clock_adjtime
    306, // 267: syncfs
    308, // 268: setns
    307, // 269: sendmmsg
    310, // 270: process_vm_readv
    311, // 271: process_vm_writev
    312, // 272: kcmp
    313, // 273: finit_module
    314, // 274: sched_setattr
    315, // 275: sched_getattr
    316, // 276: renameat2
    317, // 277: seccomp
    318, // 278: getrandom
    319, // 279: memfd_create
    321, // 280: bpf
    322, // 281: execveat
    323, // 282: userfaultfd
    324, // 283: membarrier
    325, // 284: mlock2
    326, // 285: copy_file_range
    327, // 286: preadv2
    328, // 287: pwritev2
    329, // 288: pkey_mprotect
    330, // 289: pkey_alloc
    331, // 290: pkey_free
    332, // 291: statx
    333, // 292: io_pgetevents
    334, // 293: rseq
    320, // 294: kexec_file_load
];

// x86-64 entries without an AArch64 number. Alternatives below describe
// what guest programs use, not aliases to substitute during dispatch.
// 2: open -> openat
// 4: stat -> newfstatat
// 6: lstat -> newfstatat with AT_SYMLINK_NOFOLLOW
// 7: poll -> ppoll
// 21: access -> faccessat
// 22: pipe -> pipe2
// 23: select -> pselect6
// 33: dup2 -> dup3 (different same-fd behavior)
// 34: pause -> rt_sigsuspend
// 37: alarm -> setitimer
// 57: fork -> clone
// 58: vfork -> clone with CLONE_VFORK and CLONE_VM
// 78: getdents -> getdents64
// 82: rename -> renameat or renameat2
// 83: mkdir -> mkdirat
// 84: rmdir -> unlinkat with AT_REMOVEDIR
// 85: creat -> openat with O_CREAT, O_WRONLY and O_TRUNC
// 86: link -> linkat
// 87: unlink -> unlinkat
// 88: symlink -> symlinkat
// 89: readlink -> readlinkat
// 90: chmod -> fchmodat
// 92: chown -> fchownat
// 94: lchown -> fchownat with AT_SYMLINK_NOFOLLOW
// 111: getpgrp -> getpgid(0)
// 132: utime -> utimensat
// 133: mknod -> mknodat
// 134: uselib
// 136: ustat
// 139: sysfs
// 154: modify_ldt
// 156: _sysctl
// 158: arch_prctl
// 172: iopl
// 173: ioperm
// 174: create_module
// 177: get_kernel_syms
// 178: query_module
// 181: getpmsg
// 182: putpmsg
// 183: afs_syscall
// 184: tuxcall
// 185: security
// 201: time -> clock_gettime
// 205: set_thread_area
// 211: get_thread_area
// 213: epoll_create -> epoll_create1
// 214: epoll_ctl_old
// 215: epoll_wait_old
// 232: epoll_wait -> epoll_pwait
// 235: utimes -> utimensat
// 236: vserver
// 253: inotify_init -> inotify_init1
// 261: futimesat -> utimensat
// 282: signalfd -> signalfd4
// 284: eventfd -> eventfd2
// 335: uretprobe
// 336: uprobe

#[cfg(test)]
mod tests {
    use super::to_x86_64;

    #[test]
    fn guest_numbers_are_not_host_numbers() {
        for (guest, internal) in [
            (0, 206), (38, 264), (56, 257), (63, 0), (73, 271), (79, 262),
            (220, 56), (243, 299), (260, 61), (276, 316), (294, 320),
            (424, 424), (435, 435), (471, 471),
        ] {
            assert_eq!(to_x86_64(guest), Some(internal));
        }
    }

    #[test]
    fn gaps_and_out_of_range_numbers_are_rejected() {
        for nr in (244..260).chain(295..424).chain([472, 1 << 32, u64::MAX]) {
            assert_eq!(to_x86_64(nr), None);
        }
    }
}
