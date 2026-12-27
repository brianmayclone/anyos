//! New processes and threads of Linux programs on processors that cannot run
//! x86-64 code. There are no such programs, so nobody gets here.

use super::{linux_err, SyscallRegs, ENOSYS};

pub(super) fn linux_clone(
    _regs: &SyscallRegs, _flags: u64, _stack: u64, _parent_tid: u64, _child_tid: u64, _tls: u64,
) -> u64 {
    linux_err(ENOSYS)
}
pub(super) fn linux_clone3(_regs: &SyscallRegs, _args: u64, _size: u64) -> u64 {
    linux_err(ENOSYS)
}
pub(super) fn linux_fork(_regs: &SyscallRegs) -> u64 {
    linux_err(ENOSYS)
}
pub(super) fn linux_vfork(_regs: &SyscallRegs) -> u64 {
    linux_err(ENOSYS)
}
