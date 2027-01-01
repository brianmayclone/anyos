//! Waiting for events, mutexes, semaphores, threads, processes and pipes.
//!
//! A waiting thread sleeps until somebody wakes it. It first notes the places
//! that it waits for, then looks at them once more under the scheduler's lock
//! and falls asleep under the same lock. Whoever changes an object does so
//! before it calls `wake`, so either the look finds the change or `wake` finds
//! the sleeper.
use super::handles::{lookup, Object, ACQUIRE, BASE32, EXITED, FAILED, TIMEOUT};
use super::event::Event;
use super::security::SYNCHRONIZE;
use super::*;
use crate::arch::hal;
use crate::task::scheduler;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{fence, AtomicBool, AtomicU32, AtomicUsize, Ordering};

pub(super) const WAIT_ANY: u32 = 0x0330;
/// For the locks of the programs, which are words in their memory.
pub(super) const WAIT_WORD: u32 = 0x0331;
pub(super) const WAKE_WORD: u32 = 0x0332;
/// For message queues: wait for objects or for news of the thread.
pub(super) const WAIT_NEWS: u32 = 0x0333;
pub(super) const TELL: u32 = 0x0334;

/// Milliseconds after which a sleeper looks again without having been woken.
pub(super) const CHECK: u32 = 100;

struct Entry {
    place: usize,
    tid: u32,
    woken: bool,
    /// Every wake is for this one too, and does not end with it.
    always: bool,
}

static SLEEPERS: [Spinlock<Vec<Entry>>; 64] = [const { Spinlock::new(Vec::new()) }; 64];
static COUNT: AtomicUsize = AtomicUsize::new(0);

fn bucket(place: usize) -> &'static Spinlock<Vec<Entry>> {
    &SLEEPERS[(place >> 4).wrapping_mul(0x9e37_79b9) >> 7 & 63]
}

/// The places that the current thread waits for, until this is dropped.
pub(super) struct Sleeper<'a> {
    places: &'a [usize],
    tid: u32,
}

impl<'a> Sleeper<'a> {
    pub(super) fn new(places: &'a [usize]) -> Self {
        Self::listed(places, false)
    }

    fn listed(places: &'a [usize], always: bool) -> Self {
        let tid = scheduler::current_tid();
        COUNT.fetch_add(places.len(), Ordering::SeqCst);
        for &place in places {
            bucket(place).lock().push(Entry { place, tid, woken: false, always });
        }
        Self { places, tid }
    }

    /// Sleep until `wake` names one of the places, `ready` holds already or
    /// `ms` have passed. `ready` runs under the scheduler's lock and gets a
    /// function that tells whether a thread still exists.
    pub(super) fn sleep(&self, ms: u32, ready: impl FnOnce(&dyn Fn(u32) -> bool) -> bool) {
        let ticks = (u64::from(ms) * hal::timer_frequency_hz() as u64 / 1000).max(1) as u32;
        if scheduler::block_unless(hal::timer_current_ticks().wrapping_add(ticks), ready) {
            scheduler::schedule();
        }
    }

    /// Sleep until a wake that came after the last `look`.
    pub(super) fn rest(&self, ms: u32) {
        self.sleep(ms, |_| self.called());
    }

    /// Before another look at the objects: the wakes so far are answered by it.
    pub(super) fn look(&self) {
        for &place in self.places {
            for entry in bucket(place).lock().iter_mut().filter(|entry| entry.tid == self.tid && entry.place == place) {
                entry.woken = false;
            }
        }
    }

    /// Under the scheduler's lock: whether a wake came after `look`.
    fn called(&self) -> bool {
        self.places.iter().any(|&place| {
            bucket(place).try_lock().is_none_or(|entries| {
                entries.iter().any(|entry| entry.woken && entry.tid == self.tid && entry.place == place)
            })
        })
    }

