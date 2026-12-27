//! The session in which Remote Driver Assistance goes on after a restart
//! without a sign-in. See `docs/remote-driver-assistance.md`.
use crate::raw::{syscall3, SYS_DRIVER_VISIT};
use alloc::{vec, vec::Vec};

/// What the program can keep over restarts.
pub const MOST_DATA: usize = 4096;

fn call(op: u64, data: &[u8]) -> u32 {
    syscall3(SYS_DRIVER_VISIT, op, data.as_ptr() as u64, data.len() as u64)
}

/// Restarts that are left. None without a visit.
pub fn restarts() -> Option<u32> {
    call(0, &[]).checked_sub(1)
}

/// Needs `Action::DriverVisit` on this thread. The desktop signs out then.
pub fn begin(data: &[u8]) -> bool {
    call(1, data) == 1
}

/// Only in the session of the visit, like `keep` and `restart`.
pub fn data() -> Option<Vec<u8>> {
    let mut data = vec![0; MOST_DATA];
    let n = syscall3(SYS_DRIVER_VISIT, 2, data.as_mut_ptr() as u64, data.len() as u64) as usize;
    data.truncate(n);
    (n != 0 && n <= MOST_DATA).then_some(data)
}

pub fn keep(data: &[u8]) -> bool {
    call(3, data) == 1
}

/// The next start is an ordinary one.
pub fn end() {
    call(4, &[]);
}

/// Returns only if the visit has no restarts left.
pub fn restart() {
    call(5, &[]);
}

/// Only for the desktop before a sign-in: the TID of the program.
pub fn start_program() -> Option<u32> {
    Some(call(6, &[])).filter(|&tid| tid != 0 && tid != u32::MAX)
}
