//! Waiting for descriptors. If every one of them can wake the thread, it
//! sleeps until something happens. Otherwise it sleeps for one tick and looks
//! again. Input of TCP connections wakes it before that tick. Without that,
//! each question to a program on the same computer costs a tick.
use super::*;
use crate::{
    arch::hal::timer_current_ticks,
    fs::fd_table::FdKind,
    ipc::watch::{Source, Waiter},
    net::tcp,
};

const POLLIN: i16 = 1;
const POLLOUT: i16 = 4;
/// More connections than this wait for the tick.
const MOST: usize = 16;
/// An adapter can begin to announce its frames. After so many ticks, register again.
const REGISTER_AGAIN: u32 = 128;
const MOST_TIMERS: usize = 16;
/// A safety net, in case a source forgets to wake.
const LONGEST_MS: u64 = 100;

#[derive(Default)]
pub(super) struct DataWait {
    connections: [u32; MOST],
    count: usize,
    raced: bool,
    waiter: Waiter,
    timers: Vec<u32>,
    /// What the caller added, and the epoll instance that it waits for.
    list: Vec<(FdKind, i16)>,
    instance: Option<u32>,
    /// The sources have to be found again after a wake: another thread can
    /// change the content of an epoll instance or connect a socket.
    changes: bool,
    /// The signalfds of the list. Each can get other signals at any time.
    signals: Vec<u32>,
    /// Whether adapters announced their frames, if the list has a socket for
    /// which that matters
    announced: Option<bool>,
    /// The last sleep ended at once because of a signal.
    signalled: bool,
    /// Every descriptor of the list can wake the thread.
    all_wake: bool,
    /// Sleeps for a tick since the last registration.
    ticks: u32,
    /// Registered after the last look, so another look has to come first.
    fresh: bool,
}

impl DataWait {
    /// Start a new list, without forgetting that the last look was in vain.
    /// The caller adds everything that it waits for.
    pub(super) fn begin(&mut self) {
        self.count = 0;
        self.ticks = 0;
        self.waiter.clear();
        self.timers.clear();
        self.list.clear();
        self.instance = None;
        self.changes = false;
        self.signals.clear();
        self.announced = None;
        self.all_wake = true;
        self.fresh = true;
    }

    pub(super) fn add(&mut self, kind: FdKind, events: i16) {
        if self.list.try_reserve(1).is_ok() {
            self.list.push((kind, events));
        } else {
            self.all_wake = false;
        }
        if !self.register(kind, events, 0) {
            self.all_wake = false;
        }
    }

    /// The list of an epoll instance itself. Another thread can change it.
    pub(super) fn add_instance(&mut self, id: u32) {
        self.instance = Some(id);
        self.all_wake &= self.waiter.add(Source::Event(id));
    }

    /// Whether exactly these descriptors are registered.
    pub(super) fn covers(&self, list: impl Iterator<Item = (FdKind, i16)>) -> bool {
        self.instance.is_some() && self.list.iter().copied().eq(list)
    }

    /// A socket gets its connection later than its place in the list.
    fn find_connections(&mut self) {
        self.count = 0;
        for i in 0..self.list.len() {
            if let (FdKind::LinuxSocket { socket_id }, events) = self.list[i] {
                if events & POLLIN != 0 && self.count < MOST {
                    self.add_connection(socket::connection(socket_id));
                }
            }
        }
    }

    /// Register everything again. The next look of the caller comes later.
    fn refresh(&mut self) {
        let list = core::mem::take(&mut self.list);
        let instance = self.instance;
        self.begin();
        for &(kind, events) in &list {
            self.add(kind, events);
        }
        if let Some(id) = instance {
            self.add_instance(id);
        }
        self.fresh = false;
    }

