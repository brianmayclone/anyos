//! The user that runs the Linux programs of root: who opened a connection, and
//! the change of their folder, which only lxed makes.

use super::*;

/// The user of the Linux program that opened this connection on this computer.
pub fn lxe_user(connection: u32, local: bool) -> Option<u16> {
    u16::try_from(syscall4(SYS_LXE_UNIX, 18, connection as u64, local as u64, 0) as u32).ok()
}

/// `lxe_give_home` while a program still uses the folder: EBUSY
pub const HOME_IN_USE: i32 = -16;

/// Give everything in the closed folder for Linux programs of root to the user
/// of these programs. Returns how many files stay because they also have a name
/// elsewhere, and how many folders there are. Only for lxed.
pub fn lxe_give_home() -> Result<(u32, u32), i32> {
    let mut folders = 0u32;
    let rc = syscall4(SYS_LXE_UNIX, 19, 0, &mut folders as *mut u32 as u64, 0) as i32;
    u32::try_from(rc).map(|left| (left, folders)).map_err(|_| rc)
}

/// Prepare a file in the folder for Linux programs of root for replacing
/// another one with `fs::rename`, so that a power failure in between is
/// harmless. Only for lxed.
pub fn lxe_before_rename(path: &str) -> bool {
    let mut bytes = alloc::vec::Vec::from(path.as_bytes());
    bytes.push(0);
    syscall4(SYS_LXE_UNIX, 20, 0, bytes.as_ptr() as u64, 0) as u32 == 0
}
