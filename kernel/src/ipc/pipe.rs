//! Named kernel pipes -- byte-buffer IPC with string names for discoverability.
//!
//! Pipes serve as unidirectional byte streams identified by human-readable names.
//! Any process can open, read from, or write to a pipe by name, making them useful
//! for stdout/stdin routing, application-level IPC, and system monitoring channels.

use crate::sync::spinlock::Spinlock;
use alloc::collections::VecDeque;
use alloc::vec::Vec;

const MAX_PIPE_NAME: usize = 64;
const MAX_PIPE_BUFFER: usize = 256 * 1024;
const ATOMIC_WRITE_LIMIT: usize = 64 * 1024;

struct Pipe {
    id: u32,
    name: [u8; MAX_PIPE_NAME],
    name_len: usize,
    buffer: VecDeque<u8>,
    /// Writer side finished: a blocking reader sees EOF once the buffer drains.
    eof: bool,
    /// Reader side exited: writers must stop instead of waiting for space.
    reader_gone: bool,
    readers: Vec<u32>,
    guard: Guard,
}

/// Some services decide by the thread that a request names, so the kernel
/// checks that it belongs to the sender's process. Nobody else can take the requests or read
/// the answers.
#[derive(Clone, Copy, PartialEq)]
enum Guard {
    None,
    /// The requests to a service.
    Requests { image: u32, open: Option<Unfinished> },
    /// The answers of a service to one process, named by its first thread.
    Answers { image: u32, owner: u32 },
}

/// A request that did not fit into the pipe yet.
#[derive(Clone, Copy, PartialEq)]
struct Unfinished {
    sender: u32,
    /// Tick of its last part.
    since: u32,
}

/// Pipe of a service, start of the names of its answers, number of its program.
const SERVICES: [(&str, &str, u32); 4] = [
    ("keyringd", "keyring-", 11),
    ("contactsd", "contacts-", 18),
    ("certd", "certd-", 19),
    ("confd", "confd-", 29),
];

/// Whether a write to the pipe of a service may go on.
#[derive(Debug, PartialEq)]
pub(crate) enum Turn {
    Now,
    /// The unfinished request of somebody who stopped comes first.
    Over,
    Later,
    Never,
}

impl Guard {
    /// The guard of a new pipe, None if the caller must not create it.
    fn of(name: &str) -> Option<Self> {
        use crate::task::scheduler;
        for (service, answers, image) in SERVICES {
            if name == service {
                return (scheduler::current_system_image() == image).then_some(Self::Requests { image, open: None });
            }
            if let Some(rest) = name.strip_prefix(answers) {
                let tid = scheduler::current_tid();
                let named = rest.split_once('-').and_then(|(tid, _)| tid.parse().ok());
                return (named == Some(tid)).then(|| Self::Answers { image, owner: process(tid) });
            }
        }
        Some(Self::None)
    }

    fn may_read(self) -> bool {
        use crate::task::scheduler;
        match self {
            Self::None => true,
            Self::Requests { image, .. } => scheduler::current_system_image() == image,
            Self::Answers { owner, .. } => process(scheduler::current_tid()) == owner,
        }
    }

    fn turn(self, data: &[u8]) -> Turn {
        use crate::task::scheduler;
        match self {
            Self::None => Turn::Now,
            Self::Requests { open, .. } => {
                let open = open.map(|open| {
                    // Nobody waits for a sender that has ended.
                    let gone = scheduler::process_of(open.sender).is_none();
                    (open.sender, if gone { u32::MAX } else { now().wrapping_sub(open.since) })
                });
                let tid = scheduler::current_tid();
                turn_of(data, tid, |named| scheduler::process_of(named).is_some() && process(named) == process(tid), open)
            }
            Self::Answers { image, .. } if scheduler::current_system_image() == image => Turn::Now,
            Self::Answers { .. } => Turn::Never,
        }
    }

    /// Remember whether the request is complete.
    fn wrote(&mut self, part: &[u8]) {
        if let Self::Requests { open, .. } = self {
            let sender = crate::task::scheduler::current_tid();
            *open = (part.last() != Some(&b'\n')).then(|| Unfinished { sender, since: now() });
        }
    }
}

fn now() -> u32 {
    crate::arch::hal::timer_current_ticks()
}

fn process(tid: u32) -> u32 {
    crate::task::scheduler::process_of(tid).map_or(tid, |process| process.leader)
}