    /// False if a change of this descriptor would not wake the thread.
    fn register(&mut self, kind: FdKind, events: i16, depth: u8) -> bool {
        match kind {
            FdKind::PipeRead { pipe_id } => self.waiter.add(Source::Data(pipe_id)),
            FdKind::PipeWrite { pipe_id } => self.waiter.add(Source::Room(pipe_id)),
            FdKind::PipeReadWrite { pipe_id } => {
                self.waiter.add(Source::Data(pipe_id)) && self.waiter.add(Source::Room(pipe_id))
            }
            FdKind::LinuxEvent { id } => self.waiter.add(Source::Event(id)) && match event::kind(id) {
                event::Kind::Notifies => true,
                event::Kind::Signals(_) => {
                    let room = self.signals.try_reserve(1).is_ok();
                    if room {
                        self.signals.push(id);
                    }
                    room
                }
                event::Kind::Timer => {
                    let room = self.timers.len() < MOST_TIMERS && self.timers.try_reserve(1).is_ok();
                    if room {
                        self.timers.push(id);
                    }
                    room
                }
                event::Kind::Polled => false,
                event::Kind::Epoll(watches) => {
                    self.changes = true;
                    depth < 2 && watches.iter().all(|&(kind, events)| self.register(kind, events, depth + 1))
                }
                event::Kind::Gone => false,
            },
            FdKind::LinuxSocket { socket_id } => match self.socket_wakes(socket_id) {
                // The end of the other side always counts, room only on demand.
                Some(socket::Wakes::Pair { rx, tx }) => {
                    self.waiter.add(Source::Data(rx))
                        && (events & POLLOUT == 0 || self.waiter.add(Source::Room(tx)))
                }
                Some(socket::Wakes::Listener(token)) => self.waiter.add(Source::Listener(token)),
                Some(socket::Wakes::Inet(source, becomes)) => {
                    self.changes |= becomes;
                    source.is_none_or(|source| self.waiter.add(source))
                }
                None => false,
            },
            _ => false,
        }
    }

    /// What wakes for this socket, which can become another kind at any time.
    /// So a change is registered first, and only what is read after that counts.
    fn socket_wakes(&mut self, socket_id: u32) -> Option<socket::Wakes> {
        let wakes = socket::wakes(socket_id, &mut self.announced)?;
        let socket::Wakes::Inet(_, becomes) = wakes else { return Some(wakes) };
        if !self.waiter.add(Source::Socket(socket_id)) {
            return None;
        }
        if becomes { socket::wakes(socket_id, &mut self.announced) } else { Some(wakes) }
    }

    pub(super) fn add_connection(&mut self, connection: Option<u32>) {
        if let (Some(id), Some(slot)) = (connection, self.connections.get_mut(self.count)) {
            *slot = id;
            self.count += 1;
        }
    }

    /// Call it after a look at the descriptors that found nothing. `left` is
    /// the rest of the caller's time in ticks. It may return early.
    pub(super) fn sleep(&mut self, left: Option<u32>) {
        if self.all_wake && crate::arch::hal::interrupts_enabled() {
            if !core::mem::take(&mut self.fresh) {
                let until = timer_current_ticks().wrapping_add(self.longest(left));
                let slept = self.waiter.sleep_with_signals(until, self.signals());
                // The caller has seen this signal and does not want it now,
                // such as an edge-triggered one that nobody has read.
                if !slept && core::mem::replace(&mut self.signalled, true) {
                    crate::net::wait_for_poll_progress();
                } else if slept {
                    self.signalled = false;
                }
                if self.outdated() {
                    self.refresh();
                }
            }
            return;
        }
        // Those that can wake the thread do so during the tick too.
        if self.waiter.changed() {
            if self.outdated() {
                self.refresh();
            }
            return;
        }
        if !self.list.is_empty() {
            self.ticks += 1;
            if self.ticks > REGISTER_AGAIN {
                self.refresh();
            }
            self.find_connections();
        }
        let ids = &self.connections[..self.count];
        if !ids.is_empty()
            && crate::arch::hal::interrupts_enabled()
            && tcp::wait_readable(ids, timer_current_ticks().wrapping_add(1))
        {
            self.raced = false;
            return;
        }
        // Data came after the look: look again. But only once, since a
        // connection that ended or is gone would keep the processor busy.
        if ids.is_empty() || core::mem::replace(&mut self.raced, true) {
            crate::net::wait_for_poll_progress();
        }
    }

    fn signals(&self) -> u64 {
        self.signals.iter().fold(0, |set, &id| set | match event::kind(id) {
            event::Kind::Signals(more) => more,
            _ => 0,
        })
    }

    /// Whether the sources have to be found again.
    fn outdated(&self) -> bool {
        self.changes || self.announced.is_some_and(|then| then != crate::net::worker::wakes())
    }

    fn longest(&self, left: Option<u32>) -> u32 {
        let mut ticks = io::ms_to_ticks(LONGEST_MS);
        for &id in &self.timers {
            ticks = ticks.min(event::timer_ticks(id).unwrap_or(ticks));
        }
        ticks.min(left.unwrap_or(ticks)).max(1)
    }
}

/// Sleep in a call that waits for one source only. `add` and a look at the
/// source come before.
pub(super) fn sleep_for(waiter: &Waiter, registered: bool, ticks: Option<u32>) {
    if registered && crate::arch::hal::interrupts_enabled() {
        let most = io::ms_to_ticks(LONGEST_MS);
        waiter.sleep(timer_current_ticks().wrapping_add(ticks.unwrap_or(most).clamp(1, most)));
    } else {
        crate::net::wait_for_poll_progress();
    }
}
