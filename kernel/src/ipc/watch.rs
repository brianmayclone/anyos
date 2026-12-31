//! Threads that wait for one of several queues at once: poll, select, epoll.
//!
//! A thread first registers for every source, then looks at all of them and
//! only then sleeps. A source changes its state first and then calls
//! [`notify`]. So either the look sees the change or the thread gets the wake,
//! and no source needs to know the locks of another one.
//!
//! Lock order: bucket, then the flag of a thread, then the scheduler. Never
//! notify with the lock of a source held.

use crate::{sync::spinlock::Spinlock, task::scheduler};
use alloc::{sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicUsize, Ordering};

/// What a thread can wait for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    /// Data or the end of an anonymous pipe.
    Data(u32),
    /// Room in an anonymous pipe, or no more readers.
    Room(u32),
    /// A change of an eventfd, a timerfd or the list of an epoll instance.
    Event(u32),
    /// A connection to a listening Unix socket.
    Listener(u32),
    /// Anything that happens to a TCP connection or listener.
    Tcp(u32),
    /// A datagram for a UDP port.
    Udp(u16),
    /// A Linux socket became another kind of socket, or has an answer.
    Socket(u32),
    /// A change of an address, a link or a USB device.
    Devices,
}

struct Entry {
    source: Source,
    tid: u32,
    /// Whether a source changed. Shared by all entries of one waiting thread.
    hit: Arc<Spinlock<bool>>,
}

struct Bucket {
    /// Lets a source without waiting threads skip the lock.
    count: AtomicUsize,
    list: Spinlock<List>,
}

struct List {
    /// Grows only in [`Bucket::push`], so that no lock is held meanwhile.
    entries: Vec<Entry>,
    /// At this length, look for entries of threads that are gone.
    crowded: usize,
}

impl Bucket {
    /// Add an entry. False if there is no memory.
    fn push(&self, entry: Entry) -> bool {
        let mut larger = Vec::new();
        loop {
            let len = {
                let mut list = self.list.lock();
                let len = list.entries.len();
                if len == list.entries.capacity() && larger.capacity() > len {
                    larger.append(&mut list.entries);
                    core::mem::swap(&mut larger, &mut list.entries);
                }
                if len < list.entries.capacity() {
                    list.entries.push(entry);
                    self.count.store(len + 1, Ordering::SeqCst);
                    return true;
                }
                len
            };
            // Others may have come meanwhile. Then the next round needs more.
            if larger.try_reserve((len * 2).max(8)).is_err() {
                return false;
            }
        }
    }

    /// Remove the entries of threads that were ended in their sleep and could
    /// not clean up. Looking for a thread takes time, so the lock is free then.
    fn tidy(&self) {
        let len = {
            let mut list = self.list.lock();
            if list.entries.len() < list.crowded {
                return;
            }
            // Until this is done, no other thread needs to look as well. The
            // limit is not endless, as this thread may be ended meanwhile.
            let len = list.entries.len();
            list.crowded = CROWDED.max(len * 2);
            len
        };
        let mut gone = Vec::new();
        if gone.try_reserve_exact(len).is_ok() {
            gone.extend(self.list.lock().entries.iter().take(len).map(|e| (e.tid, e.hit.clone())));
            gone.retain(|(tid, _)| !scheduler::thread_exists(*tid));
            gone.sort_unstable_by_key(|(_, hit)| Arc::as_ptr(hit));
        }
        let mut list = self.list.lock();
        if !gone.is_empty() {
            // `gone` still holds the flags, so nothing is freed under the lock.
            list.entries.retain(|e| gone.binary_search_by_key(&Arc::as_ptr(&e.hit), |(_, hit)| Arc::as_ptr(hit)).is_err());
            self.count.store(list.entries.len(), Ordering::SeqCst);
        }
        // If they all wait, look again only once there are twice as many.
        list.crowded = CROWDED.max(list.entries.len() * 2);
    }
}

const BUCKETS: usize = 128;
/// A thread that waits for more sources than this looks at every tick.
const MOST: usize = 1024;
/// The first limit of [`List::crowded`].
const CROWDED: usize = 256;
/// Threads that one round of a wake collects.
const BATCH: usize = 16;

