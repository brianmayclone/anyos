//! Raw syscall primitives — private to the crate.
//!
//! This module contains the inline-assembly SYSCALL wrappers and
//! the syscall number constants.  Higher-level modules (process, fs,
//! net, …) build on these.
//!
//! SYSCALL convention (matches kernel/asm/syscall_fast.asm):
//!   RAX = syscall number
//!   RBX = arg1, R10 = arg2, RDX = arg3, RSI = arg4, RDI = arg5
//!   Return value in RAX
//!   Clobbers: RCX (← user RIP), R11 (← user RFLAGS)
//!
//! NOTE: LLVM reserves RBX on x86_64 (callee-saved base register).
//! We work around this by manually saving/restoring RBX inside the asm block.

use core::arch::asm;

// =========================================================================
// Syscall numbers (must match kernel/src/syscall/mod.rs and include/sys/syscall.h)
// =========================================================================

// Process management
pub(crate) const SYS_EXIT: u32 = 1;
pub(crate) const SYS_WRITE: u32 = 2;
pub(crate) const SYS_READ: u32 = 3;
pub(crate) const SYS_OPEN: u32 = 4;
pub(crate) const SYS_CLOSE: u32 = 5;
pub(crate) const SYS_GETPID: u32 = 6;
pub(crate) const SYS_YIELD: u32 = 7;
pub(crate) const SYS_SLEEP: u32 = 8;
pub(crate) const SYS_SLEEP_US: u32 = 36;
pub(crate) const SYS_SBRK: u32 = 9;
pub(crate) const SYS_FORK: u32 = 10;
pub(crate) const SYS_EXEC: u32 = 11;
pub(crate) const SYS_WAITPID: u32 = 12;
pub(crate) const SYS_MMAP: u32 = 14;
pub(crate) const SYS_MUNMAP: u32 = 15;
pub(crate) const SYS_MMAP64: u32 = 631;
pub(crate) const SYS_MUNMAP64: u32 = 632;
pub(crate) const SYS_SWAPON: u32 = 633;
pub(crate) const SYS_SWAPOFF: u32 = 634;
pub(crate) const SYS_MMAP_PAGEABLE: u32 = 635;
#[cfg(target_arch = "x86_64")]
pub(crate) const SYS_PROTECT_CODE: u32 = 636;
pub(crate) const SYS_LXE_SPAWN: u32 = 710;
pub(crate) const SYS_PRINT_RPC: u32 = 718;
pub(crate) const SYS_CAMERA: u32 = 719;
pub(crate) const SYS_SCREEN_RECORD: u32 = 733;
pub(crate) const SYS_PIPE2: u32 = 240;
pub(crate) const SYS_DUP2: u32 = 242;
pub(crate) const SYS_LXE_UNIX: u32 = 712;
pub(crate) const SYS_WXE_SPAWN: u32 = 711;
pub(crate) const SYS_WXE_ADOPT: u32 = 731;
pub(crate) const SYS_WXE_REGISTRY: u32 = 734;
pub(crate) const SYS_MXE_SPAWN: u32 = 727;
pub(crate) const SYS_KILL: u32 = 13;
pub(crate) const SYS_SPAWN: u32 = 27;
pub(crate) const SYS_SPAWN_STREAMS: u32 = 315;
pub(crate) const SYS_SPAWN_REDIRECTED: u32 = 728;
pub(crate) const SYS_SPAWN_FILES: u32 = 735;
pub(crate) const SYS_LOCAL_ONLY: u32 = 738;
pub(crate) const SYS_DRAW_ONLY: u32 = 750;
pub(crate) const SYS_TCP_LISTEN_LOCAL: u32 = 739;
pub(crate) const SYS_DETACH: u32 = 314;
pub(crate) const SYS_GETARGS: u32 = 28;
pub(crate) const SYS_TRY_WAITPID: u32 = 29;

