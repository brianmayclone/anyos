//! Calls of a Windows graphics driver in a program to its half in the kernel:
//! service 0x0343 of `win32/display_driver.c`. What they mean and how they are
//! checked is in drivers/nt/wddm/user.rs.
use crate::syscall::handlers::helpers;
use crate::task::{abi::AbiPersonality, scheduler};
use alloc::vec::Vec;

#[path = "../../../../drivers/nt/wddm/user.rs"]
#[allow(dead_code)] // the parts for cards, until one starts
mod user;

/// The calling program.
struct Caller;
impl user::User for Caller {
    fn read(&self, at: u64, bytes: usize) -> Option<Vec<u8>> {
        helpers::copy_user_bytes(at, bytes, user::PRIVATE_LIMIT as usize)
    }
    fn write(&self, at: u64, data: &[u8]) -> bool {
        // A list without entries has nothing to write.
        data.is_empty() || helpers::copy_to_user_bytes(at, data, user::PRIVATE_LIMIT as usize)
    }
}

/// Returns an NTSTATUS. No Windows driver serves a graphics card yet.
pub(super) fn call(op: u32, at: u64) -> u32 {
    let narrow = scheduler::current_thread_abi() == AbiPersonality::WindowsI386;
    match user::Op::new(op) {
        Some(op) => user::serve(op, at, narrow, &Caller, &user::Nobody),
        None => user::NOT_SUPPORTED,
    }
}
