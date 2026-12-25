//! madvise() calls that say what a child process gets.

use super::*;

/// MADV_DONTFORK and MADV_DOFORK. An emulator keeps the memory of its guest
/// from its children: a copy of pages that a virtual machine uses costs time
/// and as much memory again.
pub(in crate::syscall::linux) fn linux_madvise_fork(addr: u64, len: u64, keep: bool) -> u64 {
    let end = len.checked_add(4095).and_then(|n| addr.checked_add(n & !4095));
    let Some(end) = end.filter(|&end| addr % 4096 == 0 && end <= 1 << 47) else {
        return linux_err(EINVAL);
    };
    let Some(pd) = crate::task::scheduler::current_thread_page_directory() else {
        return linux_err(ENOMEM);
    };
    let mut mapped = false;
    crate::memory::vma::edit_maps(pd, |maps| mapped = maps.keep_from_children(addr, end, keep));
    if mapped { 0 } else { linux_err(ENOMEM) }
}
