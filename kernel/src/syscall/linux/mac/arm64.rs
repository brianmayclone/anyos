//! MXE uses the common ARM64 Linux ABI for ordinary calls, including
//! uname, stat and openat. Only private host calls lack a Linux number.
use super::{dispatch_mac, linux_err, CONFINE, ENOSYS};
use crate::arch::arm64::exceptions::ExceptionFrame;

/// Never interpret an unknown X8 as an internal syscall number. MXLK
/// takes the address and byte count of the confinement rules in X0/X1.
pub(in crate::syscall::linux) fn extension(frame: &mut ExceptionFrame) -> u64 {
    match frame.x[8] {
        CONFINE => dispatch_mac(&mut super::super::arm64::registers(CONFINE, frame)),
        _ => linux_err(ENOSYS),
    }
}
