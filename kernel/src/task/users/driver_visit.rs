//! The account of the session in which drivers from outside are tried.
//!
//! It exists only in the kernel, like `windows_setup`: no password, no home
//! folder, no right of an administrator. Only `drivers::module::visit` gives it
//! to a process, and that process starts no others.
use super::{GROUPS, USERS};
use crate::{
    syscall::*,
    task::{capabilities::*, scheduler::current_process_identity},
};
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};

pub const UID: u16 = 902;
pub const GID: u16 = UID;
pub const NAME: &str = "driver-visit";

pub(super) fn reserved(name: &str, uid: u16, gid: u16) -> bool {
    uid == UID || gid == GID || name.eq_ignore_ascii_case(NAME)
}

/// Somebody has the number or the name since before there were visits.
static TAKEN: AtomicBool = AtomicBool::new(false);
/// A program with this account was started. Never in versions without visits.
static BEGUN: AtomicBool = AtomicBool::new(false);

/// If not, that other account stays as it is, and there are no visits.
pub fn available() -> bool {
    !TAKEN.load(Relaxed)
}

/// Called once with the loaded accounts. Later nobody can take the number.
pub(super) fn find_other_owner() {
    let taken = USERS.lock().iter().any(|u| u.used && reserved(u.username_str(), u.uid, u.gid))
        || GROUPS.lock().iter().any(|g| g.used && g.gid == GID);
    TAKEN.store(taken, Relaxed);
}

#[cfg_attr(not(feature = "driver-visit"), allow(dead_code))]
pub fn begins() {
    BEGUN.store(true, Relaxed);
}

/// Whether the current process belongs to the account.
pub fn is_current() -> bool {
    BEGUN.load(Relaxed) && current_process_identity().0 == UID
}

/// What its program may do. It has no other programs and no devices, and
/// restarts the computer only through its visit.
pub fn capabilities(declared: CapSet) -> CapSet {
    // Reading the devices and the messages of the kernel needs CAP_SYSTEM.
    declared & !(CAP_PROCESS | CAP_OF_THE_SYSTEM) | declared & CAP_SYSTEM
}

/// The only system calls of its program: showing its window, reading files and
/// the state of the computer, and the network. Everything else is refused,
/// also what is added later.
pub fn may_call(call: u32) -> bool {
    match call {
        SYS_EXIT | SYS_GETPID | SYS_GETPPID | SYS_YIELD | SYS_SLEEP | SYS_SLEEP_US | SYS_GETARGS | SYS_GETENV
        | SYS_WORD | SYS_SIGRETURN | SYS_SIGACTION | SYS_SIGPROCMASK | SYS_GET_CAPABILITIES | SYS_TASK_LIMIT
        // Memory
        | SYS_SBRK | SYS_MMAP | SYS_MUNMAP | SYS_MMAP64 | SYS_MUNMAP64 | SYS_MMAP_PAGEABLE
        | SYS_SHM_CREATE | SYS_SHM_SIZE | SYS_SHM_MAP | SYS_SHM_MAP_TRANSFER | SYS_SHM_UNMAP | SYS_SHM_DESTROY
        // Time and chance
        | SYS_TIME | SYS_UPTIME | SYS_UPTIME_MS | SYS_TICK_HZ | SYS_RANDOM | SYS_RANDOM_STRONG
        // Files, which it only reads
        | SYS_OPEN | SYS_READ | SYS_WRITE | SYS_CLOSE | SYS_READDIR | SYS_READDIR_LONG | SYS_STAT | SYS_LSTAT
        | SYS_FSTAT | SYS_FILE_SIZE | SYS_LSEEK | SYS_LSEEK64 | SYS_READLINK | SYS_GETCWD | SYS_ISATTY
        | SYS_PIPE_BYTES_AVAILABLE | SYS_EVT_CHAN_WAIT
        // Who it is, and the names that must not be sent
        | SYS_GETUID | SYS_GETGID | SYS_GETUSERNAME | SYS_LISTUSERS | SYS_GET_HOSTNAME
        // The screen, as every window needs it. Only the desktop changes the session.
        | SYS_SCREEN_SIZE | SYS_GPU_INFO | SYS_GPU_HAS_ACCEL | SYS_KBD_GET_LAYOUT | SYS_WINDOW_NEWS
        | SYS_DESKTOP_SESSION
        // Power, devices, messages of the kernel and the visit itself
        | SYS_POWER | SYS_SYSINFO | SYS_DMESG | SYS_DRIVER_VISIT => true,
        _ => {
            let needs = required_cap(call);
            needs != 0 && needs & !(CAP_NETWORK | CAP_PIPE | CAP_EVENT | CAP_DLL | CAP_THREAD) == 0
        }
    }
}