// Filesystem
pub(crate) const SYS_READDIR: u32 = 23;
pub(crate) const SYS_STAT: u32 = 24;
pub(crate) const SYS_READDIR_LONG: u32 = 89;
pub(crate) const SYS_MKDIR: u32 = 90;
pub(crate) const SYS_UNLINK: u32 = 91;
pub(crate) const SYS_TRUNCATE: u32 = 92;
pub(crate) const SYS_MOUNT: u32 = 93;
pub(crate) const SYS_UMOUNT: u32 = 94;
pub(crate) const SYS_LIST_MOUNTS: u32 = 95;
pub(crate) const SYS_STATFS: u32 = 109;
pub(crate) const SYS_SYMLINK: u32 = 96;
pub(crate) const SYS_READLINK: u32 = 97;
pub(crate) const SYS_LSTAT: u32 = 98;
pub(crate) const SYS_RENAME: u32 = 99;
pub(crate) const SYS_RENAME_NEW: u32 = 747;
pub(crate) const SYS_FILE_VERSIONS: u32 = 752;

// System information
pub(crate) const SYS_TIME: u32 = 30;
pub(crate) const SYS_UPTIME: u32 = 31;
pub(crate) const SYS_SYSINFO: u32 = 32;
pub(crate) const SYS_DMESG: u32 = 33;
pub(crate) const SYS_TICK_HZ: u32 = 34;
pub(crate) const SYS_UPTIME_MS: u32 = 35;
pub(crate) const SYS_SET_TIME: u32 = 37;

// Networking
pub(crate) const SYS_NET_CONFIG: u32 = 40;
pub(crate) const SYS_NET_PING: u32 = 41;
pub(crate) const SYS_NET_DHCP: u32 = 42;
pub(crate) const SYS_NET_DNS: u32 = 43;
pub(crate) const SYS_SMB_DFS: u32 = 721;
pub(crate) const SYS_SMB_MOUNT_PRIVATE: u32 = 723;
pub(crate) const SYS_NET_ARP: u32 = 44;

// Pipes (named IPC)
pub(crate) const SYS_PIPE_CREATE: u32 = 45;
pub(crate) const SYS_PIPE_READ: u32 = 46;
pub(crate) const SYS_PIPE_WAIT_READABLE: u32 = 332;
pub(crate) const SYS_PIPE_CLOSE: u32 = 47;
pub(crate) const SYS_PIPE_WRITE: u32 = 48;
pub(crate) const SYS_PIPE_OPEN: u32 = 49;

// Window manager
pub(crate) const SYS_WIN_CREATE: u32 = 50;
pub(crate) const SYS_WIN_DESTROY: u32 = 51;
pub(crate) const SYS_WIN_SET_TITLE: u32 = 52;
pub(crate) const SYS_WIN_GET_EVENT: u32 = 53;
pub(crate) const SYS_WIN_FILL_RECT: u32 = 54;
pub(crate) const SYS_WIN_DRAW_TEXT: u32 = 55;
pub(crate) const SYS_WIN_PRESENT: u32 = 56;
pub(crate) const SYS_WIN_GET_SIZE: u32 = 57;
pub(crate) const SYS_WIN_DRAW_TEXT_MONO: u32 = 58;
pub(crate) const SYS_WIN_BLIT: u32 = 59;
pub(crate) const SYS_WIN_LIST: u32 = 70;
pub(crate) const SYS_WIN_FOCUS: u32 = 71;
pub(crate) const SYS_SCREEN_SIZE: u32 = 72;

// DLL
pub(crate) const SYS_DLL_LOAD: u32 = 80;
pub(crate) const SYS_SET_DLL_U32: u32 = 190;

// Audio
pub(crate) const SYS_AUDIO_WRITE: u32 = 120;
pub(crate) const SYS_AUDIO_CTL: u32 = 121;

// Display / GPU
pub(crate) const SYS_SET_RESOLUTION: u32 = 110;
pub(crate) const SYS_LIST_RESOLUTIONS: u32 = 111;
pub(crate) const SYS_GPU_INFO: u32 = 112;

// Filesystem (POSIX-like)
pub(crate) const SYS_GETCWD: u32 = 25;
pub(crate) const SYS_CHDIR: u32 = 26;
pub(crate) const SYS_LSEEK64: u32 = 236;
pub(crate) const SYS_LSEEK: u32 = 105;
pub(crate) const SYS_FSTAT: u32 = 106;
pub(crate) const SYS_FTRUNCATE: u32 = 107;
pub(crate) const SYS_ISATTY: u32 = 108;

