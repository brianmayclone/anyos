//! Async block I/O scheduler.
//!
//! This layer decouples VFS/filesystem planning from backend execution.  It is
//! intentionally conservative: existing synchronous storage drivers remain the
//! execution backend, while foreground reads/writes get completions and
//! readahead becomes best-effort background work.

use alloc::collections::VecDeque;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use crate::sync::spinlock::Spinlock;

const WORKER_COUNT: usize = 2;
// Disk completions must participate in the same FIFO rotation as busy
// application threads. A worker below that band can stay runnable but
// never dispatch on its pinned CPU, indefinitely delaying cold reads.
const WORKER_PRIORITY: u8 = crate::task::abi::NORMAL_USER_PRIORITY;
const MAX_PENDING_REQUESTS: usize = 128;
const MAX_READ_BURST: u8 = 8;
const MAX_ASYNC_PREFETCH_SECTORS: u32 = 256;
const MAX_MERGED_PREFETCH_SECTORS: u32 = 1024;
const MAX_PENDING_PREFETCH_REQUESTS: usize = 24;
const MAX_PENDING_PREFETCH_WITH_FOREGROUND: usize = 6;
/// One command between two looks for waiting requests. Small commands cost
/// more than the transfer itself.
const PREFETCH_DMA_SECTORS: u32 = 512;
const MIN_FOREGROUND_ASYNC_SECTORS: u32 = 1;

const PRIORITY_FOREGROUND: u8 = 0;
const PRIORITY_WRITE: u8 = 1;
const PRIORITY_READAHEAD: u8 = 8;

#[derive(Copy, Clone, PartialEq, Eq)]
enum AsyncOp {
    Read,
    Write,
    Prefetch,
}

enum AsyncBuffer {
    Borrowed { addr: usize, len: usize },
    Prefetch,
}

struct AsyncRequest {
    id: u64,
    op: AsyncOp,
    priority: u8,
    attachment: super::Attachment,
    lba: u32,
    count: u32,
    op_kind: u32,
    buffer: AsyncBuffer,
    completion: Option<Arc<IoCompletion>>,
}

#[derive(Copy, Clone)]
struct InFlight {
    id: u64,
    disk: u8,
    start: u32,
    end: u64,
    write: bool,
}

impl InFlight {
    fn new(req: &AsyncRequest) -> Self {
        Self {
            id: req.id,
            disk: req.attachment.disk,
            start: req.lba,
            end: req.lba as u64 + req.count as u64,
            write: req.op == AsyncOp::Write,
        }
    }

    fn conflicts(&self, req: &AsyncRequest) -> bool {
        self.disk == req.attachment.disk
            && (self.write || req.op == AsyncOp::Write)
            && (req.lba as u64) < self.end
            && (self.start as u64) < req.lba as u64 + req.count as u64
    }
}

struct AsyncQueue {
    pending: VecDeque<AsyncRequest>,
    active: [Option<InFlight>; WORKER_COUNT],
    read_burst: u8,
    /// The last request was a write.
    wrote: bool,
    sleeping_workers: [u32; WORKER_COUNT],
}

impl AsyncQueue {
    const fn new() -> Self {
        Self {
            pending: VecDeque::new(),
            active: [None; WORKER_COUNT],
            read_burst: 0,
            wrote: false,
            sleeping_workers: [0; WORKER_COUNT],
        }
    }

    fn pop_best(&mut self) -> Option<AsyncRequest> {
        if self.pending.is_empty() {
            self.read_burst = 0;
            return None;
        }
        let read = self.pending.iter().position(|r| r.op == AsyncOp::Read);
        let write = self.pending.iter().position(|r| r.op == AsyncOp::Write);
        // Keep FIFO within each class. Bound the number of reads that
        // overtake a write. Neither class may pass an earlier overlapping
        // operation, including one already dispatched to the other worker.
        let idx = match (read, write) {
            (Some(r), Some(w)) => {
                let (preferred, fallback) = if self.read_burst < MAX_READ_BURST {
                    (r, w)
                } else {
                    (w, r)
                };
                let range = InFlight::new(&self.pending[preferred]);
                if self
                    .pending
                    .iter()
                    .take(preferred)
                    .any(|p| p.op != AsyncOp::Prefetch && range.conflicts(p))
                {
                    fallback
                } else {
                    preferred
                }
            }
            (Some(i), None) => i,
            // Someone reads this file next. Behind a program that writes
            // without a pause it would always come too late.
            (None, Some(w)) if self.wrote => {
                self.pending.iter().position(|r| r.op == AsyncOp::Prefetch).unwrap_or(w)
            }
            (None, Some(w)) => w,
            (None, None) => 0,
        };
        let request = &self.pending[idx];
        if self.active.iter().flatten().any(|a| a.conflicts(request)) {
            return None;
        }
        let slot = self.active.iter_mut().find(|r| r.is_none())?;
        *slot = Some(InFlight::new(request));
        self.wrote = request.op == AsyncOp::Write;
        self.read_burst = if request.op == AsyncOp::Read && write.is_some() {
            self.read_burst.saturating_add(1)
        } else {
            0
        };
        self.pending.remove(idx)
    }