/// A request is one line that starts with the number of its sender. A large
/// one arrives in parts. `mate` tells whether a number is another thread of the
/// same process, because threads share their connection. `open` is who sent the
/// last part and how many ticks ago.
pub(crate) fn turn_of(data: &[u8], tid: u32, mate: impl Fn(u32) -> bool, open: Option<(u32, u32)>) -> Turn {
    const PATIENCE: u32 = 10_000;
    if data.iter().position(|&b| b == b'\n').is_some_and(|line| line + 1 != data.len()) {
        return Turn::Never;
    }
    if open.is_some_and(|(sender, _)| sender == tid) {
        return Turn::Now;
    }
    let named = data.split(|&b| b == b'\t').next().filter(|sender| sender.len() < data.len());
    let named = named.and_then(|s| core::str::from_utf8(s).ok()).and_then(|s| s.parse::<u32>().ok());
    if !named.is_some_and(|named| named == tid || mate(named)) {
        return Turn::Never;
    }
    match open {
        None => Turn::Now,
        Some((_, ticks)) if ticks > PATIENCE => Turn::Over,
        Some(_) => Turn::Later,
    }
}

impl Pipe {
    fn name_str(&self) -> &str {
        core::str::from_utf8(&self.name[..self.name_len]).unwrap_or("???")
    }
}

static PIPES: Spinlock<Vec<Pipe>> = Spinlock::new(Vec::new());
static NEXT_PIPE_ID: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(1);

/// Create a new named pipe. Returns a unique pipe ID, 0 for a name that is
/// reserved for another program.
///
/// If a stale pipe with the same name exists, replace it.  The old
/// implementation allowed duplicate names, which made `open(name)` return the
/// first stale pipe and could silently route replies into a dead buffer.
pub fn create(name: &str) -> u32 {
    let Some(guard) = Guard::of(name) else { return 0 };
    let id = NEXT_PIPE_ID.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    let mut name_buf = [0u8; MAX_PIPE_NAME];
    let len = name.len().min(MAX_PIPE_NAME - 1);
    name_buf[..len].copy_from_slice(&name.as_bytes()[..len]);

    let mut pipes = PIPES.lock();
    let replaced = pipes.iter().position(|p| pipe_name_eq(p, &name_buf, len)).map(|index| {
        wake_readers(&mut pipes[index]);
        pipes.swap_remove(index)
    });
    pipes.push(Pipe {
        id,
        name: name_buf,
        name_len: len,
        buffer: VecDeque::new(),
        eof: false,
        reader_gone: false,
        readers: Vec::new(),
        guard,
    });
    drop(pipes);
    drop(replaced);
    id
}

/// Mark the writer side of a pipe as finished. Blocking stdin readers then
/// return 0 (EOF) once the buffered data is consumed.
pub fn set_eof(pipe_id: u32) {
    let mut pipes = PIPES.lock();
    if let Some(pipe) = pipes.iter_mut().find(|p| p.id == pipe_id) {
        pipe.eof = true;
        wake_readers(pipe);
    }
}

/// Mark the reader side of a pipe as gone (its consumer exited).
pub fn set_reader_gone(pipe_id: u32) {
    let mut pipes = PIPES.lock();
    if let Some(pipe) = pipes.iter_mut().find(|p| p.id == pipe_id) {
        pipe.reader_gone = true;
        wake_readers(pipe);
    }
}

/// True if the pipe is gone or its reader exited (writes can never be consumed).
pub fn is_reader_gone(pipe_id: u32) -> bool {
    let pipes = PIPES.lock();
    pipes
        .iter()
        .find(|p| p.id == pipe_id)
        .map(|p| p.reader_gone)
        .unwrap_or(true)
}

/// True if the writer finished and no buffered data remains.
pub fn is_eof_drained(pipe_id: u32) -> bool {
    let pipes = PIPES.lock();
    pipes
        .iter()
        .find(|p| p.id == pipe_id)
        .map(|p| p.eof && p.buffer.is_empty())
        .unwrap_or(false)
}

/// Inspect a terminal input queue without consuming its contents.
pub(crate) fn bytes_available(pipe_id: u32) -> u32 {
    PIPES.lock().iter().find(|p| p.id == pipe_id)
        .map_or(0, |p| p.buffer.len().min(u32::MAX as usize) as u32)
}

