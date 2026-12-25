//! Reads and replaces the access list of a named event, mutex, semaphore or
//! section through a handle. A new list counts for later openings of the name,
//! handles that are open keep their rights, as on Windows.
use super::{
    handles::{self, Object},
    security::{Kind, Policy},
};
use crate::syscall::handlers::helpers::copy_to_user_bytes;

pub(super) const SERVICE: u32 = 0x0326;
const READ_CONTROL: u32 = 0x2_0000;
const WRITE_DAC: u32 = 0x4_0000;
/// Set in `parts`: `buffer` is a self-relative descriptor to take the list of.
const REPLACE: u64 = 0x100;

/// Returns the size of the descriptor. Without enough room it is not copied.
pub(super) fn command(handle: u64, parts: u64, buffer: u64, room: u64) -> Result<u64, u32> {
    let object = handles::lookup(handle).ok_or(6u32)?;
    let (kind, access) = match &object {
        Object::Event { access, .. } => (Kind::Event, *access),
        Object::Mutex { access, .. } => (Kind::Mutex, *access),
        Object::Semaphore { access, .. } => (Kind::Semaphore, *access),
        #[cfg(target_arch = "x86_64")]
        Object::Section(_, access) => (Kind::Section, *access),
        _ => return Err(50),
    };
    if parts & REPLACE != 0 {
        if access & WRITE_DAC == 0 {
            return Err(5);
        }
        // User memory is copied before the table of names is locked.
        let list = Policy::capture(buffer, kind)?;
        return handles::with_policy(&object, |policy, _, _| {
            // The old list is freed after the lock.
            let next = policy.with_list(list);
            core::mem::replace(policy, next)
        })
        .map(|_| 1)
        .ok_or(50);
    }
    if access & READ_CONTROL == 0 {
        return Err(5);
    }
    let sd = handles::with_policy(&object, |policy, uid, gid| policy.describe(kind, uid, gid, parts as u32)).ok_or(50u32)?;
    if sd.len() as u64 <= room && !copy_to_user_bytes(buffer, &sd, sd.len()) {
        return Err(998);
    }
    Ok(sd.len() as u64)
}