// TCP networking
pub(crate) const SYS_TCP_CONNECT: u32 = 100;
pub(crate) const SYS_TCP_SEND: u32 = 101;
pub(crate) const SYS_TCP_RECV: u32 = 102;
pub(crate) const SYS_TCP_CLOSE: u32 = 103;
pub(crate) const SYS_TCP_STATUS: u32 = 104;
pub(crate) const SYS_TCP_LISTEN: u32 = 132;
pub(crate) const SYS_TCP_ACCEPT: u32 = 133;
pub(crate) const SYS_TCP_LIST: u32 = 134;
pub(crate) const SYS_TCP_LIST_EXT: u32 = 751;
pub(crate) const SYS_TCP_ACCEPT_NOWAIT: u32 = 136;
pub(crate) const SYS_TCP_RECV_AVAILABLE: u32 = 130;

// Display / GPU / wallpaper
pub(crate) const SYS_GPU_HAS_ACCEL: u32 = 135;
pub(crate) const SYS_GPU_3D_QUERY: u32 = 513;
pub(crate) const SYS_SET_WALLPAPER: u32 = 136;
pub(crate) const SYS_BOOT_READY: u32 = 137;
pub(crate) const SYS_GPU_HAS_HW_CURSOR: u32 = 138;

// Shared memory
pub(crate) const SYS_SHM_CREATE: u32 = 140;
pub(crate) const SYS_SHM_SIZE: u32 = 237;
pub(crate) const SYS_SHM_MAP_TRANSFER: u32 = 238;
pub(crate) const SYS_SHM_MAP: u32 = 141;
pub(crate) const SYS_SHM_UNMAP: u32 = 142;
pub(crate) const SYS_SHM_DESTROY: u32 = 143;

// Compositor-privileged
pub(crate) const SYS_MAP_FRAMEBUFFER: u32 = 144;
pub(crate) const SYS_GPU_COMMAND: u32 = 145;
pub(crate) const SYS_INPUT_POLL: u32 = 146;
pub(crate) const SYS_REGISTER_COMPOSITOR: u32 = 147;
pub(crate) const SYS_CURSOR_TAKEOVER: u32 = 148;

// Multi-monitor display syscalls (kernel-side numbers in
// kernel/src/syscall/defs.rs).
pub(crate) const SYS_DISPLAY_LIST: u32 = 700;
pub(crate) const SYS_DISPLAY_SET_LAYOUT: u32 = 701;
pub(crate) const SYS_DISPLAY_MAP_FB: u32 = 702;
pub(crate) const SYS_DISPLAY_FLUSH: u32 = 703;
pub(crate) const SYS_DISPLAY_POLL_EVENT: u32 = 704;
pub(crate) const SYS_REGISTER_DISPLAY_OWNER: u32 = 705;
pub(crate) const SYS_DISPLAY_GET_ROTATION: u32 = 706;
pub(crate) const SYS_DISPLAY_MODES: u32 = 707;
pub(crate) const SYS_DESKTOP_SESSION: u32 = 708;
pub(crate) const SYS_AUTHORIZE: u32 = 709;
pub(crate) const SYS_RUN_AS_ADMIN: u32 = 748;

// Screen capture
pub(crate) const SYS_CAPTURE_SCREEN: u32 = 161;

// Threading
pub(crate) const SYS_THREAD_CREATE: u32 = 170;
pub(crate) const SYS_SET_PRIORITY: u32 = 171;
pub(crate) const SYS_SET_CRITICAL: u32 = 172;

// Device / Pipe listing
pub(crate) const SYS_DEVLIST: u32 = 16;
pub(crate) const SYS_DEVIOCTL: u32 = 21;
pub(crate) const SYS_PIPE_LIST: u32 = 180;

// Environment variables
pub(crate) const SYS_SETENV: u32 = 182;
pub(crate) const SYS_GETENV: u32 = 183;
pub(crate) const SYS_LISTENV: u32 = 184;

