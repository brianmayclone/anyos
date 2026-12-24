//! Windows jobs. A process belongs to at most one innermost job, whose
//! number is part of its limits and passed on to child processes. A job may
//! lie inside another one; its processes then count for both.
//!
//! Lock order: scheduler, then this table.

use crate::sync::spinlock::Spinlock;

/// Marks a job that cannot be used, for example one of another process
pub const NO_JOB: u32 = 0;
/// No limit for the number of processes
pub const ANY: u32 = u32::MAX;
const COUNT: usize = 256;

#[derive(Clone, Copy)]
struct Job {
    id: u32,
    /// Address space of the creator, 0 after it closed the job. Limits stay
    /// in force for the members that are left.
    owner: u64,
    parent: u32,
    /// Most processes at once, or `ANY`. May be below the current number:
    /// 0 lets the members run but nothing new start.
    most: u32,
    /// Processes that members start do not belong to the job.
    released: bool,
}

const FREE: Job = Job { id: NO_JOB, owner: 0, parent: NO_JOB, most: ANY, released: false };

struct Table {
    jobs: [Job; COUNT],
    last: u32,
}

static TABLE: Spinlock<Table> = Spinlock::new(Table { jobs: [FREE; COUNT], last: 0 });

impl Table {
    fn slot(&self, id: u32) -> Option<usize> {
        self.jobs.iter().position(|job| id != NO_JOB && job.id == id)
    }

    fn owned(&mut self, owner: u64, id: u32) -> Option<&mut Job> {
        self.slot(id).map(|i| &mut self.jobs[i]).filter(|job| job.owner == owner)
    }

    /// Is `id` the job `outer` or inside it?
    fn within(&self, mut id: u32, outer: u32) -> bool {
        // Parents are older than the bound, so a chain cannot be longer.
        for _ in 0..COUNT {
            let Some(i) = self.slot(id) else { return false };
            if id == outer {
                return true;
            }
            id = self.jobs[i].parent;
        }
        false
    }

    fn active(&self, id: u32, members: &[u32]) -> u32 {
        members.iter().filter(|&&member| self.within(member, id)).count() as u32
    }
}

/// `members` holds the innermost job of each live process that has one.
pub fn create(owner: u64, members: &[u32]) -> Option<u32> {
    let mut table = TABLE.lock();
    for i in 0..COUNT {
        let job = table.jobs[i];
        if job.id != NO_JOB && job.owner == 0 && table.active(job.id, members) == 0
            && !table.jobs.iter().any(|other| other.parent == job.id)
        {
            table.jobs[i] = FREE;
        }
    }
    let free = table.jobs.iter().position(|job| job.id == NO_JOB)?;
    loop {
        table.last = table.last.wrapping_add(1);
        if table.last != NO_JOB && table.slot(table.last).is_none() {
            break;
        }
    }
    table.jobs[free] = Job { id: table.last, owner, parent: NO_JOB, most: ANY, released: false };
    Some(table.last)
}

pub fn close(owner: u64, id: u32) -> bool {
    TABLE.lock().owned(owner, id).map(|job| job.owner = 0).is_some()
}

/// Address space of the creator, as long as it has the job open
pub fn owner(id: u32) -> Option<u64> {
    let table = TABLE.lock();
    table.slot(id).map(|i| table.jobs[i].owner).filter(|&owner| owner != 0)
}

/// The process with this address space has ended.
pub fn cleanup(owner: u64) {
    for job in TABLE.lock().jobs.iter_mut().filter(|job| job.owner == owner) {
        job.owner = 0;
    }
}

/// Live processes in a job of the caller
pub fn active(owner: u64, id: u32, members: &[u32]) -> Option<u32> {
    let mut table = TABLE.lock();
    table.owned(owner, id)?;
    Some(table.active(id, members))
}

/// Does the process whose innermost job is `member` belong to `id`?
pub fn contains(id: u32, member: u32) -> bool {
    TABLE.lock().within(member, id)
}

/// Limit the number of processes.
pub fn limit(owner: u64, id: u32, most: u32) -> bool {
    TABLE.lock().owned(owner, id).map(|job| job.most = most).is_some()
}

/// Say whether processes that members start stay outside the job.
pub fn release_children(owner: u64, id: u32, on: bool) -> bool {
    TABLE.lock().owned(owner, id).map(|job| job.released = on).is_some()
}

/// Innermost job of a process that a member of `member` starts
pub fn for_child(mut member: u32) -> u32 {
    let table = TABLE.lock();
    for _ in 0..COUNT {
        match table.slot(member) {
            Some(i) if table.jobs[i].released => member = table.jobs[i].parent,
            _ => break,
        }
    }
    member
}

/// May a process whose innermost job is `current` enter the job `id`?
/// `members` does not contain it yet.
pub fn join(owner: u64, id: u32, current: u32, members: &[u32]) -> Result<(), u32> {
    let mut table = TABLE.lock();
    let job = *table.owned(owner, id).ok_or(6u32)?;
    if job.parent != current {
        // Only an empty job without a parent can still move into another.
        if job.parent != NO_JOB || table.active(id, members) != 0 || table.within(current, id) {
            return Err(5);
        }
        if let Some(job) = table.owned(owner, id) {
            job.parent = current;
        }
    }
    if table.active(id, members) >= job.most {
        return Err(1816); // ERROR_NOT_ENOUGH_QUOTA
    }
    Ok(())
}

/// Is every job around a new process, already part of `members`, within its limit?
pub fn admits(member: u32, members: &[u32]) -> bool {
    let table = TABLE.lock();
    table.jobs.iter().all(|job| {
        job.most == ANY || !table.within(member, job.id) || table.active(job.id, members) <= job.most
    })
}