static WAITING: [Bucket; BUCKETS] =
    [const { Bucket {
        count: AtomicUsize::new(0),
        list: Spinlock::new(List { entries: Vec::new(), crowded: CROWDED }),
    } }; BUCKETS];

fn bucket(source: Source) -> &'static Bucket {
    let (kind, id) = match source {
        Source::Data(id) => (0, id),
        Source::Room(id) => (1, id),
        Source::Event(id) => (2, id),
        Source::Listener(id) => (3, id),
        Source::Tcp(id) => (4, id),
        Source::Udp(port) => (5, port.into()),
        Source::Socket(id) => (6, id),
        Source::Devices => (7, 0),
    };
    // Every kind begins at another place, so that small numbers spread.
    &WAITING[(id as usize * 5 + kind * 16) % BUCKETS]
}

/// Wake every thread that waits for this source. Call it after the change,
/// without the lock of the source.
pub(crate) fn notify(source: Source) {
    let bucket = bucket(source);
    // The thread registers before it takes the lock of the source to look. If
    // it did not see the change, its registration is visible here.
    if bucket.count.load(Ordering::SeqCst) == 0 {
        return;
    }
    loop {
        let mut wake = [0; BATCH];
        let mut n = 0;
        for entry in bucket.list.lock().entries.iter().filter(|e| e.source == source) {
            if n == BATCH {
                break;
            }
            // One wake is enough until the thread has looked again.
            if !core::mem::replace(&mut *entry.hit.lock(), true) {
                wake[n] = entry.tid;
                n += 1;
            }
        }
        for &tid in &wake[..n] {
            scheduler::wake_thread(tid);
        }
        if n < BATCH {
            return;
        }
    }
}

/// The registrations of the calling thread. They end with this value.
pub(crate) struct Waiter {
    hit: Arc<Spinlock<bool>>,
    sources: Vec<Source>,
}

impl Default for Waiter {
    fn default() -> Self {
        Waiter { hit: Arc::new(Spinlock::new(false)), sources: Vec::new() }
    }
}

impl Waiter {
    /// False if there is no place. Then nothing wakes the thread for it.
    pub(crate) fn add(&mut self, source: Source) -> bool {
        if self.sources.len() >= MOST || self.sources.try_reserve(1).is_err() {
            return false;
        }
        let bucket = bucket(source);
        bucket.tidy();
        let added = bucket.push(Entry { source, tid: scheduler::current_tid(), hit: self.hit.clone() });
        if added {
            self.sources.push(source);
        }
        added
    }

    pub(crate) fn clear(&mut self) {
        for source in self.sources.drain(..) {
            let bucket = bucket(source);
            let entries = &mut bucket.list.lock().entries;
            if let Some(i) = entries.iter().position(|e| e.source == source && Arc::ptr_eq(&e.hit, &self.hit)) {
                entries.swap_remove(i);
            }
            bucket.count.store(entries.len(), Ordering::SeqCst);
        }
        *self.hit.lock() = false;
    }

    /// Whether a source changed since the last question or sleep.
    pub(crate) fn changed(&self) -> bool {
        core::mem::take(&mut *self.hit.lock())
    }

    /// Sleep until a source changes, a signal arrives or the tick has come.
    /// Returns at once if a source changed since the last sleep. The caller
    /// looks at its sources after every return.
    pub(crate) fn sleep(&self, wake_at: u32) {
        self.sleep_with_signals(wake_at, 0);
    }

    /// The same, where one of `signals` ends the sleep even if it is blocked.
    /// False if a signal was there already, so that there was no sleep.
    pub(crate) fn sleep_with_signals(&self, wake_at: u32, signals: u64) -> bool {
        {
            // A source sets the flag under this lock before it wakes. So it
            // either stops the sleep here or finds a thread that sleeps.
            let mut hit = self.hit.lock();
            if core::mem::take(&mut *hit) {
                return true;
            }
            if scheduler::arm_sleep_with_signals(wake_at, signals) {
                return false;
            }
        }
        scheduler::schedule();
        scheduler::arm_signal_sleep(None);
        *self.hit.lock() = false;
        true
    }
}

impl Drop for Waiter {
    fn drop(&mut self) {
        self.clear();
    }
}
