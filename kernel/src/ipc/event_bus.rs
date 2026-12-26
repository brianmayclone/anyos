//! System and module event bus for publish/subscribe IPC.
//!
//! Two independent buses exist: the **system bus** (kernel-only emitters, e.g. process
//! lifecycle and hardware events) and the **module bus** (named channels that any process
//! can create, subscribe to, and emit events on). Each subscriber has a bounded per-sub
//! queue; oldest events are dropped when the queue is full.
//!
//! **Blocking wait support**: Subscribers can register a waiter TID. When an event is
//! emitted, blocked waiters are collected under the bus lock and woken *outside* the lock
//! via `scheduler::wake_thread()` (same pattern as pipe blocking).

use crate::sync::spinlock::Spinlock;
use alloc::collections::BTreeMap;
use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};

// ── Event type constants ──

// System events (0x0001 - 0x00FF) -- only kernel can emit
pub const EVT_DEVICE_ATTACHED: u32 = 0x0001;
pub const EVT_DEVICE_DETACHED: u32 = 0x0002;
pub const EVT_NETWORK_LINK_UP: u32 = 0x0005;
pub const EVT_NETWORK_LINK_DOWN: u32 = 0x0006;
pub const EVT_NETWORK_DHCP_DONE: u32 = 0x0007;
pub const EVT_BOOT_COMPLETE: u32 = 0x0010;
pub const EVT_PROCESS_SPAWNED: u32 = 0x0020;
/// arg1 = tid, arg2 = exit code, arg3 = ABI tag (0=anyOS, 1=Linux, 2=Windows)
pub const EVT_PROCESS_EXITED: u32 = 0x0021;
pub const EVT_RESOLUTION_CHANGED: u32 = 0x0040;
/// arg1 = monitor count
pub const EVT_MONITOR_DETECTED: u32 = 0x0041;
pub const EVT_OUT_OF_MEMORY: u32 = 0x0030;
pub const EVT_DISK_ERROR: u32 = 0x0031;
/// arg1 = disk_id, arg2 = partition_index, arg3 = mount_path_ptr (in kernel), arg4 = fs_type
pub const EVT_VOLUME_MOUNTED: u32 = 0x0032;
/// arg1 = disk_id, arg2 = partition_index
pub const EVT_VOLUME_UNMOUNTED: u32 = 0x0033;
/// arg1 = disk_id — a removable device (USB/SD) was physically ejected
pub const EVT_VOLUME_EJECTED: u32 = 0x0034;

// Module events (0x0100+) — apps can emit
pub const EVT_CUSTOM: u32 = 0x0100;
pub const EVT_DATA_READY: u32 = 0x0101;
pub const EVT_NOTIFICATION: u32 = 0x0103;
/// From the kernel, see drivers/gpu/service_fences.rs. arg1 = instance,
/// arg2 = timeline or u32::MAX if the instance is lost, arg3 and arg4 = number
pub const EVT_GPU_PROGRESS: u32 = 0x0104;

/// Maximum events queued per subscription before dropping oldest.
const MAX_QUEUE_DEPTH: usize = 512;

/// Fixed-size event payload: 5 x u32 words = 20 bytes.
///
/// `words[0]` holds the event type; `words[1..5]` carry type-specific payload data.
#[derive(Clone, Copy, Debug)]
pub struct EventData {
    pub words: [u32; 5],
}

impl EventData {
    /// Construct a new event with the given type and four payload words.
    pub fn new(event_type: u32, p1: u32, p2: u32, p3: u32, p4: u32) -> Self {
        EventData {
            words: [event_type, p1, p2, p3, p4],
        }
    }

    /// Return the event type code (first word).
    pub fn event_type(&self) -> u32 {
        self.words[0]
    }
}

// ── Subscription ──

struct Subscription {
    id: u32,
    /// Address space that reads it. Numbers of subscriptions are easy to guess.
    owner: u64,
    /// A service that takes the requests of programs, see `SERVICES`.
    service: bool,
    filter: Option<u32>, // None = all events, Some(type) = only that type
    queue: VecDeque<EventData>,
    /// Reuse storage between waits. Several threads may share a subscription.
    waiters: Vec<u32>,
    /// A window host that also sleeps for something else, see `channel_tells`.
    told: u32,
}