/// Open an existing pipe by name. Returns pipe_id or 0 if not found.
pub fn open(name: &str) -> u32 {
    let pipes = PIPES.lock();
    for pipe in pipes.iter() {
        if pipe.name_str() == name {
            return pipe.id;
        }
    }
    0
}

/// Write data into a pipe buffer. Returns bytes written, 0 when a bounded pipe
/// cannot accept an atomic message yet, or u32::MAX if the pipe is not found.
///
/// Small writes are all-or-nothing so line/RPC messages cannot be silently
/// truncated.  Very large writes may be accepted partially, matching the old
/// byte-stream behavior used by stdout-style pipes.
pub fn write(pipe_id: u32, data: &[u8]) -> u32 {
    write_inner(pipe_id, data, true)
}

/// Write data without running PTY input notifications.
///
/// PTY slave output is itself written through named pipes. If that output were
/// to run the master-input notification path while the PTY lock is already
/// held, immediate echo can either recurse into the line discipline or lose the
/// wakeup through a non-blocking lock attempt.
pub fn write_no_pty_notify(pipe_id: u32, data: &[u8]) -> u32 {
    write_inner(pipe_id, data, false)
}

fn write_inner(pipe_id: u32, data: &[u8], notify_pty: bool) -> u32 {
    if data.is_empty() {
        return 0;
    }

    let written = {
        let mut pipes = PIPES.lock();
        if let Some(pipe) = pipes.iter_mut().find(|p| p.id == pipe_id) {
            match pipe.guard.turn(data) {
                Turn::Now => {}
                Turn::Over => {
                    pipe.buffer.push_back(b'\n');
                    pipe.guard.wrote(b"\n");
                }
                Turn::Later => return 0,
                Turn::Never => return u32::MAX,
            }
            let available = MAX_PIPE_BUFFER.saturating_sub(pipe.buffer.len());
            if data.len() <= ATOMIC_WRITE_LIMIT && available < data.len() {
                return 0;
            }
            let n = data.len().min(available);
            if n == 0 {
                return 0;
            }
            pipe.buffer.extend(&data[..n]);
            pipe.guard.wrote(&data[..n]);
            wake_readers(pipe);
            n as u32
        } else {
            return u32::MAX;
        }
    };

    if notify_pty && written != u32::MAX && written != 0 {
        crate::ipc::pty::notify_input_pipe_written(pipe_id);
    }

    written
}

/// Write all of `data` to the output pipe of a program, 0 for none. A full
/// pipe blocks the writer until the reader drains it. Stops if the reader
/// exited or the pipe was destroyed. False if nobody reads it any more.
/// Output into a pipe that was destroyed for another reason, like the one of
/// a closed terminal, goes nowhere without an error: services outlive it.
pub fn write_all(pipe_id: u32, mut data: &[u8], notify_pty: bool) -> bool {
    let unread = || {
        pipe_id == UNREAD || PIPES.lock().iter().any(|pipe| pipe.id == pipe_id && pipe.reader_gone)
    };
    if unread() {
        return false;
    }
    while pipe_id != 0 && !data.is_empty() {
        match write_inner(pipe_id, data, notify_pty) {
            u32::MAX => break,
            0 => {
                if is_reader_gone(pipe_id) || crate::task::scheduler::user_retirement_requested() {
                    break;
                }
                let wake_at = crate::arch::hal::timer_current_ticks().wrapping_add(1);
                crate::task::scheduler::sleep_until(wake_at);
            }
            n => data = &data[n as usize..],
        }
    }
    // The pipe can be closed by now if its reader ended meanwhile.
    data.is_empty() || !unread() && crate::task::scheduler::current_thread_stdout_pipe() != UNREAD
}

/// Stands for the output of a program whose reader has ended. It stays when
/// the pipe itself is closed, and the children of the program inherit it.
pub const UNREAD: u32 = u32::MAX;

/// Read available data from a pipe. Returns bytes read, or u32::MAX if pipe not found.
/// Non-blocking: returns 0 if the pipe is empty.
pub fn read(pipe_id: u32, buf: &mut [u8]) -> u32 {
    // The full destination is available here, so a retry is never needed.
    read_if_fits(pipe_id, buf, buf.len()).unwrap_or(u32::MAX)
}