// UDP networking
pub(crate) const SYS_UDP_BIND: u32 = 150;
pub(crate) const SYS_UDP_UNBIND: u32 = 151;
pub(crate) const SYS_UDP_SENDTO: u32 = 152;
pub(crate) const SYS_UDP_RECVFROM: u32 = 153;
pub(crate) const SYS_UDP_SET_OPT: u32 = 154;
pub(crate) const SYS_UDP_LIST: u32 = 155;
pub(crate) const SYS_NET_STATS: u32 = 156;
pub(crate) const SYS_WIFI: u32 = 158;
pub(crate) const SYS_NET_PING6: u32 = 159;
pub(crate) const SYS_NET_DNS6: u32 = 160;
pub(crate) const SYS_UDP_SENDTO_V6: u32 = 162;
pub(crate) const SYS_TCP_CONNECT_V6: u32 = 163;
pub(crate) const SYS_UDP_RECVFROM_V6: u32 = 164;
pub(crate) const SYS_TCP_ACCEPT_V6: u32 = 165;

// Keyboard layout
pub(crate) const SYS_KBD_GET_LAYOUT: u32 = 200;
pub(crate) const SYS_KBD_SET_LAYOUT: u32 = 201;
pub(crate) const SYS_KBD_LIST_LAYOUTS: u32 = 202;

// Random number generation
pub(crate) const SYS_RANDOM: u32 = 210;
pub(crate) const SYS_RANDOM_STRONG: u32 = 211;

// Capabilities query
pub(crate) const SYS_TASK_LIMIT: u32 = 713;
pub(crate) const SYS_GET_CAPABILITIES: u32 = 220;

// User/group management
pub(crate) const SYS_GETUID: u32 = 221;
pub(crate) const SYS_GETGID: u32 = 222;
pub(crate) const SYS_AUTHENTICATE: u32 = 223;
pub(crate) const SYS_CHMOD: u32 = 224;
pub(crate) const SYS_SET_FILE_TIME: u32 = 729;
pub(crate) const SYS_FILE_SIZE: u32 = 730;
pub(crate) const SYS_WINDOW_NEWS: u32 = 732;
pub(crate) const SYS_CHOWN: u32 = 225;
pub(crate) const SYS_ADDUSER: u32 = 226;
pub(crate) const SYS_DELUSER: u32 = 227;
pub(crate) const SYS_LISTUSERS: u32 = 228;
pub(crate) const SYS_ADDGROUP: u32 = 229;
pub(crate) const SYS_DELGROUP: u32 = 230;
pub(crate) const SYS_LISTGROUPS: u32 = 231;
pub(crate) const SYS_GETUSERNAME: u32 = 232;
pub(crate) const SYS_DIRECTORY_PROFILE: u32 = 722;
pub(crate) const SYS_CONFIGURE_DIRECTORY: u32 = 724;
pub(crate) const SYS_FIRST_ACCOUNT: u32 = 749;
pub(crate) const SYS_CPU_AFFINITY: u32 = 725;
pub(crate) const SYS_POWER: u32 = 726;
pub(crate) const SYS_DRIVER_VISIT: u32 = 736;
pub(crate) const SYS_GETHOMEDIR: u32 = 235;
pub(crate) const SYS_SET_IDENTITY: u32 = 233;
pub(crate) const SYS_CHPASSWD: u32 = 234;

// VRAM direct surface / GPU DMA
pub(crate) const SYS_GPU_VRAM_SIZE: u32 = 256;
pub(crate) const SYS_VRAM_MAP: u32 = 257;
pub(crate) const SYS_GPU_REGISTER_BACKBUFFER: u32 = 258;
pub(crate) const SYS_GRANT_FRAMEBUFFER: u32 = 259;
pub(crate) const SYS_REVOKE_FRAMEBUFFER: u32 = 261;

// App permissions
pub(crate) const SYS_PERM_CHECK: u32 = 250;
pub(crate) const SYS_PERM_STORE: u32 = 251;
pub(crate) const SYS_PERM_LIST: u32 = 252;
pub(crate) const SYS_PERM_DELETE: u32 = 253;
pub(crate) const SYS_PERM_PENDING_INFO: u32 = 254;
pub(crate) const SYS_REGISTER_SESSIONHOST: u32 = 255;

// Crash info
pub(crate) const SYS_GET_CRASH_INFO: u32 = 260;