/// Keep the common case on the stack, without limiting broadcasts to the
/// first 32 sleepers. Wake only after the bus guard has been dropped.
#[derive(Default)]
struct WakeList {
    inline: [u32; 32],
    count: usize,
    extra: Vec<u32>,
    told: Vec<u32>,
}

impl WakeList {
    fn collect(&mut self, sub: &mut Subscription) {
        if sub.told != 0 {
            self.told.push(sub.told);
        }
        for tid in sub.waiters.drain(..) {
            if self.count < self.inline.len() {
                self.inline[self.count] = tid;
                self.count += 1;
            } else {
                self.extra.push(tid);
            }
        }
    }

    fn wake(self) {
        for tid in self.inline[..self.count].iter().chain(&self.extra) {
            crate::task::scheduler::wake_thread(*tid);
        }
        self.told.into_iter().for_each(crate::syscall::windows::waits::tell_thread);
    }
}

impl Subscription {
    fn enqueue(&mut self, event: EventData, wakes: &mut WakeList) {
        if self.queue.len() >= MAX_QUEUE_DEPTH {
            self.queue.pop_front();
        }
        self.queue.push_back(event);
        wakes.collect(self);
    }
}

fn broadcast<'a>(subs: impl Iterator<Item = &'a mut Subscription>, event: EventData) -> WakeList {
    let mut wakes = WakeList::default();
    for sub in subs {
        if sub.filter.is_none() || sub.filter == Some(event.event_type()) {
            sub.enqueue(event, &mut wakes);
        }
    }
    wakes
}

// ── System Bus ──

static SYSTEM_BUS: Spinlock<Vec<Subscription>> = Spinlock::new(Vec::new());
static NEXT_SUB_ID: AtomicU32 = AtomicU32::new(1);

/// Emit an event to the system bus (kernel-only).
///
/// Collects blocked waiter TIDs under the lock, wakes them outside
/// to avoid holding SYSTEM_BUS while acquiring SCHEDULER lock.
pub fn system_emit(event: EventData) {
    let wakes = broadcast(SYSTEM_BUS.lock().iter_mut(), event);
    wakes.wake();
    // Also wake compositor — it may be blocked on a channel subscription,
    // not the system bus, but still needs to process system events.
    crate::syscall::handlers::wake_compositor_if_blocked();
}

/// Subscribe to system events. filter=0 means all events.
/// Returns a subscription ID.
pub fn system_subscribe(filter: u32) -> u32 {
    let id = NEXT_SUB_ID.fetch_add(1, Ordering::Relaxed);
    let filter = if filter == 0 { None } else { Some(filter) };
    let mut bus = SYSTEM_BUS.lock();
    bus.push(Subscription {
        id,
        owner: 0,
        service: false,
        filter,
        queue: VecDeque::new(),
        waiters: Vec::new(),
        told: 0,
    });
    id
}

/// Poll for the next event on a system subscription.
pub fn system_poll(sub_id: u32) -> Option<EventData> {
    let mut bus = SYSTEM_BUS.lock();
    if let Some(sub) = bus.iter_mut().find(|s| s.id == sub_id) {
        sub.queue.pop_front()
    } else {
        None
    }
}

/// Unsubscribe from the system bus.
pub fn system_unsubscribe(sub_id: u32) {
    let mut bus = SYSTEM_BUS.lock();
    bus.retain(|s| s.id != sub_id);
}

// ── Module Bus ──

struct Channel {
    subs: Vec<Subscription>,
}

impl Channel {
    fn leave(&mut self, owner: u64) -> Vec<Subscription> {
        let (gone, stay) = core::mem::take(&mut self.subs).into_iter().partition(|s| s.owner == owner);
        self.subs = stay;
        gone
    }
}

static MODULE_BUS: Spinlock<BTreeMap<u32, Channel>> = Spinlock::new(BTreeMap::new());

