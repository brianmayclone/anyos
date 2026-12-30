//! Anonymous (POSIX) pipes for inter-process communication.
//!
//! Each pipe has a 4 KiB circular buffer, separate read/write reference counts,
//! and a list of blocked reader/writer TIDs for blocking I/O.
//!
//! **SMP safety:**
//! - All operations go through the `PIPES` Spinlock.
//! - Blocking publishes the waiter and marks the thread `Blocked` while holding
//!   `PIPES`, matching the TCP receive path's missed-wakeup fix.
//! - Never hold the lock during `serial_println!` or `schedule()`.

use super::watch::{notify, Source};
use crate::sync::spinlock::Spinlock;
use alloc::{boxed::Box, collections::VecDeque, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

/// Shared by native pipes, Linux pipes and Unix sockets. A connected socket
/// pair needs two of them. Only live pipes own a buffer.
const MAX_PIPES: usize = 8192;
/// Pipes that programs with very many descriptors leave to the others
const KEPT_FREE: usize = 2048;
/// Changes only under the lock of `PIPES`
static LIVE: AtomicUsize = AtomicUsize::new(0);
/// Bound the ancillary graph walk independently of the pipe table.
const MAX_RIGHTS_VISITS: usize = 64;

/// Largest write that a pipe takes whole, and the capacity of a native pipe.
pub const PIPE_BUF_SIZE: usize = 4096;

/// Capacity of a Linux pipe. With a single page both ends would switch
/// contexts for every 4 KiB, which made unpacking an archive very slow.
pub(crate) const LINUX_CAPACITY: usize = 64 * 1024;
/// The limit of F_SETPIPE_SZ for users under Linux.
const LINUX_CAPACITY_MAX: usize = 1024 * 1024;

/// Local socket records carry an entire IPC request including launch arguments.
/// Keep the queue bounded and each length representable in PacketInfo::len.
pub(crate) const UNIX_PACKET_MAX: usize = 16 * 1024;
const _: () = assert!(UNIX_PACKET_MAX <= u16::MAX as usize);

/// What waits for the reader of a packet socket. A packet goes completely or
/// not at all, so there is room for others only while the largest one fits.
const UNIX_PACKET_QUEUE: usize = 4 * UNIX_PACKET_MAX;

/// Maximum blocked TIDs per side (readers or writers).
const MAX_BLOCKED: usize = 64;

// End the generation on slot zero. Thus LAST_ID -> 1 advances exactly
// one slot even when MAX_PIPES does not divide 2^32.
const LAST_ID: u32 = u32::MAX - u32::MAX % MAX_PIPES as u32;
static NEXT_PIPE_ID: AtomicU32 = AtomicU32::new(1);

const fn successor(id: u32) -> u32 {
    if id == LAST_ID { 1 } else { id + 1 }
}

const _: () = {
    assert!(LAST_ID % MAX_PIPES as u32 == 0);
    assert!(successor(LAST_ID) == 1);
};

/// Packet metadata moves under the same lock as its payload. The sender
/// is captured by the syscall layer, never supplied by user memory.
#[derive(Default)]
pub struct PacketInfo {
    pub(crate) rights: Option<alloc::boxed::Box<crate::syscall::linux::Rights>>,
    pub pid: u32,
    pub uid: u16,
    pub gid: u16,
    pub len: u16,
    /// The Unix address of the socket that sent a datagram.
    pub(crate) from: Option<Arc<[u8]>>,
}
const MAX_PACKETS: usize = 512;

/// Named pipes retain their inode metadata even after the name is unlinked.
#[derive(Clone)]
pub(crate) struct FifoInfo {
    pub ino: u32,
    pub owner: Arc<Spinlock<(u32, u32)>>,
    pub mode: u32,
}

struct Fifo {
    info: FifoInfo,
    read_opens: u32,
    write_opens: u32,
}

/// Keep named endpoint metadata out of the hot pipe table. A socket
/// direction shares its destination address with the listener and keeps
/// it alive until both ends of this direction have been closed.
enum Endpoint {
    Fifo(Fifo),
    Anonymous(FifoInfo),
    Destination(Arc<[u8]>),
}

/// A single anonymous pipe.
struct AnonPipe {
    id: u32,
    endpoint: Option<Box<Endpoint>>,
    buffer: VecDeque<u8>,
    capacity: usize,
    // Edge-triggered clients can drain and refill a queue between polls.
    // Observe these generations under the buffer lock along with readiness.
    reads: u32,
    writes: u32,
    stream: bool,
    /// One direction of a Unix socket pair. A half-close leaves the
    /// queue and descriptor ownership intact until their normal close.
    shutdown: bool,
    /// Capture the sender of plain stream writes when SO_PASSCRED is set.
    passcred: bool,
    /// Datagram sockets: the queue of the partner, the only one that may send.
    only_sender: u32,
    /// SOCK_SEQPACKET and packet pipes. Protect boundaries with the data.
    packets: Option<VecDeque<PacketInfo>>,
    /// Unix stream rights travel with the first byte of a sendmsg. Here
    /// len is the byte offset of that byte relative to the queue head.
    stream_rights: VecDeque<PacketInfo>,
    /// Number of open read-end FDs referencing this pipe.
    read_refs: u32,
    /// Number of open write-end FDs referencing this pipe.
    write_refs: u32,
    /// TIDs blocked waiting to read (pipe was empty).
    blocked_readers: Vec<u32>,
    blocked_reader_count: usize,
    #[cfg(feature = "kunit")]
    read_wait: ReadWait,
    /// TIDs blocked waiting to write (pipe was full).
    blocked_writers: Vec<u32>,
    blocked_writer_count: usize,
}

/// Everything but a pointer exists only for live pipes.
const _: () = assert!(core::mem::size_of::<[Option<Box<AnonPipe>>; MAX_PIPES]>() <= 64 * 1024);
static PIPES: Spinlock<[Option<Box<AnonPipe>>; MAX_PIPES]> = Spinlock::new([const { None }; MAX_PIPES]);

/// Create a new anonymous pipe. Returns the pipe_id (>0), or 0 on failure (table full).
pub fn create() -> u32 {
    allocate(false, false, PIPE_BUF_SIZE, None)
}

/// Linux packet pipes keep one length per write. A read consumes a single
/// record, including any bytes beyond the reader's buffer. Reuse the
/// bounded packet queue without enabling Unix socket ancillary data.
pub(crate) fn create_linux_pipe(packet: bool, info: FifoInfo) -> u32 {
    let capacity = LINUX_CAPACITY;
    allocate(packet, false, capacity, Some(Box::new(Endpoint::Anonymous(info))))
}

pub(crate) fn packet_mode(id: u32) -> bool {
    find_pipe(&mut PIPES.lock(), id).is_some_and(|p| p.packets.is_some())
}

/// Unix stream sockets accept short writes, whereas pipes must preserve
/// atomic writes of up to PIPE_BUF_SIZE and seqpacket preserves boundaries.
pub(crate) fn create_socket(packet: bool) -> u32 {
    allocate(packet, !packet, if packet { UNIX_PACKET_QUEUE } else { STREAM_CAPACITY }, None)
}

/// A display server can send an entire row burst without a wakeup per
/// page. Keep stream-rights byte offsets representable as u16.
const STREAM_CAPACITY: usize = 60 * 1024;

pub(crate) fn create_addressed_socket(address: Arc<[u8]>, packet: bool) -> u32 {
    let capacity = if packet { UNIX_PACKET_QUEUE } else { STREAM_CAPACITY };
    allocate(packet, !packet, capacity, Some(Box::new(Endpoint::Destination(address))))
}

pub(crate) fn destination(id: u32) -> Option<Arc<[u8]>> {
    let mut guard = PIPES.lock();
    match find_pipe(&mut guard, id)?.endpoint.as_deref()? {
        Endpoint::Destination(address) => Some(address.clone()),
        Endpoint::Fifo(_) | Endpoint::Anonymous(_) => None,
    }
}

fn allocate(packet: bool, stream: bool, capacity: usize, endpoint: Option<Box<Endpoint>>) -> u32 {
    // Allocate before taking PIPES. A failed reservation releases the
    // other buffers and follows the same error path as a full table.
    let mut buffer = VecDeque::new();
    let mut packets = VecDeque::new();
    let mut readers = Vec::new();
    let mut writers = Vec::new();
    // Most pipes never hold much. The buffer grows when a write needs it.
    if buffer.try_reserve_exact(capacity.min(PIPE_BUF_SIZE)).is_err()
        || (packet && packets.try_reserve_exact(MAX_PACKETS).is_err())
        || readers.try_reserve_exact(MAX_BLOCKED).is_err()
        || writers.try_reserve_exact(MAX_BLOCKED).is_err()
    {
        return 0;
    }
    readers.resize(MAX_BLOCKED, 0);
    writers.resize(MAX_BLOCKED, 0);
    let mut pipe = Box::new(AnonPipe {
        id: 0,
        endpoint,
        buffer,
        capacity,
        reads: 0,
        writes: 0,
        stream,
        passcred: false,
        only_sender: 0,
        packets: packet.then_some(packets),
        stream_rights: VecDeque::new(),
        shutdown: false,
        read_refs: 1,
        write_refs: 1,
        blocked_readers: readers,
        blocked_reader_count: 0,
        #[cfg(feature = "kunit")]
        read_wait: ReadWait::default(),
        blocked_writers: writers,
        blocked_writer_count: 0,
    });
    let many = crate::task::scheduler::current_fd_many();
    let mut guard = PIPES.lock();
    if many && LIVE.load(Ordering::Relaxed) >= MAX_PIPES - KEPT_FREE {
        drop(guard);
        return 0;
    }
    // ID encodes the slot, but the complete ID must still match. A stale
    // descriptor never addresses a later occupant of the same slot.
    // PIPES serializes allocation. Only publish the next generation on
    // success, including when a full table would otherwise burn IDs.
    let mut id = NEXT_PIPE_ID.load(Ordering::Relaxed);
    for _ in 0..MAX_PIPES {
        let slot = &mut guard[id as usize % MAX_PIPES];
        if slot.is_none() {
            pipe.id = id;
            *slot = Some(pipe);
            LIVE.fetch_add(1, Ordering::Relaxed);
            NEXT_PIPE_ID.store(successor(id), Ordering::Relaxed);
            return id;
        }
        id = successor(id);
    }
    // Release the buffers without the lock.
    drop(guard);
    0
}

pub(crate) enum FifoError {
    NoReader,
    Full,
}

/// Caller serializes opens of a given name. An idle FIFO consumes no pipe
/// slots. On last close both the buffered data and this generation disappear.
/// The returned epoch lets a blocking open observe a short-lived peer.
pub(crate) fn open_fifo(
    previous: u32,
    info: FifoInfo,
    read: bool,
    write: bool,
    nonblock: bool,
) -> Result<(u32, Option<u32>), FifoError> {
    if previous != 0 {
        let mut guard = PIPES.lock();
        if let Some(pipe) = find_pipe(&mut guard, previous) {
            let fifo = match pipe.endpoint.as_deref_mut() {
                Some(Endpoint::Fifo(f)) if f.info.ino == info.ino => Some(f),
                _ => None,
            };
            if let Some(fifo) = fifo {
                if nonblock && !read && pipe.read_refs == 0 {
                    return Err(FifoError::NoReader);
                }
                let mut wake = [0; MAX_BLOCKED];
                let n = if read && pipe.read_refs == 0 {
                    drain_waiters(&mut pipe.blocked_writers, &mut pipe.blocked_writer_count, &mut wake)
                } else if write && pipe.write_refs == 0 {
                    drain_waiters(&mut pipe.blocked_readers, &mut pipe.blocked_reader_count, &mut wake)
                } else {
                    0
                };
                pipe.read_refs += u32::from(read);
                pipe.write_refs += u32::from(write);
                fifo.read_opens = fifo.read_opens.wrapping_add(u32::from(read));
                fifo.write_opens = fifo.write_opens.wrapping_add(u32::from(write));
                let wait = if nonblock {
                    None
                } else if pipe.read_refs == 0 {
                    Some(fifo.read_opens)
                } else if pipe.write_refs == 0 {
                    Some(fifo.write_opens)
                } else {
                    None
                };
                drop(guard);
                for &tid in &wake[..n] {
                    crate::task::scheduler::wake_thread(tid);
                }
                notify(Source::Data(previous));
                notify(Source::Room(previous));
                return Ok((previous, wait));
            }
        }
    }
    if nonblock && !read {
        return Err(FifoError::NoReader);
    }
    let fifo = Box::new(Endpoint::Fifo(Fifo {
        info,
        read_opens: u32::from(read),
        write_opens: u32::from(write),
    }));
    let id = allocate(false, false, LINUX_CAPACITY, None);
    let mut guard = PIPES.lock();
    let pipe = find_pipe(&mut guard, id).ok_or(FifoError::Full)?;
    pipe.read_refs = u32::from(read);
    pipe.write_refs = u32::from(write);
    pipe.endpoint = Some(fifo);
    Ok((id, (!nonblock && read != write).then_some(0)))
}

/// Wait on the same queue as ordinary reads or writes. Compare the peer
/// generation before sleeping, so an open followed by close still pairs.
pub(crate) fn wait_fifo_peer(id: u32, read: bool, epoch: u32) -> bool {
    use crate::task::scheduler;
    let tid = scheduler::current_tid();
    loop {
        let mut guard = PIPES.lock();
        let Some(pipe) = find_pipe(&mut guard, id) else { return false };
        let Some(Endpoint::Fifo(fifo)) = pipe.endpoint.as_deref() else { return false };
        let arrived = (if read { fifo.write_opens } else { fifo.read_opens }) != epoch;
        let (waiters, count) = if read {
            (&mut pipe.blocked_readers, &mut pipe.blocked_reader_count)
        } else {
            (&mut pipe.blocked_writers, &mut pipe.blocked_writer_count)
        };
        if arrived || scheduler::current_signal_interrupts_io() {
            remove_waiter(waiters, count, tid);
            return arrived;
        }
        let queued = add_waiter(waiters, count, tid);
        let now = crate::arch::hal::timer_current_ticks();
        scheduler::prepare_to_block_until(now.wrapping_add(if queued { 100 } else { 1 }));
        drop(guard);
        scheduler::schedule();
    }
}

/// Which thread sleeps in `wait_readable` for which pipe, as `tid << 32 | id`.
/// A thread that is stopped from outside cannot leave the list by itself, and
/// nobody wants to search all pipes for it. Set only under the lock of `PIPES`.
static SLEEPERS: [AtomicU64; MAX_BLOCKED] = [const { AtomicU64::new(0) }; MAX_BLOCKED];

fn note_sleeper(tid: u32, id: u32) -> bool {
    // It may sleep again after a wake that was not for it. Never two notes.
    forget_sleeper(tid);
    let free = SLEEPERS.iter().find(|slot| slot.load(Ordering::Relaxed) == 0);
    free.map(|slot| slot.store(u64::from(tid) << 32 | u64::from(id), Ordering::Release)).is_some()
}

/// The pipe that this thread has slept for.
fn forget_sleeper(tid: u32) -> Option<u32> {
    let slot = SLEEPERS.iter().find(|slot| slot.load(Ordering::Acquire) >> 32 == u64::from(tid))?;
    Some(slot.swap(0, Ordering::AcqRel) as u32)
}

/// The thread has ended and does not run any more.
pub(crate) fn cancel_wait(tid: u32) {
    if tid == 0 || !SLEEPERS.iter().any(|slot| slot.load(Ordering::Acquire) >> 32 == u64::from(tid)) {
        return;
    }
    let mut guard = PIPES.lock();
    if let Some(pipe) = forget_sleeper(tid).and_then(|id| find_pipe(&mut guard, id)) {
        remove_waiter(&mut pipe.blocked_readers, &mut pipe.blocked_reader_count, tid);
    }
}

/// Sleep until there is something to read or nothing can come any more, at
/// most until a tick. `Some(true)` for either of them, `Some(false)` after the
/// time, `None` when a signal or the end of the thread came first. Any number
/// of threads may wait: whoever writes wakes them all.
pub(crate) fn wait_readable(id: u32, until: u32) -> Option<bool> {
    use crate::{arch::hal, task::scheduler};
    let tid = scheduler::current_tid();
    loop {
        let mut guard = PIPES.lock();
        let Some(pipe) = find_pipe(&mut guard, id) else {
            forget_sleeper(tid);
            return Some(true);
        };
        let ready = !pipe.buffer.is_empty() || pipe.packets.as_ref().is_some_and(|p| !p.is_empty())
            || pipe.write_refs == 0 || pipe.shutdown;
        let now = hal::timer_current_ticks();
        let left = until.wrapping_sub(now) as i32;
        let interrupted = scheduler::current_signal_interrupts_io();
        if ready || left <= 0 || interrupted {
            remove_waiter(&mut pipe.blocked_readers, &mut pipe.blocked_reader_count, tid);
            forget_sleeper(tid);
            return if ready { Some(true) } else if interrupted { None } else { Some(false) };
        }
        // Registered and asleep before a writer gets the lock, so its wake
        // cannot be lost. Without a place in the list, look at every tick.
        #[cfg(feature = "kunit")]
        { pipe.read_wait.attempted = true; }
        let queued = note_sleeper(tid, id) && add_waiter(&mut pipe.blocked_readers, &mut pipe.blocked_reader_count, tid);
        #[cfg(feature = "kunit")]
        { pipe.read_wait.queued |= queued; }
        if scheduler::arm_signal_sleep(Some(if queued { until } else { now.wrapping_add(1) })) {
            remove_waiter(&mut pipe.blocked_readers, &mut pipe.blocked_reader_count, tid);
            forget_sleeper(tid);
            return None;
        }
        #[cfg(feature = "kunit")]
        { pipe.read_wait.armed = true; }
        drop(guard);
        scheduler::schedule();
        scheduler::arm_signal_sleep(None);
    }
}

/// Sticky for this channel, even after the waiter removes itself.
#[cfg(feature = "kunit")]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ReadWait {
    pub(crate) attempted: bool,
    pub(crate) queued: bool,
    pub(crate) armed: bool,
}

