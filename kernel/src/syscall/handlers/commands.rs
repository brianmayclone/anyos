// SPDX-License-Identifier: MIT
//! `aos` for foreign programs, the same in every layer: call(op, a, b).
//!
//! 0: starts the command in `b` bytes at `a`, words that each end with a zero.
//!    The result is the number to wait for. EAGAIN: the user is being asked,
//!    try again soon, with 2 instead of 0.
//! 1: sends the signal `b` to the command `a`.
//! 3: 0 while the command `a` runs, then its exit code with `ENDED`.
//! 4: writes the name of the caller's own account to the `b` bytes at `a`. The
//!    result is its length. A sandbox does not learn it.
//!
//! Errors are the numbers of Linux.
use crate::task::{abi::AbiPersonality, commands::{self, Refusal}, scheduler};
use alloc::{string::String, vec::Vec};

const EPERM: i32 = 1;
const ENOENT: i32 = 2;
const ESRCH: i32 = 3;
const EIO: i32 = 5;
const EAGAIN: i32 = 11;
const EACCES: i32 = 13;
const EBUSY: i32 = 16;
const EINVAL: i32 = 22;
const MOST: usize = 16 * 1024;
const ENDED: u64 = 1 << 32;

/// `cwd` is the folder of the caller as anyOS names it.
pub(crate) fn dispatch(op: u64, a: u64, b: u64, cwd: impl FnOnce() -> String) -> Result<u64, i32> {
    match op {
        0 | 2 => {
            let words = words(a, b).ok_or(EINVAL)?;
            commands::start(&words, &cwd(), op == 2).map(u64::from).map_err(number)
        }
        1 => signal(a as u32, b as u32),
        3 => ended(a as u32),
        4 => name(a, b),
        _ => Err(EINVAL),
    }
}

fn name(ptr: u64, room: u64) -> Result<u64, i32> {
    if scheduler::current_linux_identity().locked_in() {
        return Err(EPERM);
    }
    let mut name = [0; 32];
    let length = crate::task::users::get_username(scheduler::current_thread_uid(), &mut name);
    if length == 0 {
        return Err(ENOENT);
    }
    let fits = length as u64 <= room && super::helpers::copy_to_user_bytes(ptr, &name[..length], length);
    if fits { Ok(length as u64) } else { Err(EINVAL) }
}

fn number(refusal: Refusal) -> i32 {
    match refusal {
        Refusal::Asking => EAGAIN,
        Refusal::Denied => EACCES,
        Refusal::NotFound => ENOENT,
        Refusal::Failed => EIO,
        Refusal::Later => EBUSY,
        Refusal::OpenPlace => EPERM,
    }
}

fn words(ptr: u64, len: u64) -> Option<Vec<String>> {
    if len == 0 {
        return Some(Vec::new());
    }
    if len > MOST as u64 {
        return None;
    }
    let bytes = super::helpers::copy_user_bytes(ptr, len as usize, MOST)?;
    let text = core::str::from_utf8(bytes.strip_suffix(&[0])?).ok()?;
    Some(text.split('\0').map(String::from).collect())
}

/// A native program that this thread has started. That is what a command is.
fn own(tid: u32) -> bool {
    scheduler::get_thread_parent_tid(tid) == scheduler::current_tid()
        && scheduler::thread_origin(tid).is_some_and(|(_, abi)| abi == AbiPersonality::AnyOs)
}

fn signal(tid: u32, sig: u32) -> Result<u64, i32> {
    if !own(tid) || !(1..32).contains(&sig) {
        return Err(ESRCH);
    }
    if scheduler::end_by_signal(tid, sig) || super::sys_kill(tid, sig) == 0 { Ok(0) } else { Err(ESRCH) }
}

fn ended(tid: u32) -> Result<u64, i32> {
    if !own(tid) {
        return Err(ESRCH);
    }
    match scheduler::try_waitpid(tid) {
        u32::MAX => Err(ESRCH),
        // Killed: the same number, but the answer has used up the child.
        code if code == u32::MAX - 1 && !own(tid) => Ok(ENDED | 137),
        // Running or stopped
        code if code >= u32::MAX - 2 => Ok(0),
        code => Ok(ENDED | code as u64),
    }
}