    fn finish(&mut self, id: u64) {
        if let Some(slot) = self
            .active
            .iter_mut()
            .find(|s| s.is_some_and(|r| r.id == id))
        {
            *slot = None;
        }
    }

    fn next_for_worker(&mut self, tid: u32) -> Option<AsyncRequest> {
        let request = self.pop_best();
        if request.is_none() {
            self.remember_sleeping_worker(tid);
        } else if let Some(slot) = self.sleeping_workers.iter_mut().find(|w| **w == tid) {
            // Deferred wake overflow can wake a worker without taking its
            // queue slot. Don't direct the next wake to a busy worker.
            *slot = 0;
        }
        request
    }

    fn remember_sleeping_worker(&mut self, tid: u32) {
        if tid == 0 || self.sleeping_workers.iter().any(|&w| w == tid) {
            return;
        }
        if let Some(slot) = self.sleeping_workers.iter_mut().find(|w| **w == 0) {
            *slot = tid;
        }
    }

    fn take_sleeping_worker(&mut self) -> u32 {
        for slot in &mut self.sleeping_workers {
            if *slot != 0 {
                let tid = *slot;
                *slot = 0;
                return tid;
            }
        }
        0
    }

    fn make_room_for(&mut self, priority: u8) -> bool {
        if priority == PRIORITY_READAHEAD {
            let pending_prefetch = self
                .pending
                .iter()
                .filter(|req| req.op == AsyncOp::Prefetch)
                .count();
            let foreground_pending = self
                .pending
                .iter()
                .any(|req| req.op != AsyncOp::Prefetch);
            let prefetch_limit = if foreground_pending {
                MAX_PENDING_PREFETCH_WITH_FOREGROUND
            } else {
                MAX_PENDING_PREFETCH_REQUESTS
            };
            if pending_prefetch >= prefetch_limit {
                return false;
            }
        }

        if self.pending.len() < MAX_PENDING_REQUESTS {
            return true;
        }
        if priority > PRIORITY_WRITE {
            return false;
        }

        for idx in (0..self.pending.len()).rev() {
            if self.pending[idx].op == AsyncOp::Prefetch {
                let _ = self.pending.remove(idx);
                DROPPED.fetch_add(1, Ordering::Relaxed);
                return true;
            }
        }
        false
    }

    fn try_merge_prefetch(&mut self, req: &AsyncRequest) -> bool {
        if req.op != AsyncOp::Prefetch || req.completion.is_some() || req.count == 0 {
            return false;
        }

        for existing in self.pending.iter_mut().rev() {
            if existing.op != AsyncOp::Prefetch
                || existing.attachment != req.attachment
                || existing.op_kind != req.op_kind
                || existing.completion.is_some()
            {
                continue;
            }

            let existing_end = existing.lba as u64 + existing.count as u64;
            if existing_end != req.lba as u64 {
                continue;
            }
            let merged = existing.count.saturating_add(req.count);
            if merged > MAX_MERGED_PREFETCH_SECTORS {
                continue;
            }

            existing.count = merged;
            return true;
        }
        false
    }
}

struct IoCompletionState {
    done: bool,
    ok: bool,
    bytes: usize,
    waiter_tid: u32,
}

pub struct IoCompletion {
    state: Spinlock<IoCompletionState>,
}

impl IoCompletion {
    fn new() -> Self {
        Self {
            state: Spinlock::new(IoCompletionState {
                done: false,
                ok: false,
                bytes: 0,
                waiter_tid: 0,
            }),
        }
    }
}

static STARTED: AtomicBool = AtomicBool::new(false);
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
static SUBMITTED: AtomicU64 = AtomicU64::new(0);
static COMPLETED: AtomicU64 = AtomicU64::new(0);
static DROPPED: AtomicU64 = AtomicU64::new(0);
static FALLBACK_SYNC: AtomicU64 = AtomicU64::new(0);
static WORKER_TIDS: [AtomicU32; WORKER_COUNT] = [const { AtomicU32::new(0) }; WORKER_COUNT];
static QUEUE: Spinlock<AsyncQueue> = Spinlock::new(AsyncQueue::new());