/// Read up to `limit` bytes if the whole result fits `scratch`. None means
/// the caller needs a larger buffer. In that case leave the FIFO untouched,
/// so the caller can allocate outside the pipe lock and retry a normal read.
pub(crate) fn read_if_fits(pipe_id: u32, scratch: &mut [u8], limit: usize) -> Option<u32> {
    if limit == 0 {
        return Some(0);
    }

    let mut pipes = PIPES.lock();
    if let Some(pipe) = pipes.iter_mut().find(|p| p.id == pipe_id) {
        if !pipe.guard.may_read() {
            return Some(u32::MAX);
        }
        let n = pipe.buffer.len().min(limit);
        if n == 0 {
            return Some(0);
        }
        let buf = scratch.get_mut(..n)?;
        let (front, back) = pipe.buffer.as_slices();
        let from_front = n.min(front.len());
        buf[..from_front].copy_from_slice(&front[..from_front]);
        if from_front < n {
            let from_back = n - from_front;
            buf[from_front..n].copy_from_slice(&back[..from_back]);
        }
        pipe.buffer.drain(..n);
        Some(n as u32)
    } else {
        Some(u32::MAX)
    }
}

/// Clear a pipe's buffer (for overwrite-style pipes like cpu_load).
pub fn clear(pipe_id: u32) {
    let mut pipes = PIPES.lock();
    if let Some(pipe) = pipes.iter_mut().find(|p| p.id == pipe_id) {
        pipe.buffer.clear();
    }
}

/// Close and destroy a pipe, freeing its buffer.
pub fn close(pipe_id: u32) {
    let mut pipes = PIPES.lock();
    if let Some(index) = pipes.iter().position(|p| p.id == pipe_id && p.guard.may_read()) {
        wake_readers(&mut pipes[index]);
        let gone = pipes.swap_remove(index);
        drop(pipes);
        drop(gone);
        crate::ipc::pty::input_closed(pipe_id);
    }
}

/// Taken off the list and woken under one lock, so with interrupts off. A
/// thread that ended between the two would leave the readers asleep for good,
/// they have no time limit. `wait_readable` takes the locks in the same order.
fn wake_readers(pipe: &mut Pipe) {
    for tid in pipe.readers.drain(..) {
        crate::task::scheduler::wake_thread(tid);
    }
}

/// Readiness is advisory. Another reader may consume the data first.
/// Register and mark blocked under the same lock used by writers and close.
pub fn wait_readable(pipe_id: u32) -> u32 {
    use crate::task::scheduler;
    let tid = scheduler::current_tid();
    loop {
        let mut pipes = PIPES.lock();
        let Some(pipe) = pipes.iter_mut().find(|p| p.id == pipe_id) else {
            return u32::MAX;
        };
        // A signal or unrelated wake can leave the registration intact.
        pipe.readers.retain(|&reader| reader != tid);
        if !pipe.buffer.is_empty() {
            return 1;
        }
        if pipe.eof || pipe.reader_gone {
            return 0;
        }
        pipe.readers.push(tid);
        scheduler::prepare_to_block_current();
        drop(pipes);
        scheduler::schedule();
    }
}

pub fn cancel_wait(tid: u32) {
    for pipe in PIPES.lock().iter_mut() {
        pipe.readers.retain(|&reader| reader != tid);
    }
}

/// Snapshot of a pipe's state for debug listing and inspection.
pub struct PipeInfo {
    /// Unique pipe identifier.
    pub id: u32,
    /// Pipe name as a null-terminated byte array.
    pub name: [u8; MAX_PIPE_NAME],
    /// Length of the name in bytes (excluding null terminator).
    pub name_len: usize,
    /// Number of bytes currently in the pipe's buffer.
    pub buffered: usize,
}

/// Lock-free check if the pipe lock is currently held.
pub fn is_pipe_locked() -> bool {
    PIPES.is_locked()
}

/// List all open pipes (for debug/inspection).
pub fn list() -> Vec<PipeInfo> {
    let pipes = PIPES.lock();
    pipes
        .iter()
        .map(|p| PipeInfo {
            id: p.id,
            name: p.name,
            name_len: p.name_len,
            buffered: p.buffer.len(),
        })
        .collect()
}

fn pipe_name_eq(pipe: &Pipe, name: &[u8; MAX_PIPE_NAME], name_len: usize) -> bool {
    pipe.name_len == name_len && pipe.name[..name_len] == name[..name_len]
}
