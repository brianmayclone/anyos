//! Names of Windows jobs. They share one namespace with events, mutexes,
//! semaphores and sections, and last until the creator closes the job.

use super::{handles, security::Names};
use crate::sync::spinlock::Spinlock;
use crate::task::{jobs, scheduler};
use alloc::{string::String, vec::Vec};

struct Named {
    uid: u16,
    shared: bool,
    name: String,
    job: u32,
}

static JOBS: Spinlock<Vec<Named>> = Spinlock::new(Vec::new());

/// Does a job that the caller can find have the name?
pub(super) fn taken(names: Names, name: &str) -> bool {
    JOBS.lock().iter().any(|n| names.finds(n.uid, n.shared) && n.name == name && jobs::owner(n.job).is_some())
}

/// The job with the name at `ptr` and whether it was there before. Only the
/// process that created a job can use it, for others this is not supported.
pub(super) fn open(owner: u64, ptr: u64, create: bool) -> Result<(u32, bool), u32> {
    let name = handles::object_name(ptr, true)?;
    let names = Names::current();
    if handles::name_taken(names, &name) {
        return Err(6);
    }
    let mut table = JOBS.lock();
    table.retain(|n| jobs::owner(n.job).is_some());
    if let Some(found) = table.iter().find(|n| names.finds(n.uid, n.shared) && n.name == name) {
        return if jobs::owner(found.job) == Some(owner) { Ok((found.job, true)) } else { Err(50) };
    }
    if !create {
        return Err(2);
    }
    table.try_reserve(1).map_err(|_| 8u32)?;
    let job = scheduler::create_job(owner).ok_or(8u32)?;
    table.push(Named { uid: names.uid, shared: names.shares(&name), name, job });
    Ok((job, false))
}