// A second worker on a serialized controller would remove the next
// foreground request from the priority queue before waiting for the controller.
// This hides demand from the prefetch loop and can strand a writer behind
// speculative reads. Keep serialization in the queue, where priority and
// overlapping ranges are still visible.
fn worker_limit(serialized: bool) -> usize {
    if serialized {
        1
    } else {
        WORKER_COUNT
    }
}

pub fn init() {
    if STARTED
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }

    // Bound queue growth outside the IRQ-disabled lock. Speculative reads
    // store only a range, never a heap buffer.
    let pending = VecDeque::with_capacity(MAX_PENDING_REQUESTS);
    {
        let mut queue = QUEUE.lock();
        if queue.pending.is_empty() {
            queue.pending = pending;
        }
    }
    let mut spawned = 0usize;
    let limit = worker_limit(super::primary_serialized());
    for slot in &WORKER_TIDS[..limit] {
        let tid = crate::task::scheduler::spawn(async_io_worker, WORKER_PRIORITY, "aio_blk");
        if tid != 0 {
            slot.store(tid, Ordering::Release);
            spawned += 1;
        }
    }

    if spawned == 0 {
        STARTED.store(false, Ordering::Release);
        crate::serial_println!("[storage/aio] failed to start workers; using sync I/O");
    } else {
        crate::serial_println!(
            "[storage/aio] async block I/O started (workers={})",
            spawned
        );
    }
}

pub fn is_started() -> bool {
    STARTED.load(Ordering::Acquire)
}

fn current_is_worker() -> bool {
    let tid = crate::task::scheduler::current_tid();
    tid != 0
        && WORKER_TIDS
            .iter()
            .any(|worker| worker.load(Ordering::Acquire) == tid)
}

/// The drive takes requests from every processor. A worker in between would
/// only add two thread switches.
fn direct(disk: u8) -> bool {
    super::nvme::owns(disk)
}

fn can_queue() -> bool {
    is_started() && crate::task::scheduler::current_tid() != 0 && !current_is_worker()
}

fn enqueue(req: AsyncRequest) -> bool {
    {
        let mut queue = QUEUE.lock();
        if queue.try_merge_prefetch(&req) {
            return true;
        }
        if !queue.make_room_for(req.priority) {
            DROPPED.fetch_add(1, Ordering::Relaxed);
            return false;
        }
        queue.pending.push_back(req);
        // Under the lock, so with interrupts off: a program can crash here,
        // and a thread that ends between the two would take the only
        // worker off the list without waking it.
        let worker = queue.take_sleeping_worker();
        if worker != 0 {
            crate::task::scheduler::wake_thread(worker);
        }
    }

    SUBMITTED.fetch_add(1, Ordering::Relaxed);
    true
}

fn wait_for_completion(completion: &Arc<IoCompletion>) -> (bool, usize) {
    loop {
        {
            let mut state = completion.state.lock();
            if state.done {
                return (state.ok, state.bytes);
            }
            let tid = crate::task::scheduler::current_tid();
            if tid == 0 {
                // A worker still owns a borrowed buffer. Never abandon it
                // on a transient failure to identify the submitting task.
                drop(state);
                core::hint::spin_loop();
                continue;
            }
            state.waiter_tid = tid;
            crate::task::scheduler::prepare_to_block_current();
        }
        crate::task::scheduler::schedule();
    }
}

fn complete(completion: Arc<IoCompletion>, ok: bool, bytes: usize) {
    let waiter = {
        let mut state = completion.state.lock();
        state.ok = ok;
        state.bytes = bytes;
        state.done = true;
        let waiter = state.waiter_tid;
        state.waiter_tid = 0;
        waiter
    };

    COMPLETED.fetch_add(1, Ordering::Relaxed);
    if waiter != 0 {
        crate::task::scheduler::wake_thread(waiter);
    }
}