/// DJB2 hash for channel name strings.
pub(crate) const fn djb2_hash(bytes: &[u8]) -> u32 {
    let mut hash: u32 = 5381;
    let mut i = 0;
    while i < bytes.len() {
        hash = hash.wrapping_mul(33).wrapping_add(bytes[i] as u32);
        i += 1;
    }
    hash
}

pub(crate) const COMPOSITOR: u32 = djb2_hash(b"compositor");
pub(crate) const DOCK: u32 = djb2_hash(b"dock");

/// Programs send requests to these channels, with the numbers of memory they
/// share. Only the service behind the channel gets them. What the service
/// itself sends there is for everybody.
const SERVICES: [u32; 5] =
    [COMPOSITOR, DOCK, djb2_hash(b"displayd"), djb2_hash(b"fontd"), djb2_hash(b"sessionhost")];

/// The kernel as the sender or reader.
pub(crate) const KERNEL: u64 = 0;

pub(crate) fn is_service_channel(channel_id: u32) -> bool {
    SERVICES.contains(&channel_id)
}

/// Create a named channel on the module bus.
/// Returns the channel ID (djb2 hash of name).
pub fn channel_create(name_bytes: &[u8]) -> u32 {
    let id = djb2_hash(name_bytes);
    let mut bus = MODULE_BUS.lock();
    bus.entry(id).or_insert(Channel { subs: Vec::new() });
    id
}

/// Subscribe to a module channel. filter=0 means all events. `service` is only
/// true for a program that may read the requests of others.
pub fn channel_subscribe(channel_id: u32, filter: u32, owner: u64, service: bool) -> u32 {
    let sub_id = NEXT_SUB_ID.fetch_add(1, Ordering::Relaxed);
    let filter = if filter == 0 { None } else { Some(filter) };
    let mut bus = MODULE_BUS.lock();
    // The channel can have gone with its last reader since it was created.
    {
        let channel = bus.entry(channel_id).or_insert(Channel { subs: Vec::new() });
        channel.subs.push(Subscription {
            id: sub_id,
            owner,
            service,
            filter,
            queue: VecDeque::new(),
            waiters: Vec::new(),
            told: 0,
        });
    }
    sub_id
}

/// Every event for this channel counts as news of the thread as well. The host
/// of a window waits for its program and for the desktop at the same time.
pub(crate) fn channel_tells(channel_id: u32, tid: u32) {
    if let Some(channel) = MODULE_BUS.lock().get_mut(&channel_id) {
        channel.subs.iter_mut().for_each(|sub| sub.told = tid);
    }
}

/// Emit an event to a module channel (broadcast to all matching subscribers).
///
/// Collects blocked waiter TIDs under the lock, wakes them outside
/// to avoid holding MODULE_BUS while acquiring SCHEDULER lock.
pub fn channel_emit(channel_id: u32, sender: u64, event: EventData) {
    let wakes = {
        let mut bus = MODULE_BUS.lock();
        let Some(channel) = bus.get_mut(&channel_id) else {
            return;
        };
        let request = sender != KERNEL
            && is_service_channel(channel_id)
            && !channel.subs.iter().any(|s| s.service && s.owner == sender);
        broadcast(channel.subs.iter_mut().filter(|s| s.service || !request), event)
    };
    wakes.wake();
}

/// Emit an event to a specific subscriber on a module channel (unicast).
///
/// Used by the compositor to deliver window events only to the owning app,
/// preventing other apps from receiving keyboard/mouse events for windows
/// they don't own.
pub fn channel_emit_to(channel_id: u32, target_sub_id: u32, event: EventData) {
    let mut wakes = WakeList::default();
    {
        let mut bus = MODULE_BUS.lock();
        if let Some(sub) = bus
            .get_mut(&channel_id)
            .and_then(|ch| ch.subs.iter_mut().find(|s| s.id == target_sub_id))
        {
            sub.enqueue(event, &mut wakes);
        }
    }
    wakes.wake();
}

/// Poll for the next event on a module channel subscription.
pub fn channel_poll(channel_id: u32, sub_id: u32, owner: u64) -> Option<EventData> {
    let mut bus = MODULE_BUS.lock();
    if let Some(channel) = bus.get_mut(&channel_id) {
        if let Some(sub) = channel.subs.iter_mut().find(|s| s.id == sub_id && s.owner == owner) {
            return sub.queue.pop_front();
        }
    }
    None
}