// Disk / Partition management
pub(crate) const SYS_DISK_LIST: u32 = 270;
pub(crate) const SYS_DISK_PARTITIONS: u32 = 271;
pub(crate) const SYS_DISK_READ: u32 = 272;
pub(crate) const SYS_DISK_WRITE: u32 = 273;
pub(crate) const SYS_PARTITION_CREATE: u32 = 274;
pub(crate) const SYS_PARTITION_DELETE: u32 = 275;
pub(crate) const SYS_PARTITION_RESCAN: u32 = 276;
pub(crate) const SYS_DISK_EJECT: u32 = 277;

// Hostname
pub(crate) const SYS_GET_HOSTNAME: u32 = 280;
pub(crate) const SYS_SET_HOSTNAME: u32 = 281;

// Power management
pub(crate) const SYS_SHUTDOWN: u32 = 282;
pub(crate) const SYS_SYNC: u32 = 284;
pub(crate) const SYS_FSYNC: u32 = 285;

// Kernel debug settings
pub(crate) const SYS_SET_SERIAL_VERBOSE: u32 = 283;

// Text-mode console I/O (nogui mode)
pub(crate) const SYS_CON_WRITE: u32 = 290;
pub(crate) const SYS_CON_READ: u32 = 291;
pub(crate) const SYS_CON_POLL_KEY: u32 = 292;
pub(crate) const SYS_CON_GET_SIZE: u32 = 293;
/// Set console mode flags (bit 0 = hide cursor, bit 1 = disable auto-scroll).
pub(crate) const SYS_CON_SET_MODE: u32 = 294;
/// Resize console: arg = (cols<<16)|rows. Returns new packed size.
pub(crate) const SYS_CON_RESIZE: u32 = 295;
pub(crate) const SYS_PTY_SET_WINSIZE: u32 = 296;
pub(crate) const SYS_PTY_TAKES_INTERRUPT: u32 = 297;
pub(crate) const SYS_PTY_HANG_UP: u32 = 737;
pub(crate) const SYS_PTY_KEYS: u32 = 298;

// Debug / trace (anyTrace)
pub(crate) const SYS_DEBUG_ATTACH: u32 = 300;
pub(crate) const SYS_DEBUG_DETACH: u32 = 301;
pub(crate) const SYS_DEBUG_SUSPEND: u32 = 302;
pub(crate) const SYS_DEBUG_RESUME: u32 = 303;
pub(crate) const SYS_DEBUG_GET_REGS: u32 = 304;
pub(crate) const SYS_DEBUG_SET_REGS: u32 = 305;
pub(crate) const SYS_DEBUG_READ_MEM: u32 = 306;
pub(crate) const SYS_DEBUG_WRITE_MEM: u32 = 307;
pub(crate) const SYS_DEBUG_SET_BREAKPOINT: u32 = 308;
pub(crate) const SYS_DEBUG_CLR_BREAKPOINT: u32 = 309;
pub(crate) const SYS_DEBUG_SINGLE_STEP: u32 = 310;
pub(crate) const SYS_DEBUG_GET_MEM_MAP: u32 = 311;
pub(crate) const SYS_DEBUG_WAIT_EVENT: u32 = 312;
pub(crate) const SYS_THREAD_INFO_EX: u32 = 313;
pub(crate) const SYS_DEBUG_THREADS: u32 = 316;
pub(crate) const SYS_DEBUG_GET_FPU: u32 = 317;
pub(crate) const SYS_DEBUG_AWAIT: u32 = 318;
pub(crate) const SYS_DEBUG_SET_FPU: u32 = 319;
pub(crate) const SYS_DEBUG_RECORD: u32 = 333;
pub(crate) const SYS_DEBUG_WATCH: u32 = 334;

// Anonymous-pipe / fcntl
pub(crate) const SYS_PIPE_BYTES_AVAILABLE: u32 = 157;
pub(crate) const SYS_FCNTL_SC: u32 = 243;

// Platform / thermal / ACPI / I²C  (320–326)
pub(crate) const SYS_THERMAL_READ: u32 = 320;
pub(crate) const SYS_THERMAL_CPU: u32 = 321;
pub(crate) const SYS_ACPI_SLEEP: u32 = 322;
pub(crate) const SYS_ACPI_PERF: u32 = 323;
pub(crate) const SYS_I2C_READ: u32 = 324;
pub(crate) const SYS_I2C_WRITE: u32 = 325;
pub(crate) const SYS_I2C_DETECT: u32 = 326;