pub fn read_sectors_wait(disk_id: u8, lba: u32, count: u32, buf: &mut [u8], op_kind: u32) -> bool {
    let attachment = super::Attachment::capture(disk_id);
    let bytes = count as usize * 512;
    if count < MIN_FOREGROUND_ASYNC_SECTORS || bytes > buf.len() || direct(disk_id) || !can_queue() {
        FALLBACK_SYNC.fetch_add(1, Ordering::Relaxed);
        return super::read_sectors_raw_chunked(attachment, lba, count, buf, op_kind);
    }

    let completion = Arc::new(IoCompletion::new());
    let req = AsyncRequest {
        id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
        op: AsyncOp::Read,
        priority: PRIORITY_FOREGROUND,
        attachment,
        lba,
        count,
        op_kind,
        buffer: AsyncBuffer::Borrowed {
            addr: buf.as_mut_ptr() as usize,
            len: buf.len(),
        },
        completion: Some(Arc::clone(&completion)),
    };

    if !enqueue(req) {
        FALLBACK_SYNC.fetch_add(1, Ordering::Relaxed);
        return super::read_sectors_raw_chunked(attachment, lba, count, buf, op_kind);
    }

    let (ok, copied) = wait_for_completion(&completion);
    ok && copied >= bytes
}

pub fn write_sectors_wait(disk_id: u8, lba: u32, count: u32, buf: &[u8], op_kind: u32) -> bool {
    let attachment = super::Attachment::capture(disk_id);
    let bytes = count as usize * 512;
    if count < MIN_FOREGROUND_ASYNC_SECTORS || bytes > buf.len() || direct(disk_id) || !can_queue() {
        FALLBACK_SYNC.fetch_add(1, Ordering::Relaxed);
        return super::write_sectors_raw_chunked(attachment, lba, count, buf, op_kind);
    }

    let completion = Arc::new(IoCompletion::new());
    let req = AsyncRequest {
        id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
        op: AsyncOp::Write,
        priority: PRIORITY_WRITE,
        attachment,
        lba,
        count,
        op_kind,
        buffer: AsyncBuffer::Borrowed {
            addr: buf.as_ptr() as usize,
            len: buf.len(),
        },
        completion: Some(Arc::clone(&completion)),
    };

    if !enqueue(req) {
        FALLBACK_SYNC.fetch_add(1, Ordering::Relaxed);
        return super::write_sectors_raw_chunked(attachment, lba, count, buf, op_kind);
    }

    let (ok, written) = wait_for_completion(&completion);
    ok && written >= bytes
}

pub fn prefetch_sectors(disk_id: u8, lba: u32, count: u32) {
    let attachment = super::Attachment::capture(disk_id);
    if count == 0 || !is_started() {
        return;
    }

    let mut done = 0u32;
    while done < count {
        let batch = (count - done).min(MAX_ASYNC_PREFETCH_SECTORS);
        if crate::fs::blockcache::range_cached(disk_id, lba + done, batch) {
            done += batch;
            continue;
        }
        let req = AsyncRequest {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            op: AsyncOp::Prefetch,
            priority: PRIORITY_READAHEAD,
            attachment,
            lba: lba + done,
            count: batch,
            op_kind: super::IO_OP_READAHEAD,
            buffer: AsyncBuffer::Prefetch,
            completion: None,
        };
        if !enqueue(req) {
            return;
        }
        done += batch;
    }
}

extern "C" fn async_io_worker() {
    loop {
        let req = loop {
            {
                let mut queue = QUEUE.lock();
                if let Some(req) = queue.next_for_worker(crate::task::scheduler::current_tid()) {
                    break req;
                }
                crate::task::scheduler::prepare_to_block_current();
            }
            crate::task::scheduler::schedule();
        };
        process_request(req);
    }
}

