//! Who wants to hear of changes below a registry key. The registry itself is
//! made of files that each program reads and writes on its own, so a program
//! reports what it has changed, and the watchers of all programs hear of it.
use super::{current_process_pd, event::Event, handles, read_wxe_string, waits, Spinlock};
use crate::syscall::handlers::helpers::copy_user_bytes;
use crate::task::scheduler;
use alloc::{string::String, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicUsize, Ordering};

pub(super) const REGISTRY_WATCH: u32 = 0x0335;

/// A stored key lies below one of two roots with names of the same length.
/// Behind them the paths of both say the same.
const ROOTS: [&str; 2] = ["C:\\Windows\\WXERegistry", "C:\\Windows\\WXEVolatile"];
/// Name of a user's own settings, before the number of the user
const USER: &str = "80000001-";
/// Watches of one program at once
const LIMIT: usize = 4096;
const NAME: u32 = 1;
const VALUE: u32 = 4;
const THREAD_AGNOSTIC: u32 = 0x1000_0000;

struct Watch {
    pd: u64,
    /// The end of this thread ends the watch, 0 for none.
    thread: u32,
    key: u64,
    path: String,
    filter: u32,
    subtree: bool,
    signal: Arc<Spinlock<Event>>,
}

impl Watch {
    /// `path` names the key or value that was made, changed or removed.
    fn hears(&self, path: &str, change: u32) -> bool {
        self.filter & change != 0
            && path.strip_prefix(self.path.as_str()).and_then(|rest| rest.strip_prefix('\\'))
                .is_some_and(|rest| self.subtree || !rest.contains('\\'))
    }
}

static WATCHES: Spinlock<Vec<Watch>> = Spinlock::new(Vec::new());
static COUNT: AtomicUsize = AtomicUsize::new(0);

/// A watch is for one change. Everything is told outside the lock.
fn finish(over: impl Fn(&Watch) -> bool) {
    if COUNT.load(Ordering::Acquire) == 0 {
        return;
    }
    let mut told = Vec::new();
    {
        let mut watches = WATCHES.lock();
        let mut at = 0;
        while at < watches.len() {
            if over(&watches[at]) {
                told.push(watches.swap_remove(at));
            } else {
                at += 1;
            }
        }
        COUNT.store(watches.len(), Ordering::Release);
    }
    told.iter().for_each(|watch| waits::signal(&watch.signal, true));
}

fn stored(ptr: u64) -> Result<String, u32> {
    let path = read_wxe_string(ptr, true).ok_or(998u32)?;
    ROOTS.iter().find_map(|root| path.strip_prefix(root)).map(String::from).ok_or(87)
}

/// Whether the user `uid` may hear of changes below `path`. The settings of a
/// user lie in `\80000001-<uid>`. Others do not hear when they change, only the
/// administrator does. A path without a key would hear of everything.
fn may_hear(path: &str, uid: u32) -> bool {
    let Some(first) = path.strip_prefix('\\').and_then(|rest| rest.split('\\').next()) else { return false };
    let Some(owner) = first.strip_prefix(USER) else { return !first.is_empty() };
    uid == 0 || u32::from_str_radix(owner, 16) == Ok(uid)
}

fn add(pd: u64, ptr: u64) -> Result<(), u32> {
    // key, event, path, filter, subtree
    let raw = copy_user_bytes(ptr, 32, 32).ok_or(998u32)?;
    let long = |at: usize| u64::from_le_bytes(core::array::from_fn(|i| raw[at + i]));
    let word = |at: usize| u32::from_le_bytes(core::array::from_fn(|i| raw[at + i]));
    let filter = word(24);
    let path = stored(long(16))?;
    if !may_hear(&path, u32::from(scheduler::current_thread_uid())) {
        return Err(5); // ERROR_ACCESS_DENIED
    }
    let watch = Watch {
        pd,
        thread: if filter & THREAD_AGNOSTIC == 0 { scheduler::current_tid() } else { 0 },
        key: long(0),
        path,
        filter: filter & (NAME | VALUE),
        subtree: word(28) != 0,
        signal: handles::completion_event(long(8))?,
    };
    let mut watches = WATCHES.lock();
    if watches.iter().filter(|w| w.pd == pd).count() >= LIMIT {
        return Err(1450); // ERROR_NO_SYSTEM_RESOURCES
    }
    watches.push(watch);
    COUNT.store(watches.len(), Ordering::Release);
    Ok(())
}

/// 1: watch, 2: `a` has changed in the way `b`, 3: the key handle `a` is closed.
pub(super) fn dispatch(op: u32, a: u64, b: u32) -> u64 {
    let Some(pd) = current_process_pd() else { return 6 };
    let result = match op {
        1 => add(pd, a),
        2 if COUNT.load(Ordering::Acquire) == 0 => Ok(()),
        2 => stored(a).map(|path| finish(|w| w.hears(&path, b))),
        3 => {
            finish(|w| w.pd == pd && w.key == a);
            Ok(())
        }
        _ => Err(87),
    };
    u64::from(result.err().unwrap_or(0))
}

/// The end of a thread signals its events, as Windows does.
pub(super) fn finish_thread() {
    let tid = scheduler::current_tid();
    finish(|w| w.thread == tid);
}

pub(super) fn cleanup(pd: u64) {
    if COUNT.load(Ordering::Acquire) != 0 {
        let mut watches = WATCHES.lock();
        let (gone, left): (Vec<_>, Vec<_>) = core::mem::take(&mut *watches).into_iter().partition(|w| w.pd == pd);
        *watches = left;
        COUNT.store(watches.len(), Ordering::Release);
        drop(watches);
        drop(gone);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_administrator_hears_of_the_settings_of_others() {
        let own = "\\80000001-000003E8\\KSOFTWARE";
        assert!(may_hear(own, 1000) && may_hear(own, 0) && !may_hear(own, 1001));
        assert!(!may_hear("\\80000001-000003E8", 1001) && !may_hear("\\80000001-", 1001));
        assert!(may_hear("\\800000026\\KSOFTWARE", 1001));
        assert!(!may_hear("", 0) && !may_hear("\\", 0) && !may_hear("X\\KSOFTWARE", 0));
    }

    #[test]
    fn a_watch_hears_of_its_own_level_or_of_the_whole_tree() {
        let watch = |subtree, filter| Watch {
            pd: 1,
            thread: 0,
            key: 0,
            path: String::from("\\80000001-00000000\\KSOFTWARE\\KA"),
            filter,
            subtree,
            signal: Arc::new(Spinlock::new(Event::new(false, false))),
        };
        let own = watch(false, NAME | VALUE);
        assert!(own.hears("\\80000001-00000000\\KSOFTWARE\\KA\\VX", VALUE));
        assert!(own.hears("\\80000001-00000000\\KSOFTWARE\\KA\\KB", NAME));
        assert!(!own.hears("\\80000001-00000000\\KSOFTWARE\\KA\\KB\\VX", VALUE));
        assert!(!own.hears("\\80000001-00000000\\KSOFTWARE\\KA", NAME));
        assert!(!own.hears("\\80000001-00000000\\KSOFTWARE\\KAB\\VX", VALUE));
        assert!(!own.hears("\\80000001-000003E8\\KSOFTWARE\\KA\\VX", VALUE));
        assert!(watch(true, VALUE).hears("\\80000001-00000000\\KSOFTWARE\\KA\\KB\\VX", VALUE));
        assert!(!watch(true, NAME).hears("\\80000001-00000000\\KSOFTWARE\\KA\\VX", VALUE));
    }
}