#[cfg(feature = "kunit")]
pub(crate) fn read_wait(id: u32) -> Option<ReadWait> {
    find_pipe(&mut PIPES.lock(), id).map(|p| p.read_wait)
}

#[cfg(feature = "kunit")]
pub(crate) fn sleepers() -> usize {
    SLEEPERS.iter().filter(|slot| slot.load(Ordering::Acquire) != 0).count()
}

#[cfg(feature = "kunit")]
pub(crate) fn waiting_readers(id: u32) -> usize {
    find_pipe(&mut PIPES.lock(), id).map_or(0, |pipe| pipe.blocked_reader_count)
}

pub(crate) fn fifo_info(id: u32) -> Option<FifoInfo> {
    let mut guard = PIPES.lock();
    match find_pipe(&mut guard, id)?.endpoint.as_deref()? {
        Endpoint::Fifo(fifo) => Some(fifo.info.clone()),
        Endpoint::Anonymous(info) => Some(info.clone()),
        Endpoint::Destination(_) => None,
    }
}

/// Retain live ends only. A concurrent last close must not be undone by a
/// late duplication. Duplex references are all-or-nothing under one lock.
pub(crate) fn try_retain(pipe_id: u32, read: bool, write: bool) -> bool {
    let mut guard = PIPES.lock();
    let Some(pipe) = find_pipe(&mut guard, pipe_id) else { return false; };
    if (read && matches!(pipe.read_refs, 0 | u32::MAX))
        || (write && matches!(pipe.write_refs, 0 | u32::MAX))
    {
        return false;
    }
    pipe.read_refs += u32::from(read);
    pipe.write_refs += u32::from(write);
    true
}