fn process_request(mut req: AsyncRequest) {
    let was_prefetch = req.op == AsyncOp::Prefetch;
    let bytes = req.count as usize * 512;
    let mut unfinished = false;
    let (ok, completed_bytes) = match req.op {
        AsyncOp::Read => match req.buffer {
            AsyncBuffer::Borrowed { addr, len } if len >= bytes => {
                let buf = unsafe { core::slice::from_raw_parts_mut(addr as *mut u8, bytes) };
                // A prefetch ahead of it in the queue may have read the same.
                let ok = (req.op_kind == super::IO_OP_READAHEAD
                    && crate::fs::blockcache::cached_read(
                        req.attachment.disk, req.lba, req.count, buf,
                    ) == req.count)
                    || super::read_sectors_raw_chunked(
                        req.attachment,
                        req.lba,
                        req.count,
                        buf,
                        req.op_kind,
                    );
                (ok, if ok { bytes } else { 0 })
            }
            _ => (false, 0),
        },
        AsyncOp::Write => match req.buffer {
            AsyncBuffer::Borrowed { addr, len } if len >= bytes => {
                let buf = unsafe { core::slice::from_raw_parts(addr as *const u8, bytes) };
                let ok = super::write_sectors_raw_chunked(
                    req.attachment,
                    req.lba,
                    req.count,
                    buf,
                    req.op_kind,
                );
                (ok, if ok { bytes } else { 0 })
            }
            _ => (false, 0),
        },
        AsyncOp::Prefetch => {
            unfinished = !process_prefetch(&mut req);
            (true, 0)
        }
    };

    // Release the range before publishing completion. A worker that slept
    // on an overlap can now process a newly independent request.
    let wake = {
        let mut queue = QUEUE.lock();
        queue.finish(req.id);
        if queue.pending.len() > 1 {
            queue.take_sleeping_worker()
        } else {
            0
        }
    };
    if wake != 0 {
        crate::task::scheduler::wake_thread(wake);
    }
    if let Some(completion) = req.completion.take() {
        complete(completion, ok, completed_bytes);
    }
    if unfinished {
        enqueue(req);
        return;
    }

    if was_prefetch && !foreground_waiting() {
        crate::task::scheduler::schedule();
    }
}

fn foreground_waiting() -> bool {
    QUEUE
        .lock()
        .pending
        .iter()
        .any(|p| p.op != AsyncOp::Prefetch)
}

/// Returns false if a waiting request comes first. `req` then holds the rest.
fn process_prefetch(req: &mut AsyncRequest) -> bool {
    // Skip speculation if the shared readahead pool is already in use.
    let Some(mut lease) = super::acquire_readahead_slot() else {
        return true;
    };
    let disk = req.attachment.disk;
    loop {
        let batch = req.count.min(PREFETCH_DMA_SECTORS);
        // The reader may have been faster.
        if !crate::fs::blockcache::range_cached(disk, req.lba, batch) {
            let generation = super::disk_write_generation(disk);
            let buf = super::readahead_slot_bytes(&mut lease, batch as usize * 512);
            if !super::read_sectors_raw_chunked(req.attachment, req.lba, batch, buf, req.op_kind) {
                return true;
            }
            super::populate_cached_responsive(disk, req.lba, batch, buf, generation);
        }
        req.lba += batch;
        req.count -= batch;
        if req.count == 0 {
            return true;
        }
        if foreground_waiting() {
            return false;
        }
        crate::task::scheduler::schedule();
    }
}

pub fn stats() -> (u64, u64, u64, u64) {
    (
        SUBMITTED.load(Ordering::Relaxed),
        COMPLETED.load(Ordering::Relaxed),
        DROPPED.load(Ordering::Relaxed),
        FALLBACK_SYNC.load(Ordering::Relaxed),
    )
}