// Monitor detection
pub(crate) const SYS_MONITOR_COUNT: u32 = 327;
pub(crate) const SYS_MONITOR_INFO: u32 = 328;
pub(crate) const SYS_MONITOR_EDID: u32 = 329;
pub(crate) const SYS_MONITOR_MODES: u32 = 330;
pub(crate) const SYS_PIPE_SET_EOF: u32 = 331;

// Event bus
pub(crate) const SYS_EVT_SYS_SUBSCRIBE: u32 = 60;
pub(crate) const SYS_EVT_SYS_POLL: u32 = 61;
pub(crate) const SYS_EVT_SYS_UNSUBSCRIBE: u32 = 62;
pub(crate) const SYS_EVT_CHAN_CREATE: u32 = 63;
pub(crate) const SYS_EVT_CHAN_SUBSCRIBE: u32 = 64;
pub(crate) const SYS_EVT_CHAN_EMIT: u32 = 65;
pub(crate) const SYS_EVT_CHAN_POLL: u32 = 66;
pub(crate) const SYS_EVT_CHAN_UNSUBSCRIBE: u32 = 67;
pub(crate) const SYS_EVT_CHAN_DESTROY: u32 = 68;
pub(crate) const SYS_EVT_CHAN_EMIT_TO: u32 = 69;
pub(crate) const SYS_EVT_CHAN_WAIT: u32 = 70;

// =========================================================================
// Raw syscall helpers (x86-64 SYSCALL instruction)
//
// SYSCALL convention:
//   RAX = syscall number
//   RBX = arg1, R10 = arg2 (not RCX — SYSCALL clobbers RCX/R11),
//   RDX = arg3, RSI = arg4, RDI = arg5
//   Return value in RAX
//   Clobbers: RCX (← user RIP), R11 (← user RFLAGS)
//
// RBX is reserved by LLVM on x86_64, so we manually push/pop it
// inside the asm block and use a temp register to load arg1 into RBX.
//
// ARM64 (AArch64) convention (SVC #0):
//   X8 = syscall number
//   X0 = arg1, X1 = arg2, X2 = arg3, X3 = arg4, X4 = arg5
//   Return value in X0
// =========================================================================

// --------------- x86_64 ---------------