pub fn incref_duplex(pipe_id: u32) {
    try_retain(pipe_id, true, true);
}

pub fn decref_duplex(pipe_id: u32) {
    decref_read(pipe_id);
    decref_write(pipe_id);
}

/// Increment the read-end reference count (for fork/dup).
pub fn incref_read(pipe_id: u32) {
    try_retain(pipe_id, true, false);
}

/// Increment the write-end reference count (for fork/dup).
pub fn incref_write(pipe_id: u32) {
    try_retain(pipe_id, false, true);
}

/// Decrement the read-end reference count.
/// If read_refs drops to 0, wake all blocked writers (they'll get EPIPE).
/// If both refs are 0, destroy the pipe.
pub fn decref_read(pipe_id: u32) {
    let mut writers_to_wake: [u32; MAX_BLOCKED] = [0; MAX_BLOCKED];
    let mut wake_count = 0;
    // Dropping queued rights may close another pipe. Never do so under PIPES.
    let mut retired = None;

    {
        let mut guard = PIPES.lock();
        let slot = find_pipe_slot(&mut guard, pipe_id);
        if let Some(Some(pipe)) = slot {
            if pipe.read_refs > 0 {
                pipe.read_refs -= 1;
            }
            if pipe.read_refs == 0 {
                // No more readers — wake blocked writers so they see EPIPE
                wake_count = drain_waiters(
                    &mut pipe.blocked_writers,
                    &mut pipe.blocked_writer_count,
                    &mut writers_to_wake,
                );
            }
            if pipe.read_refs == 0 && pipe.write_refs == 0 {
                LIVE.fetch_sub(1, Ordering::Relaxed);
                retired = slot.unwrap().take(); // SAFETY: slot is Some from the if-let
            }
        }
    }

    // Wake outside the lock
    drop(retired);
    for i in 0..wake_count {
        crate::task::scheduler::wake_thread(writers_to_wake[i]);
    }
    notify(Source::Room(pipe_id));
}