    /// The caller goes on for another reason than these wakes. They belong to
    /// the next in line.
    fn pass_on(&self) {
        for &place in self.places {
            let woken = bucket(place).lock().iter_mut()
                .find(|entry| entry.tid == self.tid && entry.place == place)
                .is_some_and(|entry| core::mem::take(&mut entry.woken));
            if woken {
                wake_one(place);
            }
        }
    }

    /// Whether `wake` has named the only place. None if that is about to change.
    fn woken(&self, entries: Option<impl core::ops::Deref<Target = Vec<Entry>>>) -> Option<bool> {
        entries.map(|entries| entries.iter().any(|entry| entry.woken && entry.tid == self.tid && entry.place == self.places[0]))
    }
}

impl Drop for Sleeper<'_> {
    fn drop(&mut self) {
        for &place in self.places {
            let mut sleepers = bucket(place).lock();
            if let Some(at) = sleepers.iter().position(|entry| entry.place == place && entry.tid == self.tid) {
                // The others keep their order.
                sleepers.remove(at);
                COUNT.fetch_sub(1, Ordering::Relaxed);
            }
        }
    }
}

/// Something has changed at this place. Not for callers that hold a lock.
pub(super) fn wake(place: usize) {
    wake_some(place, usize::MAX);
}

/// Wake the one who has waited longest: only one can take what is there. Nobody
/// else if one is awake already and has not looked yet.
pub(super) fn wake_one(place: usize) {
    fence(Ordering::SeqCst);
    if COUNT.load(Ordering::Relaxed) == 0 {
        return;
    }
    let coming = bucket(place).lock().iter().any(|entry| entry.place == place && entry.woken && !entry.always);
    wake_some(place, if coming { 0 } else { 1 });
}

/// Wake those who have waited longest.
pub(super) fn wake_some(place: usize, most: usize) {
    fence(Ordering::SeqCst);
    if COUNT.load(Ordering::Relaxed) == 0 {
        return;
    }
    let mut left = most;
    let mut found = Vec::new();
    for entry in bucket(place).lock().iter_mut().filter(|entry| entry.place == place) {
        if !entry.always {
            if left == 0 || (most != usize::MAX && entry.woken) {
                continue;
            }
            left -= 1;
        }
        entry.woken = true;
        found.push(entry.tid);
    }
    for tid in found {
        scheduler::wake_thread(tid);
    }
}

/// A thread that is ended while it sleeps does not drop its `Sleeper`.
pub(crate) fn forget(tid: u32) {
    if COUNT.load(Ordering::Relaxed) == 0 {
        return;
    }
    for sleepers in &SLEEPERS {
        let mut sleepers = sleepers.lock();
        let before = sleepers.len();
        sleepers.retain(|entry| entry.tid != tid);
        COUNT.fetch_sub(before - sleepers.len(), Ordering::Relaxed);
    }
}

/// Only threads of the same process meet at a word.
fn word_place(address: u64) -> Option<usize> {
    Some((current_process_pd()?.rotate_left(24) ^ address) as usize)
}

/// Sleep while the word at `address` is `expected`, until somebody wakes this
/// thread there. The caller looks at the word again in any case.
pub(super) fn wait_word(address: u64, expected: u32, ms: u32) -> u64 {
    if address & 3 != 0 {
        return 0;
    }
    let Some(place) = word_place(address) else { return 0 };
    let start = crate::syscall::handlers::sys_uptime_ms();
    let places = [place];
    let sleeper = Sleeper::new(&places);
    while read_user_u32(address) == Some(expected) && sleeper.woken(Some(bucket(place).lock())) == Some(false) {
        let Some(left) = pause(start, ms) else { return 0 };
        if scheduler::user_retirement_requested() {
            return 0;
        }
        sleeper.sleep(left, |_| sleeper.woken(bucket(place).try_lock()) != Some(false));
    }
    1
}

