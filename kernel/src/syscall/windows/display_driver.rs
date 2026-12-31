//! Calls of a Windows graphics driver in a program to its half in the kernel:
//! service 0x0343 of `win32/display_driver.c`. What they mean and how they are
//! checked is in drivers/nt/wddm/user.rs.
use crate::drivers::nt::display::{self, User, PRIVATE_LIMIT};
use crate::syscall::handlers::helpers;
use crate::task::{abi::AbiPersonality, capabilities::CAP_DISPLAY, scheduler};
use alloc::vec::Vec;

const ACCESS_DENIED: u32 = 0xc000_0022;

/// The calling program.
struct Caller;
impl User for Caller {
    fn read(&self, at: u64, bytes: usize) -> Option<Vec<u8>> {
        helpers::copy_user_bytes(at, bytes, PRIVATE_LIMIT as usize)
    }
    fn write(&self, at: u64, data: &[u8]) -> bool {
        // A list without entries has nothing to write.
        data.is_empty() || helpers::copy_to_user_bytes(at, data, PRIVATE_LIMIT as usize)
    }
}

/// Returns an NTSTATUS.
pub(super) fn call(op: u32, at: u64) -> u32 {
    if scheduler::current_thread_capabilities() & CAP_DISPLAY == 0 {
        return ACCESS_DENIED;
    }
    let Some(program) = scheduler::current_thread_page_directory() else { return ACCESS_DENIED };
    let narrow = scheduler::current_thread_abi() == AbiPersonality::WindowsI386;
    display::serve(op, at, narrow, program.as_u64(), &Caller)
}

/// The program has ended.
pub(super) fn cleanup(pd: u64) {
    display::ended(pd);
}