/// Shut down a single AF_UNIX direction for every alias of the socket.
/// Readers drain the queued data before EOF. A blocked writer must be
/// woken too, even if the buffer is full and the descriptors stay open.
pub(crate) fn shutdown_channel(id: u32) {
    let mut readers = [0; MAX_BLOCKED];
    let mut writers = [0; MAX_BLOCKED];
    let (nr, nw) = {
        let mut guard = PIPES.lock();
        let Some(pipe) = find_pipe(&mut guard, id) else { return; };
        if pipe.shutdown { return; }
        pipe.shutdown = true;
        pipe.reads = pipe.reads.wrapping_add(1);
        pipe.writes = pipe.writes.wrapping_add(1);
        let nr = drain_waiters(&mut pipe.blocked_readers, &mut pipe.blocked_reader_count, &mut readers);
        let nw = drain_waiters(&mut pipe.blocked_writers, &mut pipe.blocked_writer_count, &mut writers);
        (nr, nw)
    };
    for &tid in readers[..nr].iter().chain(&writers[..nw]) {
        crate::task::scheduler::wake_thread(tid);
    }
    notify(Source::Data(id));
    notify(Source::Room(id));
}

/// Decrement the write-end reference count.
/// If write_refs drops to 0, wake all blocked readers (they'll get EOF = 0 bytes).
/// If both refs are 0, destroy the pipe.
pub fn decref_write(pipe_id: u32) {
    let mut readers_to_wake: [u32; MAX_BLOCKED] = [0; MAX_BLOCKED];
    let mut wake_count = 0;
    // Dropping queued rights may close another pipe. Never do so under PIPES.
    let mut retired = None;

    {
        let mut guard = PIPES.lock();
        let slot = find_pipe_slot(&mut guard, pipe_id);
        if let Some(Some(pipe)) = slot {
            if pipe.write_refs > 0 {
                pipe.write_refs -= 1;
            }
            if pipe.write_refs == 0 {
                // No more writers — wake blocked readers so they see EOF
                wake_count = drain_waiters(
                    &mut pipe.blocked_readers,
                    &mut pipe.blocked_reader_count,
                    &mut readers_to_wake,
                );
            }
            if pipe.read_refs == 0 && pipe.write_refs == 0 {
                LIVE.fetch_sub(1, Ordering::Relaxed);
                retired = slot.unwrap().take();
            }
        }
    }

    drop(retired);
    for i in 0..wake_count {
        crate::task::scheduler::wake_thread(readers_to_wake[i]);
    }
    notify(Source::Data(pipe_id));
}