/// Unsubscribe from a module channel.
pub fn channel_unsubscribe(channel_id: u32, sub_id: u32, owner: u64) {
    let removed = {
        let mut bus = MODULE_BUS.lock();
        let Some(ch) = bus.get_mut(&channel_id) else {
            return;
        };
        let Some(index) = ch.subs.iter().position(|s| s.id == sub_id && s.owner == owner) else {
            return;
        };
        ch.subs.remove(index)
    };
    for tid in removed.waiters {
        crate::task::scheduler::wake_thread(tid);
    }
}

/// Leave a module channel for good. It ends with its last reader. Release
/// potentially large queues and notify waiting clients outside the critical
/// section.
pub fn channel_destroy(channel_id: u32, owner: u64) {
    let gone = {
        let mut bus = MODULE_BUS.lock();
        let Some(channel) = bus.get_mut(&channel_id) else {
            return;
        };
        let gone = channel.leave(owner);
        if channel.subs.is_empty() {
            bus.remove(&channel_id);
        }
        gone
    };
    for sub in gone {
        for tid in sub.waiters {
            crate::task::scheduler::wake_thread(tid);
        }
    }
}

/// The address space ended, and its number can be used again.
pub(crate) fn space_ended(owner: u64) {
    let mut gone = Vec::new();
    MODULE_BUS.lock().retain(|_, channel| {
        if channel.subs.iter().any(|s| s.owner == owner) {
            gone.push(channel.leave(owner));
        }
        !channel.subs.is_empty()
    });
}

/// Lock-free check if SYSTEM_BUS or MODULE_BUS lock is currently held.
pub fn is_any_bus_locked() -> bool {
    SYSTEM_BUS.is_locked() || MODULE_BUS.is_locked()
}

// ── Blocking wait helpers ──

pub enum WaitStatus {
    Ready,
    Unavailable,
    Blocked,
}

/// Check readiness, register and mark the thread blocked under one lock.
/// Emitters collect the waiter under that same lock before waking it. This
/// closes the gap where a wake of a still-running thread would be lost.
pub fn channel_register_waiter_and_block(
    channel_id: u32,
    sub_id: u32,
    owner: u64,
    tid: u32,
    wake_at: u32,
) -> WaitStatus {
    let mut bus = MODULE_BUS.lock();
    let Some(sub) = bus
        .get_mut(&channel_id)
        .and_then(|ch| ch.subs.iter_mut().find(|s| s.id == sub_id && s.owner == owner))
    else {
        return WaitStatus::Unavailable;
    };
    if !sub.queue.is_empty() {
        return WaitStatus::Ready;
    }
    if !sub.waiters.contains(&tid) {
        sub.waiters.push(tid);
    }
    crate::task::scheduler::prepare_to_block_until(wake_at);
    WaitStatus::Blocked
}

/// Timeouts and spurious wakes may leave a registration in place. Remove
/// only this waiter and check readiness without reacquiring the lock.
pub fn channel_finish_wait(channel_id: u32, sub_id: u32, owner: u64, tid: u32) -> bool {
    let mut bus = MODULE_BUS.lock();
    let Some(sub) = bus
        .get_mut(&channel_id)
        .and_then(|ch| ch.subs.iter_mut().find(|s| s.id == sub_id && s.owner == owner))
    else {
        return false;
    };
    if let Some(i) = sub.waiters.iter().position(|&id| id == tid) {
        sub.waiters.swap_remove(i);
    }
    !sub.queue.is_empty()
}

/// Non-blocking check if a channel subscription has queued events.
pub fn channel_has_events(channel_id: u32, sub_id: u32, owner: u64) -> bool {
    let bus = MODULE_BUS.lock();
    if let Some(channel) = bus.get(&channel_id) {
        if let Some(sub) = channel.subs.iter().find(|s| s.id == sub_id && s.owner == owner) {
            return !sub.queue.is_empty();
        }
    }
    false
}
