//! LXE at work on the Linux environment for an administrator. Nobody is asked
//! then, so no answer tells that the tools of Debian which LXE starts may
//! rebuild their caches. LXE says itself when it begins and when it is done.
use super::*;

pub(super) const LINUX_WORK: u32 = 15;

/// Belongs to one thread of a running program, like an approval.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Worker {
    pub tid: u32,
    pub address_space: u64,
    pub uid: u16,
}

static WORKERS: Spinlock<[Option<Worker>; 8]> = Spinlock::new([None; 8]);

/// 1 begins and 3 ends. Everybody else than LXE of an administrator is refused.
pub(super) fn dispatch(op: u32) -> u32 {
    let Some(space) = scheduler::current_thread_page_directory() else { return DENIED };
    let worker = Worker { tid: scheduler::current_tid(), address_space: space.as_u64(), uid: scheduler::current_thread_uid() };
    if op == 3 {
        end(worker);
        return ALLOWED;
    }
    if op != 1 || !LINUX_TOOLS.contains(&scheduler::current_system_image()) || !existing_right() {
        return DENIED;
    }
    // Places of programs that were killed. The locks are not nested.
    let known = *WORKERS.lock();
    for old in known.into_iter().flatten() {
        if scheduler::thread_page_directory(old.tid).map(|p| p.as_u64()) != Some(old.address_space) {
            end(old);
        }
    }
    begin(worker)
}

fn begin(worker: Worker) -> u32 {
    let mut workers = WORKERS.lock();
    if workers.contains(&Some(worker)) {
        return ALLOWED;
    }
    let Some(free) = workers.iter_mut().find(|w| w.is_none()) else { return BUSY };
    *free = Some(worker);
    ALLOWED
}

fn end(worker: Worker) {
    for place in WORKERS.lock().iter_mut().filter(|w| **w == Some(worker)) {
        *place = None;
    }
}

pub(super) fn during(worker: Worker) -> bool {
    WORKERS.lock().contains(&Some(worker))
}

#[cfg(any(test, feature = "kunit"))]
pub(crate) fn test(ctx: &mut crate::kunit::TestContext) {
    let lxe = Worker { tid: u32::MAX - 1, address_space: 0x1000, uid: 1000 };
    ctx.expect_true(!during(lxe), "nobody works at first");
    ctx.expect_true(begin(lxe) == ALLOWED && begin(lxe) == ALLOWED && during(lxe), "LXE has begun");
    for (other, why) in [
        (Worker { tid: 5, ..lxe }, "not another program"),
        (Worker { address_space: 0x2000, ..lxe }, "not a later program with the number"),
        (Worker { uid: 1001, ..lxe }, "not another account"),
    ] {
        ctx.expect_true(!during(other), why);
    }
    end(lxe);
    ctx.expect_true(!during(lxe), "over at once, also after two beginnings");
    ctx.expect_true(super::dispatch(1, LINUX_WORK, 0) == DENIED, "only the programs of LXE can begin");
    ctx.expect_true(scope(LINUX_WORK) == 0, "it is no approval");
}