/// Read from a pipe. Blocks if the buffer is empty and writers still exist.
/// Returns the number of bytes read, or 0 for EOF (no writers left).
///
/// **Must be called from a syscall context** (not from IRQ handler).
pub fn read(pipe_id: u32, buf: &mut [u8]) -> u32 {
    read_with_mode(pipe_id, buf, false, false)
}

/// Reserved result for a caught signal before any transfer. A pipe transfer
/// is bounded by the syscall's buffer length. Only interruptible callers
/// expose this value, translating it to EINTR before copying to userspace.
pub const INTERRUPTED: u32 = u32::MAX - 1;

/// Return u32::MAX on a nonblocking empty read with a live writer.
pub fn read_with_mode(pipe_id: u32, buf: &mut [u8], nonblock: bool, interruptible: bool) -> u32 {
    read_with_info(pipe_id, buf, nonblock, interruptible, &mut None)
}

pub fn read_with_info(pipe_id: u32, buf: &mut [u8], nonblock: bool, interruptible: bool, info: &mut Option<PacketInfo>) -> u32 {
    *info = None;
    if buf.is_empty() {
        return 0;
    }

    loop {
        let readers_to_wake: [u32; MAX_BLOCKED] = [0; MAX_BLOCKED];
        let r_wake = 0;
        let mut writers_to_wake: [u32; MAX_BLOCKED] = [0; MAX_BLOCKED];
        let mut w_wake = 0;

        let result = {
            let mut guard = PIPES.lock();
            let pipe = match find_pipe(&mut guard, pipe_id) {
                Some(p) => p,
                None => return 0, // pipe destroyed
            };

            if !pipe.buffer.is_empty() || pipe.packets.as_ref().is_some_and(|p| !p.is_empty()) {
                // A short packet read discards only the tail of this packet.
                *info = pipe.packets.as_mut().and_then(|p| p.pop_front());
                let packet = info.as_ref().map(|p| p.len);
                let mut n = buf.len().min(packet.map_or(pipe.buffer.len(), usize::from));
                if !pipe.stream_rights.is_empty() {
                    if pipe.stream_rights.front().is_some_and(|p| p.len == 0) {
                        *info = pipe.stream_rights.pop_front();
                    }
                    // Stop before the next control message. A short read
                    // leaves remaining stream bytes, but no duplicate FDs.
                    if let Some(next) = pipe.stream_rights.front() {
                        n = n.min(next.len as usize);
                    }
                    for pending in &mut pipe.stream_rights {
                        pending.len -= n as u16;
                    }
                    if let Some(delivered) = info.as_mut() {
                        delivered.len = n as u16;
                        // A short read consumes rights exactly once. Keep
                        // credentials for any bytes from the same sender.
                        if pipe.passcred && delivered.pid != 0 && n < pipe.buffer.len()
                            && pipe.stream_rights.front().is_none_or(|next| next.len != 0)
                        {
                            pipe.stream_rights.push_front(PacketInfo {
                                pid: delivered.pid,
                                uid: delivered.uid,
                                gid: delivered.gid,
                                ..PacketInfo::default()
                            });
                        }
                    }
                }
                // VecDeque stores data in up to two contiguous slices (ring buffer).
                // Copy from each slice directly instead of byte-by-byte pop_front().
                let (front, back) = pipe.buffer.as_slices();
                let from_front = n.min(front.len());
                buf[..from_front].copy_from_slice(&front[..from_front]);
                if from_front < n {
                    let from_back = n - from_front;
                    buf[from_front..n].copy_from_slice(&back[..from_back]);
                }
                drop(front);
                drop(back);
                pipe.buffer.drain(..packet.map_or(n, usize::from));
                pipe.reads = pipe.reads.wrapping_add(1);
                // Wake any blocked writers since we freed buffer space
                w_wake = drain_waiters(
                    &mut pipe.blocked_writers,
                    &mut pipe.blocked_writer_count,
                    &mut writers_to_wake,
                );
                Ok(n as u32)
            } else if pipe.write_refs == 0 || pipe.shutdown {
                // EOF — no writers left
                Ok(0)
            } else if nonblock {
                return u32::MAX;
            } else {
                // Buffer empty, writers exist. Publish the waiter and mark the
                // thread Blocked while still holding PIPES; writers also take
                // PIPES before waking readers, so the wake cannot be lost.
                let tid = crate::task::scheduler::current_tid();
                if interruptible && crate::task::scheduler::current_signal_interrupts_io() {
                    remove_waiter(&mut pipe.blocked_readers, &mut pipe.blocked_reader_count, tid);
                    return INTERRUPTED;
                }
                let registered = add_waiter(
                    &mut pipe.blocked_readers,
                    &mut pipe.blocked_reader_count,
                    tid,
                );
                prepare_to_block(registered, interruptible);
                Err(!registered) // signal: must block; true = waiter list full
            }
        };

        // Wake outside the lock
        for i in 0..w_wake {
            crate::task::scheduler::wake_thread(writers_to_wake[i]);
        }
        for i in 0..r_wake {
            crate::task::scheduler::wake_thread(readers_to_wake[i]);
        }

        match result {
            Ok(n) => {
                notify(Source::Room(pipe_id));
                return n;
            }
            Err(overflow) => {
                if overflow {
                    // Log OUTSIDE the lock — safe now
                    crate::serial_verbose_println!(
                        "[anon_pipe] WARNING: pipe {} blocked_readers full ({}/{}), timed retry only",
                        pipe_id, MAX_BLOCKED, MAX_BLOCKED
                    );
                }
                // Block state was already published while holding PIPES above.
                crate::task::scheduler::schedule();
                if interruptible {
                    crate::task::scheduler::arm_signal_sleep(None);
                }
            }
        }
    }
}