pub(super) fn wake_word(address: u64, most: u32) -> u64 {
    if let Some(place) = word_place(address) {
        wake_some(place, most as usize);
    }
    1
}

/// Counts what happened to a thread or process that looks after its things
/// itself. Some share a counter, then they look once more than necessary.
pub(super) struct News(&'static AtomicU32);

impl News {
    pub(super) fn of_thread(tid: u32) -> Self {
        Self::at(tid as usize & 127)
    }

    pub(super) fn of_process(pid: u32) -> Self {
        Self::at(128 | pid as usize & 127)
    }

    fn at(index: usize) -> Self {
        static COUNTS: [AtomicU32; 256] = [const { AtomicU32::new(0) }; 256];
        Self(&COUNTS[index])
    }

    fn place(&self) -> usize {
        self.0 as *const AtomicU32 as usize
    }

    pub(super) fn count(&self) -> u32 {
        self.0.load(Ordering::SeqCst)
    }

    /// Something happened. Not for callers that hold a lock.
    pub(super) fn tell(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
        wake(self.place());
    }

    /// Wait until the count is no longer `seen`, or a moment.
    pub(super) fn wait(&self, seen: u32, ms: u32) {
        if ms != 0 && self.count() == seen && !scheduler::user_retirement_requested() {
            let places = [self.place()];
            Sleeper::new(&places).sleep(ms.min(CHECK), |_| self.count() != seen);
        }
    }
}

/// Something happened that this thread has to look at: a message, input or an
/// answer. For the window host as well, which is another process.
pub(crate) fn tell_thread(tid: u32) {
    News::of_thread(tid).tell();
}

/// The number of news of the calling thread, or news for a thread of this user.
pub(super) fn tell(tid: u32) -> u64 {
    if tid == 0 {
        return u64::from(News::of_thread(scheduler::current_tid()).count());
    }
    if scheduler::thread_owner(tid).is_none_or(|owner| owner.0 != scheduler::current_thread_uid()) {
        return 0;
    }
    tell_thread(tid);
    1
}

/// Wait for one of the objects or until the news of this thread are no longer
/// `seen`. That is reported like one more object after the others.
pub(super) fn wait_news(seen: u32, count: u32, ptr: u64, ms: u32) -> u64 {
    let objects = if count == 0 { Ok(Vec::new()) } else { handles_at(count, ptr) }
        .and_then(|handles| handles.into_iter().map(waitable).collect::<Result<Vec<_>, _>>());
    match objects {
        Ok(objects) => wait_first(&objects, Some((News::of_thread(scheduler::current_tid()), seen)), ms),
        Err(code) => error(code),
    }
}

/// Set or reset an event and wake those who wait for it.
pub(super) fn signal(event: &Arc<Spinlock<Event>>, state: bool) {
    let (granted, manual, signaled) = {
        let mut event = event.lock();
        (event.set(state), event.is_manual(), event.is_signaled())
    };
    granted.into_iter().for_each(wake);
    if signaled {
        let place = Arc::as_ptr(event) as usize;
        if manual { wake(place) } else { wake_one(place) }
    }
}

/// What `wake` calls this object.
fn place(object: &Object) -> usize {
    match object {
        Object::Event { signal, .. } => Arc::as_ptr(signal) as usize,
        Object::Mutex { state, .. } => Arc::as_ptr(state) as usize,
        Object::Semaphore { count, .. } => Arc::as_ptr(count) as usize,
        #[cfg(target_arch = "x86_64")]
        Object::Pipe(end) => Arc::as_ptr(end) as usize,
        // The end of a thread or process wakes everybody who may wait for it.
        _ => 0,
    }
}

/// Take the object if it is signaled. The result is the status of the wait.
fn take(object: &Object, tid: u32) -> Option<u64> {
    match object {
        Object::Event { signal, .. } => signal.lock().acquire(None).then_some(0),
        #[cfg(target_arch = "x86_64")]
        Object::Pipe(end) => end.is_signaled().then_some(0),
        Object::Process { status, .. } => (status.load(Ordering::Acquire) & EXITED != 0).then_some(0),
        Object::Thread { tid, .. } => (!scheduler::thread_exists(*tid)).then_some(0),
        Object::Mutex { state, .. } => {
            let old = state.load(Ordering::Acquire);
            let owner = (old >> 32) as u32;
            let abandoned = old != 0 && owner != tid && !scheduler::thread_exists(owner);
            let next = if old == 0 || abandoned {
                u64::from(tid) << 32 | 1
            } else if owner == tid && old as u32 != u32::MAX {
                old + 1
            } else {
                return None;
            };
            let _guard = ACQUIRE.lock();
            state.compare_exchange(old, next, Ordering::AcqRel, Ordering::Acquire).ok()?;
            Some(if abandoned { 0x80 } else { 0 })
        }
        Object::Semaphore { count, .. } => {
            let _guard = ACQUIRE.lock();
            count.fetch_update(Ordering::AcqRel, Ordering::Acquire, |v| v.checked_sub(1)).ok().map(|_| 0)
        }
        _ => None,
    }
}

/// Whether `take` may succeed now. For `Sleeper::sleep`.
fn signaled(object: &Object, tid: u32, exists: &dyn Fn(u32) -> bool) -> bool {
    match object {
        // Somebody who changes it right now counts as a change.
        Object::Event { signal, .. } => signal.try_lock().is_none_or(|event| event.is_signaled()),
        Object::Process { status, .. } => status.load(Ordering::Acquire) & EXITED != 0,
        Object::Thread { tid, .. } => !exists(*tid),
        Object::Mutex { state, .. } => {
            let old = state.load(Ordering::Acquire);
            let owner = (old >> 32) as u32;
            old == 0 || (owner == tid && old as u32 != u32::MAX) || !exists(owner)
        }
        Object::Semaphore { count, .. } => count.load(Ordering::Acquire) != 0,
        #[cfg(target_arch = "x86_64")]
        Object::Pipe(end) => end.is_signaled(),
        _ => false,
    }
}

/// How long to sleep at most, None if the time is over.
pub(super) fn pause(start: u32, ms: u32) -> Option<u32> {
    if ms == u32::MAX {
        return Some(CHECK);
    }
    let left = ms.saturating_sub(crate::syscall::handlers::sys_uptime_ms().wrapping_sub(start));
    (left != 0).then(|| left.min(CHECK))
}

fn error(code: u32) -> u64 {
    write_user_u32(last_error_address(), code);
    FAILED
}

fn waitable(handle: u64) -> Result<Object, u32> {
    let object = lookup(handle).ok_or(6u32)?;
    #[cfg(target_arch = "x86_64")]
    if matches!(object, Object::Section(..) | Object::ProcessSnapshot(_) | Object::Power(_) | Object::VenusMemory { .. }) {
        return Err(6);
    }
    match &object {
        Object::Mailslot(_) | Object::NamedDirectory { .. } => Err(6),
        Object::Process { access, .. } | Object::Thread { access, .. } | Object::Mutex { access, .. }
        | Object::Semaphore { access, .. } | Object::Event { access, .. } if access & SYNCHRONIZE == 0 => Err(5),
        _ => Ok(object),
    }
}

pub(super) fn wait(handle: u64, ms: u32) -> u64 {
    let object = match waitable(handle) {
        Ok(object) => object,
        Err(code) => return error(code),
    };
    match object {
        Object::Event { signal, .. } if ms != 0 => wait_event(&signal, ms),
        object => wait_first(&[object], None, ms),
    }
}

/// Alone at an event, waiters are served in their order.
fn wait_event(signal: &Spinlock<Event>, ms: u32) -> u64 {
    let start = crate::syscall::handlers::sys_uptime_ms();
    let ticket = Arc::new(AtomicBool::new(false));
    if signal.lock().acquire(Some(&ticket)) {
        return 0;
    }
    let places = [Arc::as_ptr(&ticket) as usize];
    let sleeper = Sleeper::new(&places);
    while !ticket.load(Ordering::Acquire) {
        let left = pause(start, ms);
        if left.is_none() || scheduler::user_retirement_requested() {
            // A signal that came just now counts.
            return if signal.lock().cancel(&ticket) { 0 } else if left.is_none() { TIMEOUT } else { FAILED };
        }
        sleeper.sleep(left.unwrap_or(1), |_| ticket.load(Ordering::Acquire));
    }
    0
}

/// The first signaled object in this order, and its number in the result. News
/// since the given count come after the objects.
fn wait_first(objects: &[Object], news: Option<(News, u32)>, ms: u32) -> u64 {
    let start = crate::syscall::handlers::sys_uptime_ms();
    let tid = scheduler::current_tid();
    let told = || news.as_ref().is_some_and(|(news, seen)| news.count() != *seen);
    let first = || {
        objects.iter().zip(0..).find_map(|(object, i)| Some(take(object, tid)? + i))
            .or_else(|| told().then_some(objects.len() as u64))
    };
    if let Some(status) = first() {
        return status;
    }
    if ms == 0 {
        return TIMEOUT;
    }
    let places: Vec<usize> = objects.iter().map(place).filter(|&place| place != 0)
        .chain(news.as_ref().map(|(news, _)| news.place())).collect();
    let sleeper = Sleeper::new(&places);
    loop {
        sleeper.look();
        let status = first().or_else(|| {
            let left = pause(start, ms);
            if left.is_none() {
                return Some(TIMEOUT);
            }
            if scheduler::user_retirement_requested() {
                return Some(FAILED);
            }
            sleeper.sleep(left.unwrap_or(1), |exists| {
                sleeper.called() || told() || objects.iter().any(|object| signaled(object, tid, exists))
            });
            None
        });
        if let Some(status) = status {
            sleeper.pass_on();
            return status;
        }
    }
}

fn handles_at(count: u32, ptr: u64) -> Result<Vec<u64>, u32> {
    if !(1..=64).contains(&count) || ptr == 0 {
        return Err(87);
    }
    let width = if super::handles::base() == BASE32 { 4 } else { 8 };
    let raw = crate::syscall::handlers::helpers::copy_user_bytes(ptr, count as usize * width, 64 * 8).ok_or(998u32)?;
    Ok(raw.chunks_exact(width).map(|chunk| {
        let mut handle = [0; 8];
        handle[..width].copy_from_slice(chunk);
        u64::from_le_bytes(handle)
    }).collect())
}

pub(super) fn wait_any(count: u32, ptr: u64, ms: u32) -> u64 {
    let objects = handles_at(count, ptr)
        .and_then(|handles| handles.into_iter().map(waitable).collect::<Result<Vec<_>, _>>());
    match objects {
        Ok(objects) => wait_first(&objects, None, ms),
        Err(code) => error(code),
    }
}

pub(super) fn wait_all(count: u32, ptr: u64, ms: u32) -> u64 {
    let handles = match handles_at(count, ptr) {
        Ok(handles) => handles,
        Err(code) => return error(code),
    };
    let mut objects = Vec::with_capacity(handles.len());
    let mut identities = Vec::with_capacity(handles.len());
    for handle in handles {
        let object = match waitable(handle) {
            Ok(object) => object,
            Err(code) => return error(code),
        };
        let key = match &object {
            Object::Thread { tid, .. } => (0, *tid as usize),
            Object::Process { status, .. } => (1, Arc::as_ptr(status) as usize),
            #[cfg(target_arch = "x86_64")]
            Object::Pipe(end) => (2, Arc::as_ptr(end) as usize),
            Object::Event { .. } | Object::Mutex { .. } | Object::Semaphore { .. } => (3, place(&object)),
            #[cfg(target_arch = "x86_64")]
            _ => return error(6),
        };
        // Reject aliases as well as duplicate handles. Acquiring one lock
        // twice would deadlock and double-consume an auto-reset event.
        if identities.contains(&key) {
            return error(87);
        }
        identities.push(key);
        objects.push(object);
    }

    let start = crate::syscall::handlers::sys_uptime_ms();
    let tid = scheduler::current_tid();
    let places: Vec<usize> = objects.iter().map(place).filter(|&place| place != 0).collect();
    let sleeper = Sleeper::listed(&places, true);
    loop {
        if let Some(status) = take_all(&objects, tid) {
            return status;
        }
        let Some(left) = pause(start, ms) else { return TIMEOUT };
        if scheduler::user_retirement_requested() {
            return FAILED;
        }
        sleeper.sleep(left, |exists| objects.iter().all(|object| signaled(object, tid, exists)));
    }
}

/// Take all objects or none.
fn take_all(objects: &[Object], tid: u32) -> Option<u64> {
    // Process and thread completion is monotonic. Check thread liveness
    // before taking any lock, then revalidate the snapshots of mutexes.
    let mut result = 0;
    let mut mutexes = Vec::with_capacity(objects.len());
    let mut events = Vec::with_capacity(objects.len());
    let ready = objects.iter().all(|object| match object {
        Object::Thread { tid, .. } => !scheduler::thread_exists(*tid),
        Object::Process { status, .. } => status.load(Ordering::Acquire) & EXITED != 0,
        #[cfg(target_arch = "x86_64")]
        Object::Pipe(end) => end.is_signaled(),
        Object::Mutex { state, .. } => {
            let old = state.load(Ordering::Acquire);
            let owner = (old >> 32) as u32;
            let next = if old != 0 && owner == tid {
                if old as u32 == u32::MAX {
                    return false;
                }
                old + 1
            } else {
                if old != 0 {
                    if scheduler::thread_exists(owner) {
                        return false;
                    }
                    result = 0x80; // WAIT_ABANDONED_0
                }
                u64::from(tid) << 32 | 1
            };
            mutexes.push((state, old, next));
            true
        }
        _ => true,
    });
    if !ready {
        return None;
    }
    let guard = ACQUIRE.lock();
    let available = mutexes.iter().all(|(m, old, _)| m.load(Ordering::Acquire) == *old)
        && objects.iter().all(|object| match object {
            Object::Event { signal, .. } => {
                let event = signal.lock();
                let signaled = event.is_signaled();
                events.push(event);
                signaled
            }
            Object::Semaphore { count, .. } => count.load(Ordering::Acquire) > 0,
            _ => true,
        });
    if available {
        for (m, _, next) in &mutexes {
            m.store(*next, Ordering::Release);
        }
        for object in objects {
            if let Object::Semaphore { count, .. } = object {
                count.fetch_sub(1, Ordering::AcqRel);
            }
        }
        for event in &mut events {
            event.acquire(None);
        }
    }
    // Drop all event guards before restoring the IRQ state.
    events.clear();
    drop(guard);
    available.then_some(result)
}

#[cfg(feature = "kunit")]
pub(crate) mod check {
    use super::*;

    /// Two sleepers at `GATE`, one that waits for everything at it.
    static GATE: AtomicU32 = AtomicU32::new(0);
    static RESTING: AtomicU32 = AtomicU32::new(0);
    static TAKEN: AtomicU32 = AtomicU32::new(0);
    static LATE: AtomicU32 = AtomicU32::new(0);
    static GIVEN_AT: AtomicU32 = AtomicU32::new(0);
    static GONE: AtomicU32 = AtomicU32::new(0);
    const TURNS: u32 = 300;

    fn gate() -> usize {
        &GATE as *const _ as usize
    }

    fn now() -> u32 {
        crate::syscall::handlers::sys_uptime_ms()
    }

    /// Takes one at a time, as a thread at a semaphore does.
    extern "C" fn taker() {
        let places = [gate()];
        let sleeper = Sleeper::new(&places);
        while TAKEN.load(Ordering::Acquire) < TURNS {
            sleeper.look();
            if GATE.fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1)).is_ok() {
                // The look without a wake comes after CHECK milliseconds.
                if now().wrapping_sub(GIVEN_AT.load(Ordering::Acquire)) >= CHECK / 2 {
                    LATE.fetch_add(1, Ordering::Relaxed);
                }
                TAKEN.fetch_add(1, Ordering::Release);
                continue;
            }
            RESTING.fetch_add(1, Ordering::AcqRel);
            sleeper.sleep(CHECK, |_| sleeper.called() || GATE.load(Ordering::Acquire) != 0);
            RESTING.fetch_sub(1, Ordering::AcqRel);
        }
        drop(sleeper);
        GONE.fetch_add(1, Ordering::Release);
        scheduler::exit_current(0);
    }

    static TOLD: AtomicU32 = AtomicU32::new(0);

    extern "C" fn teller() {
        scheduler::sleep_until(hal::timer_current_ticks().wrapping_add(20));
        tell_thread(TOLD.load(Ordering::Acquire));
        scheduler::exit_current(0);
    }

    fn until(ms: u32, done: impl Fn() -> bool) -> bool {
        let start = now();
        while !done() {
            if now().wrapping_sub(start) > ms {
                return false;
            }
            scheduler::sleep_until(hal::timer_current_ticks().wrapping_add(1));
        }
        true
    }

    /// The names of the parts that failed.
    pub(crate) fn run() -> Result<(), &'static str> {
        let before = COUNT.load(Ordering::SeqCst);
        scheduler::spawn(taker, 100, "kunit/waits_a");
        scheduler::spawn(taker, 100, "kunit/waits_b");
        for turn in 0..TURNS {
            // Mostly while both sleep, sometimes while they lie down.
            if turn % 4 != 0 && !until(2000, || RESTING.load(Ordering::Acquire) == 2) {
                return Err("the threads sleep while there is nothing");
            }
            GIVEN_AT.store(now(), Ordering::Release);
            GATE.fetch_add(1, Ordering::AcqRel);
            wake_one(gate());
            if !until(2000, || TAKEN.load(Ordering::Acquire) == turn + 1) {
                return Err("every wake reaches somebody");
            }
        }
        wake(gate());
        if !until(2000, || GONE.load(Ordering::Acquire) == 2) {
            return Err("both threads end");
        }
        // Somebody on a loaded computer may be slow once in a while.
        if LATE.load(Ordering::Relaxed) > TURNS / 50 {
            return Err("a wake comes at once");
        }
        if COUNT.load(Ordering::SeqCst) != before {
            return Err("nobody stays on the list");
        }
        // News for this thread, before and during the wait.
        let own = scheduler::current_tid();
        let news = News::of_thread(own);
        let seen = news.count();
        if wait_first(&[], Some((News::of_thread(own), seen)), 20) != TIMEOUT {
            return Err("no news, no end of the wait");
        }
        tell_thread(own);
        if wait_first(&[], Some((News::of_thread(own), seen)), 20) != 0 {
            return Err("news before the wait count");
        }
        TOLD.store(own, Ordering::Release);
        scheduler::spawn(teller, 100, "kunit/waits_c");
        let start = now();
        if wait_first(&[], Some((News::of_thread(own), news.count())), 5000) != 0 || now().wrapping_sub(start) > 2000 {
            return Err("news end the wait");
        }
        // A thread that ends in its sleep.
        let place = [gate() + 64];
        core::mem::forget(Sleeper::new(&place));
        forget(scheduler::current_tid());
        if COUNT.load(Ordering::SeqCst) != before {
            return Err("an ended thread leaves the list");
        }
        Ok(())
    }
}