#[cfg(target_arch = "x86_64")]
#[inline(always)]
pub(crate) fn syscall0(num: u32) -> u32 {
    let ret: u64;
    unsafe {
        asm!("syscall",
            inlateout("rax") num as u64 => ret,
            out("rcx") _,
            out("r11") _,
        );
    }
    ret as u32
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
pub(crate) fn syscall1(num: u32, a1: u64) -> u32 {
    syscall1_u64(num, a1) as u32
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
pub(crate) fn syscall1_u64(num: u32, a1: u64) -> u64 {
    let ret: u64;
    unsafe {
        asm!(
            "push rbx",
            "mov rbx, {a1}",
            "syscall",
            "pop rbx",
            a1 = in(reg) a1,
            inlateout("rax") num as u64 => ret,
            out("rcx") _,
            out("r11") _,
        );
    }
    ret
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
pub(crate) fn syscall2(num: u32, a1: u64, a2: u64) -> u32 {
    syscall2_u64(num, a1, a2) as u32
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
pub(crate) fn syscall2_u64(num: u32, a1: u64, a2: u64) -> u64 {
    let ret: u64;
    unsafe {
        asm!(
            "push rbx",
            "mov rbx, {a1}",
            "syscall",
            "pop rbx",
            a1 = in(reg) a1,
            inlateout("rax") num as u64 => ret,
            in("r10") a2,
            out("rcx") _,
            out("r11") _,
        );
    }
    ret
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
pub(crate) fn syscall3(num: u32, a1: u64, a2: u64, a3: u64) -> u32 {
    let ret: u64;
    unsafe {
        asm!(
            "push rbx",
            "mov rbx, {a1}",
            "syscall",
            "pop rbx",
            a1 = in(reg) a1,
            inlateout("rax") num as u64 => ret,
            in("r10") a2, in("rdx") a3,
            out("rcx") _,
            out("r11") _,
        );
    }
    ret as u32
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
pub(crate) fn syscall4(num: u32, a1: u64, a2: u64, a3: u64, a4: u64) -> u32 {
    let ret: u64;
    unsafe {
        asm!(
            "push rbx",
            "mov rbx, {a1}",
            "syscall",
            "pop rbx",
            a1 = in(reg) a1,
            inlateout("rax") num as u64 => ret,
            in("r10") a2, in("rdx") a3,
            in("rsi") a4,
            out("rcx") _,
            out("r11") _,
        );
    }
    ret as u32
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
pub(crate) fn syscall5(num: u32, a1: u64, a2: u64, a3: u64, a4: u64, a5: u64) -> u32 {
    let ret: u64;
    unsafe {
        asm!(
            "push rbx",
            "mov rbx, {a1}",
            "syscall",
            "pop rbx",
            a1 = in(reg) a1,
            inlateout("rax") num as u64 => ret,
            in("r10") a2, in("rdx") a3,
            in("rsi") a4, in("rdi") a5,
            out("rcx") _,
            out("r11") _,
        );
    }
    ret as u32
}

// --------------- AArch64 ---------------

#[cfg(target_arch = "aarch64")]
#[inline(never)]
pub(crate) fn syscall0(num: u32) -> u32 {
    let ret: u64;
    unsafe {
        asm!("svc #0",
            inlateout("x0") 0u64 => ret,
            in("x8") num as u64,
            clobber_abi("C"),
            options(nostack),
        );
    }
    ret as u32
}

#[cfg(target_arch = "aarch64")]
#[inline(never)]
pub(crate) fn syscall1(num: u32, a1: u64) -> u32 {
    syscall1_u64(num, a1) as u32
}

#[cfg(target_arch = "aarch64")]
#[inline(never)]
pub(crate) fn syscall1_u64(num: u32, a1: u64) -> u64 {
    let ret: u64;
    unsafe {
        asm!("svc #0",
            inlateout("x0") a1 => ret,
            in("x8") num as u64,
            clobber_abi("C"),
            options(nostack),
        );
    }
    ret
}

#[cfg(target_arch = "aarch64")]
#[inline(never)]
pub(crate) fn syscall2(num: u32, a1: u64, a2: u64) -> u32 {
    syscall2_u64(num, a1, a2) as u32
}

#[cfg(target_arch = "aarch64")]
#[inline(never)]
pub(crate) fn syscall2_u64(num: u32, a1: u64, a2: u64) -> u64 {
    let ret: u64;
    unsafe {
        asm!("svc #0",
            inlateout("x0") a1 => ret,
            in("x1") a2,
            in("x8") num as u64,
            clobber_abi("C"),
            options(nostack),
        );
    }
    ret
}

#[cfg(target_arch = "aarch64")]
#[inline(never)]
pub(crate) fn syscall3(num: u32, a1: u64, a2: u64, a3: u64) -> u32 {
    let ret: u64;
    unsafe {
        asm!("svc #0",
            inlateout("x0") a1 => ret,
            in("x1") a2,
            in("x2") a3,
            in("x8") num as u64,
            clobber_abi("C"),
            options(nostack),
        );
    }
    ret as u32
}

#[cfg(target_arch = "aarch64")]
#[inline(never)]
pub(crate) fn syscall4(num: u32, a1: u64, a2: u64, a3: u64, a4: u64) -> u32 {
    let ret: u64;
    unsafe {
        asm!("svc #0",
            inlateout("x0") a1 => ret,
            in("x1") a2,
            in("x2") a3,
            in("x3") a4,
            in("x8") num as u64,
            clobber_abi("C"),
            options(nostack),
        );
    }
    ret as u32
}

#[cfg(target_arch = "aarch64")]
#[inline(never)]
pub(crate) fn syscall5(num: u32, a1: u64, a2: u64, a3: u64, a4: u64, a5: u64) -> u32 {
    let ret: u64;
    unsafe {
        asm!("svc #0",
            inlateout("x0") a1 => ret,
            in("x1") a2,
            in("x2") a3,
            in("x3") a4,
            in("x4") a5,
            in("x8") num as u64,
            clobber_abi("C"),
            options(nostack),
        );
    }
    ret as u32
}