/// Write to a pipe. Blocks if the buffer is full and readers still exist.
/// Returns the number of bytes written, or u32::MAX if no readers (EPIPE).
///
/// **Must be called from a syscall context** (not from IRQ handler).
pub fn write(pipe_id: u32, data: &[u8]) -> u32 {
    if data.is_empty() { return 0; }
    write_with_mode(pipe_id, data, false, false)
}

/// A nonblocking write returns the accepted byte count, zero when full.
pub fn write_with_mode(pipe_id: u32, data: &[u8], nonblock: bool, interruptible: bool) -> u32 {
    match write_with_info(pipe_id, data, nonblock, interruptible, PacketInfo::default(), false) {
        FULL => 0,
        n => n,
    }
}

/// Avoid reference cycles through unread SCM_RIGHTS. Check and publish
/// under PIPES so simultaneous A -> B and B -> A cannot both succeed.
/// The walk is iterative and bounded even for many duplicate descriptors.
pub const RIGHTS_LIMIT: u32 = u32::MAX - 2;
/// No room for a packet without data. Others say so with 0 bytes.
pub const FULL: u32 = u32::MAX - 3;

fn can_queue_rights(pipes: &[Option<Box<AnonPipe>>], source: u32, info: &PacketInfo) -> bool {
    let Some(rights) = info.rights.as_ref() else { return true };
    if rights.dependencies().is_empty() { return true; }
    let mut pending = [0u32; MAX_RIGHTS_VISITS];
    let mut head = 0;
    let mut tail = 0;
    let mut budget = 8192usize;
    fn add(pending: &mut [u32], tail: &mut usize, source: u32, ids: &[u32]) -> bool {
        for &id in ids {
            if id == source { return false; }
            if !pending[..*tail].contains(&id) {
                if *tail >= pending.len() { return false; }
                pending[*tail] = id;
                *tail += 1;
            }
        }
        true
    }
    if !add(&mut pending, &mut tail, source, rights.dependencies()) { return false; }
    while head < tail {
        let id = pending[head];
        head += 1;
        if let Some(pipe) = pipes[id as usize % MAX_PIPES].as_ref().filter(|p| p.id == id) {
            let q = pipe.packets.as_ref().unwrap_or(&pipe.stream_rights);
            for packet in q {
                let deps = packet.rights.as_ref().map_or(&[][..], |r| r.dependencies());
                let Some(left) = budget.checked_sub(deps.len()+1) else { return false };
                budget = left;
                if !add(&mut pending, &mut tail, source, deps) { return false; }
            }
        }
    }
    true
}

pub fn write_with_info(pipe_id: u32, data: &[u8], nonblock: bool, interruptible: bool, mut info: PacketInfo, nosignal: bool) -> u32 {
    let mut written = 0usize;
    let mut larger = VecDeque::new();
    let mut no_memory = false;

    loop {
        let mut readers_to_wake: [u32; MAX_BLOCKED] = [0; MAX_BLOCKED];
        let mut r_wake = 0;

        let mut queued = false;
        let result = {
            let mut guard = PIPES.lock();
            if !can_queue_rights(&*guard, pipe_id, &info) {
                return RIGHTS_LIMIT;
            }
            let pipe = match find_pipe(&mut guard, pipe_id) {
                Some(p) => p,
                None => return u32::MAX, // pipe destroyed (EPIPE)
            };

            if pipe.shutdown { return u32::MAX; }
            if pipe.read_refs == 0 {
                // MSG_NOSIGNAL only affects this write, never the signal disposition.
                if nosignal { return u32::MAX; }
                let tid = crate::task::scheduler::current_tid();
                crate::task::scheduler::send_signal_to_thread(tid, crate::ipc::signal::SIGPIPE);
                return u32::MAX;
            }

            // Allocate a larger buffer without the lock, then look again.
            let wanted = (pipe.buffer.len() + data.len() - written).min(pipe.capacity);
            if wanted > pipe.buffer.capacity() && !no_memory {
                if larger.capacity() < wanted {
                    let size = wanted.next_power_of_two().min(pipe.capacity);
                    drop(guard);
                    larger = VecDeque::new();
                    no_memory = larger.try_reserve_exact(size).is_err();
                    continue;
                }
                larger.extend(pipe.buffer.drain(..));
                core::mem::swap(&mut larger, &mut pipe.buffer);
            }

            // Write as much as we can fit — batch extend instead of byte-by-byte
            let limit = if no_memory { pipe.capacity.min(pipe.buffer.capacity()) } else { pipe.capacity };
            let space = limit.saturating_sub(pipe.buffer.len());
            let room = if let Some(packets) = &pipe.packets {
                // O_DIRECT pipes retain their own PIPE_BUF record limit.
                let max_record = if matches!(pipe.endpoint.as_deref(), Some(Endpoint::Anonymous(_))) {
                    PIPE_BUF_SIZE
                } else {
                    UNIX_PACKET_MAX
                };
                if data.len() > max_record { return u32::MAX; }
                packets.len() < MAX_PACKETS && data.len() <= space
            } else {
                if data.is_empty() { return 0; }
                if pipe.passcred || info.rights.is_some() {
                    pipe.stream_rights.len() < MAX_PACKETS && space > 0
                } else if !pipe.stream && interruptible && data.len() <= PIPE_BUF_SIZE {
                    space >= data.len()
                } else {
                    space > 0
                }
            };
            if room {
                let remaining = &data[written..];
                let n = remaining.len().min(space);
                if let Some(packets) = &mut pipe.packets {
                    info.len = n as u16;
                    packets.push_back(core::mem::take(&mut info));
                } else if pipe.passcred || info.rights.is_some() {
                    if info.pid == 0 {
                        let Some((pid, uid, gid)) = crate::task::scheduler::linux_socket_credentials(None)
                        else { return u32::MAX };
                        info.pid = pid;
                        info.uid = uid;
                        info.gid = gid;
                    }
                    info.len = pipe.buffer.len() as u16;
                    pipe.stream_rights.push_back(core::mem::take(&mut info));
                }
                pipe.buffer.extend(&remaining[..n]);
                pipe.writes = pipe.writes.wrapping_add(1);
                written += n;
                queued = true; // also a packet without data

                // Wake blocked readers since we added data
                r_wake = drain_waiters(
                    &mut pipe.blocked_readers,
                    &mut pipe.blocked_reader_count,
                    &mut readers_to_wake,
                );

                if written >= data.len() || nonblock {
                    Ok(written as u32)
                } else {
                    // Buffer full but still have data. Publish the waiter and
                    // mark the thread Blocked while still holding PIPES; readers
                    // also take PIPES before waking writers.
                    let tid = crate::task::scheduler::current_tid();
                    let registered = add_waiter(
                        &mut pipe.blocked_writers,
                        &mut pipe.blocked_writer_count,
                        tid,
                    );
                    prepare_to_block(registered, interruptible);
                    Err(!registered) // signal: must block to write more; true = full
                }
            } else if nonblock {
                return if data.is_empty() { FULL } else { written as u32 };
            } else {
                // Buffer completely full — block
                let tid = crate::task::scheduler::current_tid();
                if interruptible && crate::task::scheduler::current_signal_interrupts_io() {
                    remove_waiter(&mut pipe.blocked_writers, &mut pipe.blocked_writer_count, tid);
                    return if written == 0 { INTERRUPTED } else { written as u32 };
                }
                let registered = add_waiter(
                    &mut pipe.blocked_writers,
                    &mut pipe.blocked_writer_count,
                    tid,
                );
                prepare_to_block(registered, interruptible);
                Err(!registered) // signal: must block; true = full
            }
        };

        // Wake outside the lock
        for i in 0..r_wake {
            crate::task::scheduler::wake_thread(readers_to_wake[i]);
        }

        // Before a wait for more room too: the reader may poll.
        if queued {
            notify(Source::Data(pipe_id));
        }

        match result {
            Ok(n) => return n,
            Err(overflow) => {
                if overflow {
                    // Log OUTSIDE the lock — safe now
                    crate::serial_verbose_println!(
                        "[anon_pipe] WARNING: pipe {} blocked_writers full ({}/{}), timed retry only",
                        pipe_id, MAX_BLOCKED, MAX_BLOCKED
                    );
                }
                // Block state was already published while holding PIPES above.
                crate::task::scheduler::schedule();
                if interruptible {
                    crate::task::scheduler::arm_signal_sleep(None);
                }
            }
        }
    }
}