#[cfg(feature = "kunit")]
pub(crate) fn test_io_priority(ctx: &mut crate::kunit::TestContext) {
    fn request(id: u64, op: AsyncOp, lba: u32) -> AsyncRequest {
        AsyncRequest {
            id,
            op,
            attachment: super::Attachment::capture(0),
            lba,
            count: 8,
            op_kind: 0,
            priority: match op {
                AsyncOp::Read => PRIORITY_FOREGROUND,
                AsyncOp::Write => PRIORITY_WRITE,
                AsyncOp::Prefetch => PRIORITY_READAHEAD,
            },
            buffer: AsyncBuffer::Prefetch,
            completion: None,
        }
    }

    ctx.expect_eq(worker_limit(true), 1, "one worker for serialized controllers");
    ctx.expect_eq(
        worker_limit(false),
        WORKER_COUNT,
        "parallel controllers retain concurrency",
    );
    // Two workers. A scheduler overflow wakes 41 while it waits for 42's
    // write. With just one request pending, finish needs no extra wake.
    let mut overlap = AsyncQueue::new();
    overlap.pending.push_back(request(1, AsyncOp::Write, 8));
    ctx.expect_eq(overlap.next_for_worker(42).map(|r| r.id), Some(1), "first writer");
    overlap.pending.push_back(request(2, AsyncOp::Write, 8));
    ctx.expect_true(overlap.next_for_worker(41).is_none(), "blocked on writer");
    ctx.expect_eq(overlap.sleeping_workers, [41, 0], "waiting worker registered");
    overlap.finish(1);
    ctx.expect_eq(overlap.next_for_worker(41).map(|r| r.id), Some(2), "independent wake");
    ctx.expect_true(overlap.next_for_worker(42).is_none(), "first writer now idle");
    overlap.pending.push_back(request(3, AsyncOp::Read, 32));
    ctx.expect_eq(overlap.take_sleeping_worker(), 42, "wake the idle worker");
    ctx.expect_eq(overlap.take_sleeping_worker(), 0, "busy worker no longer listed");
    ctx.expect_eq(overlap.next_for_worker(42).map(|r| r.id), Some(3), "parallel read");

    let mut q = AsyncQueue::new();
    q.pending.push_back(request(1, AsyncOp::Prefetch, 64));
    let adjacent = request(2, AsyncOp::Prefetch, 72);
    let mut other = request(3, AsyncOp::Prefetch, 72);
    other.attachment.generation += 1;
    ctx.expect_true(!q.try_merge_prefetch(&other), "never merge across attachments");
    ctx.expect_true(q.try_merge_prefetch(&adjacent), "merge speculative ranges");
    ctx.expect_eq(q.pending[0].count, 16, "combined sector count");
    q.pending.push_back(request(3, AsyncOp::Write, 8));
    for _ in 0..MAX_READ_BURST {
        q.pending.push_back(request(4, AsyncOp::Read, 16));
        ctx.expect_eq(
            q.pop_best().map(|r| r.id),
            Some(4),
            "read before disjoint write",
        );
        q.finish(4);
    }
    q.pending.push_back(request(5, AsyncOp::Read, 32));
    ctx.expect_eq(q.pop_best().map(|r| r.id), Some(3), "write cannot starve");
    ctx.expect_eq(q.pop_best().map(|r| r.id), Some(5), "disjoint read may run");
    q.finish(5);
    q.pending.push_back(request(6, AsyncOp::Read, 15));
    ctx.expect_true(
        q.pop_best().is_none(),
        "read waits for active overlapping write",
    );
    q.finish(3);
    ctx.expect_eq(q.pop_best().map(|r| r.id), Some(6), "read after completion");
    q.finish(6);
    q.pending
        .push_back(request(7, AsyncOp::Write, u32::MAX - 7));
    q.pending.push_back(request(8, AsyncOp::Read, u32::MAX - 7));
    ctx.expect_eq(
        q.pop_best().map(|r| r.id),
        Some(7),
        "last LBA cannot wrap or reorder",
    );
    q.finish(7);
    ctx.expect_eq(
        q.pop_best().map(|r| r.id),
        Some(8),
        "last foreground request",
    );
    q.finish(8);
    q.pending.push_back(request(9, AsyncOp::Write, 200));
    q.pending.push_back(request(10, AsyncOp::Write, 300));
    ctx.expect_eq(q.pop_best().map(|r| r.id), Some(9), "a write goes before a prefetch");
    q.finish(9);
    ctx.expect_eq(q.pop_best().map(|r| r.id), Some(1), "but only one of them");
    q.finish(1);
    ctx.expect_eq(q.pop_best().map(|r| r.id), Some(10), "then writes continue");
}


#[cfg(feature = "kunit")]
pub(crate) fn test_attachment_change(ctx: &mut crate::kunit::TestContext) {
    // No hardware is registered during the unit phase. Install a synthetic
    // handler outside the physical slot range and replace it before dispatch.
    const DISK: u8 = 255;
    static CALLS: AtomicU32 = AtomicU32::new(0);
    fn read(_: u8, _: u32, _: u32, _: &mut [u8]) -> bool {
        CALLS.fetch_add(1, Ordering::Relaxed);
        true
    }
    fn write(_: u8, _: u32, _: u32, _: &[u8]) -> bool {
        CALLS.fetch_add(1, Ordering::Relaxed);
        true
    }
    super::register_device_io(DISK, read, write);
    let old = super::Attachment::capture(DISK);
    super::unregister_device_io(DISK);
    super::register_device_io(DISK, read, write);
    let new = super::Attachment::capture(DISK);
    CALLS.store(0, Ordering::Relaxed);
    let mut sector = [0; 512];
    ctx.expect_true(!super::read_sectors_raw_for_disk(old, 0, 1, &mut sector), "reject delayed read");
    ctx.expect_true(!super::write_sectors_raw_for_disk(old, 0, 1, &sector), "reject delayed write");
    ctx.expect_eq(CALLS.load(Ordering::Relaxed), 0, "replacement untouched");
    ctx.expect_true(super::read_sectors_raw_for_disk(new, 0, 1, &mut sector), "new handler readable");
    ctx.expect_eq(CALLS.load(Ordering::Relaxed), 1, "new read dispatched once");
    super::unregister_device_io(DISK);
}
