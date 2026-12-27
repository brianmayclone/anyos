//! Linux membarrier registrations belong to the address space. A broadcast
//! also reaches unregistered processes, so global calls need no target list.
use super::{linux_err, EAGAIN, EINVAL, ENOMEM, EPERM};

const GLOBAL: u32 = 1;
const GLOBAL_EXPEDITED: u32 = 2;
const REGISTER_GLOBAL: u32 = 4;
const PRIVATE: u32 = 8;
const REGISTER_PRIVATE: u32 = 16;
const SYNC_CORE: u32 = 32;
const REGISTER_SYNC_CORE: u32 = 64;
const SUPPORTED: u32 = GLOBAL | GLOBAL_EXPEDITED | REGISTER_GLOBAL
    | PRIVATE | REGISTER_PRIVATE | SYNC_CORE | REGISTER_SYNC_CORE;

pub(super) fn call(command: u32, flags: u32) -> u64 {
    if flags != 0 {
        return linux_err(EINVAL);
    }
    match command {
        0 => return u64::from(SUPPORTED),
        GLOBAL | GLOBAL_EXPEDITED => {}
        REGISTER_GLOBAL | REGISTER_PRIVATE | REGISTER_SYNC_CORE | PRIVATE | SYNC_CORE => {
            let Some(pd) = crate::task::scheduler::current_thread_page_directory() else {
                return linux_err(ENOMEM);
            };
            let mut result = None;
            crate::memory::vma::edit_maps(pd, |maps| {
                result = Some(match command {
                    PRIVATE => maps.membarrier & REGISTER_PRIVATE != 0,
                    SYNC_CORE => maps.membarrier & REGISTER_SYNC_CORE != 0,
                    _ => {
                        maps.membarrier |= command;
                        true
                    }
                });
            });
            match result {
                None => return linux_err(ENOMEM),
                Some(false) => return linux_err(EPERM),
                Some(true) if matches!(command, PRIVATE | SYNC_CORE) => {}
                Some(true) => return 0,
            }
        }
        _ => return linux_err(EINVAL),
    }
    // The VMA lock must have been dropped before sending any interrupts.
    if crate::arch::arm64::membarrier::synchronize() { 0 } else { linux_err(EAGAIN) }
}