/// Return the number of bytes currently buffered in the pipe (non-blocking).
///
/// Returns 0 if the pipe does not exist or is empty.
/// Callers can use this together with `is_write_closed()` to distinguish
/// "empty but more data may arrive" from "empty and at EOF".
pub fn bytes_available(pipe_id: u32) -> u32 {
    let guard = PIPES.lock();
    guard[pipe_id as usize % MAX_PIPES]
        .as_ref()
        .filter(|p| p.id == pipe_id)
        .map_or(0, |p| p.buffer.len() as u32)
}

/// Snapshot a byte pipe without draining it or waking readers and writers.
/// Count and EOF refer to the same queue state as the copied prefix.
pub(crate) fn peek(pipe_id: u32, prefix: &mut [u8]) -> Option<(usize, bool)> {
    let mut guard = PIPES.lock();
    let pipe = find_pipe(&mut guard, pipe_id)?;
    if pipe.stream || pipe.packets.is_some() {
        return None;
    }
    let (a, b) = pipe.buffer.as_slices();
    let first = prefix.len().min(a.len());
    let last = (prefix.len() - first).min(b.len());
    prefix[..first].copy_from_slice(&a[..first]);
    prefix[first..first + last].copy_from_slice(&b[..last]);
    Some((pipe.buffer.len(), pipe.write_refs == 0))
}

/// The first packet without taking it: up to `room` bytes, its whole length and
/// the address of its sender.
pub(crate) fn peek_packet(pipe_id: u32, room: usize) -> Option<(Vec<u8>, usize, Option<Arc<[u8]>>)> {
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(room.min(UNIX_PACKET_MAX)).ok()?;
    let mut guard = PIPES.lock();
    let pipe = find_pipe(&mut guard, pipe_id)?;
    let first = pipe.packets.as_ref()?.front()?;
    let len = first.len as usize;
    bytes.extend(pipe.buffer.iter().take(len.min(room)));
    Some((bytes, len, first.from.clone()))
}

pub(crate) fn only_sender(pipe_id: u32) -> u32 {
    find_pipe(&mut PIPES.lock(), pipe_id).map_or(0, |pipe| pipe.only_sender)
}

pub(crate) fn set_only_sender(pipe_id: u32, from: u32) {
    if let Some(pipe) = find_pipe(&mut PIPES.lock(), pipe_id) {
        pipe.only_sender = from;
    }
}

pub(crate) fn set_stream_passcred(pipe_id: u32, enabled: bool) -> bool {
    let mut guard = PIPES.lock();
    let Some(pipe) = find_pipe(&mut guard, pipe_id).filter(|p| p.stream) else { return false };
    pipe.passcred = enabled;
    true
}

/// Maximum payload bytes in a single pipe or socket queue.
pub(crate) fn capacity(pipe_id: u32) -> Option<u32> {
    find_pipe(&mut PIPES.lock(), pipe_id).map(|p| p.capacity as u32)
}

/// F_SETPIPE_SZ. Returns the new capacity, None if the data would not fit.
pub(crate) fn set_capacity(pipe_id: u32, size: usize) -> Option<u32> {
    let size = size.clamp(PIPE_BUF_SIZE, LINUX_CAPACITY_MAX).next_power_of_two();
    let mut guard = PIPES.lock();
    let pipe = find_pipe(&mut guard, pipe_id)?;
    if pipe.buffer.len() > size { return None; }
    pipe.capacity = size;
    drop(guard);
    notify(Source::Room(pipe_id));
    Some(size as u32)
}

/// How much one read should ask for. The caller allocates a buffer of this
/// size, so follow the queued bytes and not the length the program passed.
pub(crate) fn read_limit(pipe_id: u32) -> usize {
    find_pipe(&mut PIPES.lock(), pipe_id).map_or(PIPE_BUF_SIZE, |pipe| {
        if pipe.packets.is_some() { UNIX_PACKET_MAX } else { pipe.buffer.len().clamp(PIPE_BUF_SIZE, LINUX_CAPACITY) }
    })
}

/// Data available (including empty packets), EOF, write generation.
pub(crate) fn read_status(pipe_id: u32) -> (bool, bool, u32) {
    find_pipe(&mut PIPES.lock(), pipe_id).map_or((false, true, 0), |pipe| {
        let data = !pipe.buffer.is_empty() || pipe.packets.as_ref().is_some_and(|q| !q.is_empty());
        // A nonblocking FIFO reader does not report POLLHUP before its
        // first writer has connected. A read still returns EOF.
        let had_writer = !matches!(pipe.endpoint.as_deref(), Some(Endpoint::Fifo(f)) if f.write_opens == 0);
        (data, pipe.shutdown || (had_writer && pipe.write_refs == 0), pipe.writes)
    })
}

/// Space available, broken pipe, read generation.
pub(crate) fn write_status(pipe_id: u32) -> (bool, bool, u32) {
    find_pipe(&mut PIPES.lock(), pipe_id).map_or((false, true, 0), |pipe| {
        // Linux reports POLLOUT for ordinary pipes once a complete page is
        // available. A smaller gap can still accept short writes, but cannot
        // guarantee an atomic PIPE_BUF write without blocking a poll loop.
        // The same goes for packets, which are never cut.
        let min_room = if matches!(pipe.endpoint.as_deref(), Some(Endpoint::Anonymous(_) | Endpoint::Fifo(_))) {
            PIPE_BUF_SIZE
        } else if pipe.packets.is_some() {
            UNIX_PACKET_MAX
        } else {
            1
        };
        let room = pipe.capacity.saturating_sub(pipe.buffer.len()) >= min_room
            && (!pipe.passcred || pipe.stream_rights.len() < MAX_PACKETS)
            && pipe.packets.as_ref().is_none_or(|q| q.len() < MAX_PACKETS);
        (room || pipe.shutdown, pipe.read_refs == 0, pipe.reads)
    })
}

/// Return true if the write end of the pipe has been fully closed.
///
/// When the write end is closed and the buffer is empty, `read()` returns 0
/// (EOF).  A `poll()` caller can combine this with `bytes_available() == 0`
/// to report `POLLHUP`.
pub fn is_write_closed(pipe_id: u32) -> bool {
    let guard = PIPES.lock();
    guard[pipe_id as usize % MAX_PIPES]
        .as_ref()
        .filter(|p| p.id == pipe_id)
        .map_or(true, |p| p.write_refs == 0) // pipe not found → treat as closed
}

/// Return true if the read end of the pipe has been fully closed.
pub fn is_read_closed(pipe_id: u32) -> bool {
    let guard = PIPES.lock();
    guard[pipe_id as usize % MAX_PIPES]
        .as_ref()
        .filter(|p| p.id == pipe_id)
        .map_or(true, |p| p.read_refs == 0)
}

// ---- Internal helpers ----

fn find_pipe<'a>(
    slots: &'a mut [Option<Box<AnonPipe>>; MAX_PIPES],
    id: u32,
) -> Option<&'a mut AnonPipe> {
    slots[id as usize % MAX_PIPES].as_deref_mut().filter(|p| p.id == id)
}

fn find_pipe_slot<'a>(
    slots: &'a mut [Option<Box<AnonPipe>>; MAX_PIPES],
    id: u32,
) -> Option<&'a mut Option<Box<AnonPipe>>> {
    let slot = &mut slots[id as usize % MAX_PIPES];
    slot.as_ref().is_some_and(|p| p.id == id).then_some(slot)
}

/// Longest sleep of a thread that the other end will wake.
const LONGEST_TICKS_MS: u32 = 100;

/// Publish the sleep under PIPES. Only callers that signals can interrupt
/// sleep long, since a signal wakes them too.
fn prepare_to_block(registered: bool, interruptible: bool) {
    use crate::{arch::hal, task::scheduler};
    let now = hal::timer_current_ticks();
    if registered && interruptible {
        let ticks = (hal::timer_frequency_hz() as u32 * LONGEST_TICKS_MS / 1000).max(1);
        if !scheduler::arm_signal_sleep(Some(now.wrapping_add(ticks))) {
            return;
        }
    }
    scheduler::prepare_to_block_until(now.wrapping_add(1));
}

fn remove_waiter(waiters: &mut [u32], count: &mut usize, tid: u32) {
    if let Some(i) = waiters[..*count].iter().position(|&w| w == tid) {
        *count -= 1;
        waiters[i] = waiters[*count];
        waiters[*count] = 0;
    }
}

fn add_waiter(waiters: &mut [u32], count: &mut usize, tid: u32) -> bool {
    if tid == 0 {
        return true;
    }
    for existing in waiters[..*count].iter() {
        if *existing == tid {
            return true;
        }
    }
    if *count >= MAX_BLOCKED {
        return false;
    }
    waiters[*count] = tid;
    *count += 1;
    true
}

fn drain_waiters(
    waiters: &mut [u32],
    count: &mut usize,
    out: &mut [u32; MAX_BLOCKED],
) -> usize {
    let n = (*count).min(MAX_BLOCKED);
    out[..n].copy_from_slice(&waiters[..n]);
    for waiter in waiters[..n].iter_mut() {
        *waiter = 0;
    }
    *count = 0;
    n
}
