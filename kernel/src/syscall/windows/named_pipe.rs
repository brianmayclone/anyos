//! Local Win64 message and byte pipes. Only handles own endpoints. Registry and
//! peer references are weak, so closing the last handle retires that end.
use super::{
    handles::{self, Object},
    queue_output::Output,
    read_user_utf16_z, security,
    waits::{self, News, Sleeper},
    Spinlock,
};
use crate::syscall::handlers::{
    helpers::{copy_to_user_bytes, copy_user_bytes},
    sys_uptime_ms,
};
use crate::task::scheduler::{current_thread_uid, user_retirement_requested};
use alloc::{
    collections::VecDeque,
    string::String,
    sync::{Arc, Weak},
    vec::Vec,
};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

// Bytes that wait in one direction before a writer has to wait as well.
const MAX: usize = 256 * 1024;
// A reader finds what one write to a byte pipe brought in one piece, even if
// it is more than MAX. Still longer writes go in parts as the reader takes
// them. A message longer than MAX goes into an empty pipe.
const MAX_WHOLE: usize = 2 * 1024 * 1024;
const MAX_MESSAGE: usize = 16 * 1024 * 1024;
static SERVERS: Spinlock<Vec<Weak<End>>> = Spinlock::new(Vec::new());
static REQUEST: AtomicU64 = AtomicU64::new(1);

/// For the pipes with requests of this process that nobody waits for in the
/// kernel
fn own_news() -> News {
    News::of_process(handles::current_identity().map_or(0, |id| id.0))
}

/// Where those sleep who wait for a server that listens
fn doorstep() -> usize {
    &SERVERS as *const _ as usize
}

/// Data that waits, without the part that was read
struct Chunk {
    data: Vec<u8>,
    read: usize,
}

impl Chunk {
    fn rest(&self) -> &[u8] {
        &self.data[self.read..]
    }

    fn append(&mut self, more: &[u8]) -> Result<(), u32> {
        if self.read > self.data.len() / 2 {
            self.data.drain(..self.read);
            self.read = 0;
        }
        self.data.try_reserve(more.len()).map_err(|_| 8u32)?;
        self.data.extend_from_slice(more);
        Ok(())
    }
}

fn waiting_bytes(queue: &VecDeque<Chunk>) -> usize {
    queue.iter().map(|chunk| chunk.rest().len()).sum()
}

#[derive(Default)]
struct Channel {
    client: Option<Weak<End>>,
    listening: bool,
    request: u64,
    queue: [VecDeque<Chunk>; 2],
    /// Who opened the client end. Stays until the server disconnects.
    caller: Option<Caller>,
}

/// The identity a server can take on with ImpersonateNamedPipeClient
#[derive(Clone, Copy)]
struct Caller {
    principal: u32,
    /// SecurityAnonymous (0) to SecurityImpersonation (2), as the client allows
    level: u32,
    limits: crate::task::restriction::Restriction,
}

/// The impersonation level in the flags of CreateFile
fn allowed_level(flags: u32) -> u32 {
    const SECURITY_SQOS_PRESENT: u32 = 0x10_0000;
    // Delegation concerns other computers. Here it means impersonation.
    if flags & SECURITY_SQOS_PRESENT == 0 { 2 } else { (flags >> 16 & 3).min(2) }
}

pub(super) struct End {
    policy: security::Policy,
    uid: u16,
    /// See `security::Names`.
    shared: bool,
    gid: u16,
    pid: u32,
    name: String,
    // As given by the server, for FileNameInfo.
    title: String,
    limit: u32,
    pub(super) overlapped: bool,
    ticket: u64,
    byte_stream: bool,
    // PIPE_ACCESS_INBOUND (1) lets data in, PIPE_ACCESS_OUTBOUND (2) out.
    direction: u32,
    // Read mode of this end. A message pipe may also be read as bytes.
    read_messages: AtomicBool,
    // PIPE_NOWAIT: nothing on this end waits.
    nowait: AtomicBool,
    // A wait for the handle itself: the last transfer without an event of its
    // own has ended. Clear while an overlapped operation is under way.
    signaled: AtomicBool,
    /// The process with overlapped requests on this end, or 0
    follower: AtomicU32,
    sizes: [u32; 2],
    timeout: u32,
    server: Option<Weak<End>>,
    // Reads of this end that wait in the kernel, and data that outlives the
    // connection: replies to such reads, or the rest after a server closed.
    waiting: AtomicU32,
    delivered: Spinlock<VecDeque<Chunk>>,
    channel: Spinlock<Channel>,
}

fn publish(end: Arc<End>, inherit: bool) -> Result<u64, u32> {
    match handles::open_slot(Object::Pipe(end), Some(inherit)) {
        0 => Err(4),
        h => Ok(h),
    }
}

pub(super) fn lookup(h: u64) -> Option<Arc<End>> {
    if !handles::is_object_handle(h) {
        return None;
    }
    match handles::lookup(h)? {
        Object::Pipe(e) => Some(e),
        _ => None,
    }
}

pub(super) fn local(path: &str) -> bool {
    path.get(..9)
        .is_some_and(|p| [r"\\.\pipe\", r"\\?\pipe\"].iter().any(|start| p.eq_ignore_ascii_case(start)))
}

/// Steps of a connection for the verbose log. Transfers appear only if they fail.
fn note(what: &str, end: &End, detail: u32) {
    let pid = handles::current_identity().map_or(0, |(pid, _)| pid);
    crate::serial_verbose_println!("wxe pipe: P{} {} {} {}", pid, what, &end.title[1..], detail);
}

/// One name per instance the current user can see, as the servers gave it
pub(super) fn names() -> Vec<String> {
    let space = security::Names::current();
    let list = SERVERS.lock();
    list.iter()
        .filter_map(Weak::upgrade)
        .filter(|server| space.finds(server.uid, server.shared))
        .map(|server| String::from(&server.title[1..]))
        .collect()
}

fn name(s: &str) -> Result<String, u32> {
    if !local(s) || s.len() <= 9 || s.encode_utf16().count() > 256 {
        return Err(123);
    }
    Ok(s[9..].to_uppercase())
}

fn create(ptr: u64, options: u64, attrs: u64) -> Result<u64, u32> {
    let full = read_user_utf16_z(ptr, 257).ok_or(123u32)?;
    let path = name(&full)?;
    let (sd, inherit) = security::attributes(attrs)?;
    let policy = security::Policy::capture(sd, security::Kind::Pipe)?;
    let bytes = copy_user_bytes(options, 24, 24).ok_or(998u32)?;
    let arg = |i: usize| u32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
    let (flags, mode, limit) = (arg(0), arg(1), arg(2));
    if limit == 0 || limit > 255 {
        return Err(87);
    }
    // PIPE_REJECT_REMOTE_CLIENTS is implicit for all local endpoints.
    // The rights to change the descriptor have no use, as it is fixed.
    // FILE_FLAG_WRITE_THROUGH is as well: a write reaches the peer at once.
    const WRITE_THROUGH: u32 = 0x8000_0000;
    const OVERLAPPED: u32 = 0x4000_0000;
    const FIRST_INSTANCE: u32 = 0x0008_0000;
    const DESCRIPTOR_RIGHTS: u32 = 0x010c_0000;
    let direction = flags & 3;
    if direction == 0 || mode & 6 == 2 {
        return Err(87); // Byte pipes cannot be read as messages.
    }
    if flags & !(WRITE_THROUGH | OVERLAPPED | FIRST_INSTANCE | DESCRIPTOR_RIGHTS | 3) != 0 || mode & !(8 | 7) != 0 {
        crate::serial_println!("wxe: pipe flags {:#x} mode {:#x} are not supported", flags, mode);
        return Err(50);
    }
    let uid = current_thread_uid();
    let pid = handles::current_identity().ok_or(6u32)?.0;
    let size = |v: u32| if v == 0 { 4096 } else { v.min(MAX as u32) };
    let (_, gid, limits) = crate::task::scheduler::current_thread_credentials();
    let logged_in = security::authenticated(uid);
    let space = security::Names::current();
    let end = Arc::new(End {
        policy,
        uid,
        shared: space.shares_pipes(),
        gid,
        pid,
        name: path,
        title: String::from(&full[8..]),
        limit,
        overlapped: flags & 0x4000_0000 != 0,
        ticket: REQUEST.fetch_add(1, Ordering::Relaxed),
        byte_stream: mode & 4 == 0,
        direction,
        read_messages: AtomicBool::new(mode & 2 != 0),
        nowait: AtomicBool::new(mode & 1 != 0),
        signaled: AtomicBool::new(true),
        follower: AtomicU32::new(0),
        sizes: [size(arg(3)), size(arg(4))],
        timeout: if arg(5) == 0 { 50 } else { arg(5) },
        server: None,
        waiting: AtomicU32::new(0),
        delivered: Spinlock::new(VecDeque::new()),
        channel: Spinlock::new(Channel {
            listening: true,
            ..Channel::default()
        }),
    });
    {
        let mut list = SERVERS.lock();
        list.retain(|w| w.strong_count() > 0);
        if list.len() >= 512 {
            return Err(8);
        }
        let mut count = 0;
        for other in list.iter().filter_map(Weak::upgrade) {
            if !space.finds(other.uid, other.shared) || other.name != end.name {
                continue;
            }
            // New instances require FILE_CREATE_PIPE_INSTANCE. A descriptor
            // may narrow the same-user namespace, never widen it. The other
            // account that manages the machine needs a list that allows it, or
            // it could answer in place of the server.
            if other.uid != uid && !other.policy.explicit()
                || !other.policy.permits_sync(other.uid, uid, gid, limits, logged_in, 4)
                || flags & 0x80000 != 0 || other.limit != limit || other.timeout != end.timeout
                || other.byte_stream != end.byte_stream || other.direction != end.direction {
                return Err(5);
            }
            count += 1;
        }
        if count >= limit {
            return Err(231);
        }
        list.push(Arc::downgrade(&end));
    }
    note("creates", &end, flags);
    let handle = publish(end, inherit)?;
    waits::wake(doorstep());
    Ok(handle)
}

pub(super) fn client(path: &str, access: u32, mode: u64, flags: u32) -> Result<u64, u32> {
    let overlapped = flags & 0x4000_0000 != 0;
    if !super::super::syscall_capability_allowed(super::super::SYS_PIPE2) {
        return Err(5);
    }
    // libuv opens a pipe like a file that it writes anew. The pipe is there
    // already, so all of these only open it.
    if !(2..=5).contains(&mode) {
        return Err(50);
    }
    let key = name(path)?;
    let uid = current_thread_uid();
    let pid = handles::current_identity().ok_or(6u32)?.0;
    let (_, gid, limits) = crate::task::scheduler::current_thread_credentials();
    let logged_in = security::authenticated(uid);
    let required = security::Kind::Pipe.access(access).ok_or(5u32)?;
    let direction = u32::from(required & 1 != 0) | u32::from(required & 2 != 0) << 1;
    // FILE_GENERIC_WRITE contains FILE_CREATE_PIPE_INSTANCE, which only counts
    // for another server. A client that writes does not need it.
    let required = required & !4;
    let mut error = 2u32;
    let space = security::Names::current();
    // A setup program that has asked for an administrator talks to its approved
    // part through a pipe of its own.
    let asker = crate::task::scheduler::current_asker();
    let endpoint = {
        let list = SERVERS.lock();
        let mut found = None;
        for server in list.iter().filter_map(Weak::upgrade) {
            let known = space.finds(server.uid, server.shared) || asker != 0 && server.uid == asker;
            if !known || key != server.name {
                continue;
            }
            if !server.policy.permits_sync(server.uid, uid, gid, limits, logged_in, required) {
                error = 5;
                continue;
            }
            // The client reads what goes out of the server and vice versa.
            let offered = server.direction >> 1 | (server.direction & 1) << 1;
            if direction & !offered != 0 {
                error = 5;
                continue;
            }
            error = 231;
            let mut chan = server.channel.lock();
            if !chan.listening || chan.client.is_some() {
                continue;
            }
            let peer = Arc::new(End {
                policy: security::Policy::standard(security::MandatoryLabel::absent(security::Kind::Pipe)),
                uid,
                shared: false,
                gid,
                pid,
                name: String::new(),
                title: server.title.clone(),
                limit: server.limit,
                overlapped,
                ticket: REQUEST.fetch_add(1, Ordering::Relaxed),
                byte_stream: server.byte_stream,
                direction: direction,
                read_messages: AtomicBool::new(!server.byte_stream),
                nowait: AtomicBool::new(false),
                signaled: AtomicBool::new(true),
                follower: AtomicU32::new(0),
                sizes: server.sizes,
                timeout: server.timeout,
                server: Some(Arc::downgrade(&server)),
                waiting: AtomicU32::new(0),
                delivered: Spinlock::new(VecDeque::new()),
                channel: Spinlock::new(Channel::default()),
            });
            chan.client = Some(Arc::downgrade(&peer));
            chan.listening = false;
            chan.caller = Some(Caller {
                principal: u32::from(uid) | u32::from(gid) << 16,
                level: allowed_level(flags),
                limits,
            });
            drop(chan);
            found = Some((server, peer));
            break;
        }
        found.ok_or(error)?
    };
    let (server, endpoint) = endpoint;
    server.changed();
    note("opens", &endpoint, access);
    publish(endpoint, false)
}

/// Name the first refused opens in the log. A client that polls for its server
/// must not fill it.
pub(super) fn refused(path: &str, error: u32) {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    if COUNT.load(Ordering::Relaxed) < 64 && COUNT.fetch_add(1, Ordering::Relaxed) < 64 {
        crate::serial_println!("wxe: pipe not opened (error {}): {}", error, path);
    }
}

fn ready(path: u64, ms: u32) -> Result<u64, u32> {
    let key = name(&read_user_utf16_z(path, 257).ok_or(123u32)?)?;
    let start = sys_uptime_ms();
    let space = security::Names::current();
    let places = [doorstep()];
    let sleeper = Sleeper::new(&places);
    let asker = crate::task::scheduler::current_asker();
    loop {
        sleeper.look();
        let mut timeout = None;
        {
            let list = SERVERS.lock();
            for server in list.iter().filter_map(Weak::upgrade) {
                let known = space.finds(server.uid, server.shared) || asker != 0 && server.uid == asker;
                if !known || key != server.name {
                    continue;
                }
                if server.channel.lock().listening {
                    return Ok(1);
                }
                timeout = Some(if ms == 0 { server.timeout } else { ms });
            }
        }
        let limit = timeout.ok_or(2u32)?;
        let left = waits::pause(start, limit).ok_or(121u32)?;
        if user_retirement_requested() {
            return Err(995);
        }
        sleeper.rest(left);
    }
}

pub(super) fn command(op: u64, h: u64, arg: u64, attrs: u64) -> Result<u64, u32> {
    if op == 0 {
        return create(h, arg, attrs);
    }
    if op == 4 {
        return ready(h, arg as u32);
    }
    if op == 19 {
        // Wait until something has happened to these pipes since the count
        // `arg`. Returns the count for the next time.
        let news = own_news();
        news.wait(arg as u32, attrs as u32);
        return Ok(u64::from(news.count()));
    }
    if op == 20 {
        own_news().tell();
        return Ok(1);
    }
    let Some(end) = lookup(h) else {
        // An anonymous pipe carries bytes and waits, which can be asked for.
        let anonymous = op == 10 && super::map_fd_handle(h).and_then(super::sharing::pipe_rights).is_some();
        return if !anonymous { Err(6) } else if arg == 0 { Ok(1) } else { Err(if arg & 1 != 0 { 50 } else { 87 }) };
    };
    if matches!(op, 1 | 2 | 9 | 16) {
        // Before the attempt, so that whatever changes afterwards is told.
        end.follower.store(handles::current_identity().map_or(0, |id| id.0), Ordering::SeqCst);
    }
    // A deferred read must never consume data on a replacement endpoint
    // if another thread closed and reused this numeric handle.
    if op == 8 && end.overlapped {
        return Ok(end.ticket);
    }
    if op == 9 && end.overlapped {
        if end.ticket != arg {
            return Err(995);
        }
        let buf = super::read_user_u64(attrs).ok_or(998u32)?;
        let len = attrs.checked_add(8).and_then(super::read_user_u32).ok_or(998u32)?;
        let (bytes, more) = end.transfer(buf, len, false)?;
        return Ok((1 << 32) | ((more as u64) << 33) | u64::from(bytes));
    }
    if op == 16 && end.overlapped {
        // The part of a write that fits now. The caller keeps the rest.
        if end.ticket != arg {
            return Err(995);
        }
        let buf = super::read_user_u64(attrs).ok_or(998u32)?;
        let len = attrs.checked_add(8).and_then(super::read_user_u32).ok_or(998u32)?;
        return end.transfer(buf, len, true).map(|(bytes, _)| (1 << 32) | u64::from(bytes));
    }
    if op == 17 && end.overlapped {
        // Start (0) or end (1) of an operation, for waits on the handle.
        if end.ticket != arg {
            return Err(995);
        }
        end.signaled.store(attrs != 0, Ordering::Release);
        if attrs != 0 {
            waits::wake(Arc::as_ptr(&end) as usize);
        }
        return Ok(1);
    }
    if op == 15 {
        return Ok(1); // It is a named pipe.
    }
    if op == 14 {
        // PeekNamedPipe: address and size of the buffer, then the results
        let buf = super::read_user_u64(arg).ok_or(998u32)?;
        let room = arg.checked_add(8).and_then(super::read_user_u32).ok_or(998u32)?;
        let mut bytes = [0u8; 12];
        for (out, value) in bytes.chunks_exact_mut(4).zip(end.peek(buf, room)?) {
            out.copy_from_slice(&value.to_le_bytes());
        }
        return if copy_to_user_bytes(attrs, &bytes, 12) { Ok(1) } else { Err(998) };
    }
    if op == 12 {
        // TransactNamedPipe: one message out, then its reply.
        let field = |i: u64| arg.checked_add(i * 8).and_then(super::read_user_u64).ok_or(998u32);
        let (out, out_len, reply, reply_len) = (field(0)?, field(1)? as u32, field(2)?, field(3)? as u32);
        if !end.read_messages.load(Ordering::Acquire) {
            return Err(230); // ERROR_BAD_PIPE
        }
        end.waiting.fetch_add(1, Ordering::AcqRel);
        let result = end.wait_transfer(out, out_len, true)
            .and_then(|_| end.wait_transfer(reply, reply_len, false));
        end.waiting.fetch_sub(1, Ordering::AcqRel);
        match result {
            Ok((bytes, _)) => note("got a reply on", &end, bytes),
            Err(error) => note("got no reply on", &end, error),
        }
        let (bytes, more) = result?;
        return Ok((1 << 32) | ((more as u64) << 33) | u64::from(bytes));
    }
    if op == 10 {
        // SetNamedPipeHandleState
        if arg & !3 != 0 {
            return Err(87);
        }
        if arg & 2 != 0 && end.byte_stream {
            return Err(87);
        }
        end.read_messages.store(arg & 2 != 0, Ordering::Release);
        end.nowait.store(arg & 1 != 0, Ordering::Release);
        return Ok(1);
    }
    if op == 11 {
        // Type, both buffer sizes, instance limit, state and instance count.
        let server = end.owner()?;
        let instances = SERVERS.lock().iter().filter_map(Weak::upgrade)
            .filter(|s| (s.uid == server.uid || s.shared && server.shared) && s.name == server.name).count() as u32;
        let info = [
            u32::from(end.server.is_none()) | u32::from(!end.byte_stream) << 2,
            end.sizes[0], end.sizes[1], end.limit,
            u32::from(end.read_messages.load(Ordering::Acquire)) << 1
                | u32::from(end.nowait.load(Ordering::Acquire)), instances,
        ];
        let mut bytes = [0u8; 24];
        for (out, value) in bytes.chunks_exact_mut(4).zip(info) {
            out.copy_from_slice(&value.to_le_bytes());
        }
        return if copy_to_user_bytes(arg, &bytes, 24) { Ok(1) } else { Err(998) };
    }
    if op == 13 {
        // Descriptor: the parts asked for are in the upper half, the room in
        // the lower. Both ends show the one the server gave the pipe.
        let server = end.owner()?;
        let sd = server.policy.describe(security::Kind::Pipe, server.uid, server.gid, (attrs >> 32) as u32);
        if sd.len() <= attrs as u32 as usize && !copy_to_user_bytes(arg, &sd, sd.len()) {
            return Err(998);
        }
        return Ok(sd.len() as u64);
    }
    if op == 5 || op == 6 {
        let server = end.owner()?;
        let chan = server.channel.lock();
        end.validate(&chan)?;
        return if op == 5 {
            Ok(server.pid as u64)
        } else {
            Ok(chan
                .client
                .as_ref()
                .and_then(Weak::upgrade)
                .ok_or(233u32)?
                .pid as u64)
        };
    }
    if end.server.is_some() {
        return Err(5);
    }
    let mut ch = end.channel.lock();
    match op {
        18 => {
            // Who is at the other end: user and group, level, limits
            let caller = ch.caller.ok_or(if ch.listening { 536u32 } else { 233 })?;
            drop(ch);
            let mut bytes = [0u8; 16];
            bytes[..4].copy_from_slice(&caller.principal.to_le_bytes());
            bytes[4..8].copy_from_slice(&caller.level.to_le_bytes());
            bytes[8..].copy_from_slice(&caller.limits.bits().to_le_bytes());
            if copy_to_user_bytes(arg, &bytes, 16) { Ok(1) } else { Err(998) }
        }
        1 => {
            if ch.request != 0 {
                return Err(87);
            }
            if let Some(client) = &ch.client {
                return Err(if client.strong_count() == 0 { 232 } else { 535 });
            }
            ch.listening = true;
            let nowait = end.nowait.load(Ordering::Acquire);
            if !nowait {
                ch.request = REQUEST.fetch_add(1, Ordering::Relaxed);
            }
            let request = ch.request;
            drop(ch);
            waits::wake(doorstep());
            if nowait { Err(536) } else { Ok(request) } // ERROR_PIPE_LISTENING
        }
        2 if arg != 0 && ch.request == arg => {
            if ch.client.is_none() {
                return Err(997);
            }
            ch.request = 0;
            note("has a client on", &end, 0);
            Ok(1)
        }
        7 if arg != 0 && ch.request == arg => {
            ch.request = 0;
            Ok(1)
        }
        2 | 7 => Err(995),
        3 => {
            if ch.client.is_none() && ch.request == 0 {
                return Err(233);
            }
            note("disconnects", &end, ch.queue[1].len() as u32);
            // Unread data is lost, except for reads that already wait.
            let client = ch.client.as_ref().and_then(Weak::upgrade);
            if let Some(client) = &client {
                let count = ch.queue[1].len().min(client.waiting.load(Ordering::Acquire) as usize);
                client.delivered.lock().extend(ch.queue[1].drain(..count));
            }
            *ch = Channel::default();
            drop(ch);
            end.changed();
            if let Some(client) = client {
                client.tell();
            }
            Ok(1)
        }
        _ => Err(87),
    }
}

impl Drop for End {
    fn drop(&mut self) {
        let client = {
            let mut ch = self.channel.lock();
            let client = ch.client.as_ref().and_then(Weak::upgrade);
            if let Some(client) = &client {
                client.delivered.lock().append(&mut ch.queue[1]);
            }
            client
        };
        // The other end learns that nobody is left here.
        if let Some(client) = client {
            client.tell();
        }
        match &self.server {
            Some(server) => {
                if let Some(server) = server.upgrade() {
                    server.tell();
                }
                waits::wake(server.as_ptr() as usize);
            }
            None => waits::wake(self as *const End as usize),
        }
    }
}

impl End {
    /// Tell the process with requests on this end to look at them again.
    fn tell(&self) {
        let pid = self.follower.load(Ordering::SeqCst);
        if pid != 0 {
            News::of_process(pid).tell();
        }
    }

    /// Data, room or the connection of this server has changed. Everybody who
    /// waits at either end looks again.
    fn changed(&self) {
        waits::wake(self as *const End as usize);
        self.tell();
        let client = self.channel.lock().client.as_ref().and_then(Weak::upgrade);
        if let Some(client) = client {
            client.tell();
        }
    }

    /// Where those sleep who wait for data or room, the same for both ends
    fn place(&self) -> usize {
        self.server.as_ref().map_or(self as *const End, Weak::as_ptr) as usize
    }

    pub(super) fn is_signaled(&self) -> bool {
        self.signaled.load(Ordering::Acquire)
    }
    /// FILE_GENERIC_READ and FILE_GENERIC_WRITE, by the direction of this end.
    pub(super) fn access(&self) -> u32 {
        (if self.direction & 1 != 0 { 0x12_0089 } else { 0 }) | (if self.direction & 2 != 0 { 0x12_0116 } else { 0 })
    }
    /// Transfer on a synchronous handle, waiting for data or for room.
    pub(super) fn wait_transfer(self: &Arc<Self>, buffer: u64, len: u32, write: bool) -> Result<(u32, bool), u32> {
        self.waiting.fetch_add(u32::from(!write), Ordering::AcqRel);
        let mut done = 0;
        let places = [self.place()];
        let mut sleeper = None;
        let result = loop {
            if let Some(sleeper) = &sleeper {
                Sleeper::look(sleeper);
            }
            match self.transfer(buffer + u64::from(done), len - done, write) {
                Ok((n, _)) if write => {
                    done += n;
                    if done == len || self.nowait.load(Ordering::Acquire) {
                        break Ok((done, false));
                    }
                }
                // A full pipe takes nothing without waiting, which is no error.
                Err(232) if self.nowait.load(Ordering::Acquire) => {
                    break if write { Ok((done, false)) } else { Err(232) };
                }
                // Look once more after the thread is known as a sleeper.
                Err(232) if !user_retirement_requested() => match &sleeper {
                    Some(sleeper) => sleeper.rest(waits::CHECK),
                    None => sleeper = Some(Sleeper::new(&places)),
                },
                result => break result,
            }
        };
        self.waiting.fetch_sub(u32::from(!write), Ordering::AcqRel);
        result
    }

    /// FlushFileBuffers: wait until the other end has read what was written.
    pub(super) fn drain(self: &Arc<Self>) -> Result<(), u32> {
        if self.direction & 2 == 0 {
            return Err(5);
        }
        let side = usize::from(self.server.is_some());
        let places = [self.place()];
        let sleeper = Sleeper::new(&places);
        loop {
            sleeper.look();
            let server = self.owner()?;
            {
                let ch = server.channel.lock();
                self.validate(&ch)?;
                if ch.queue[1 - side].is_empty() {
                    return Ok(());
                }
                if ch.client.as_ref().is_none_or(|client| client.strong_count() == 0) {
                    return Err(109);
                }
            }
            drop(server);
            if user_retirement_requested() {
                return Err(995);
            }
            sleeper.rest(waits::CHECK);
        }
    }

    /// The name below the pipe device, with its leading backslash.
    pub(super) fn title(&self) -> &str {
        &self.title
    }
    fn owner(self: &Arc<Self>) -> Result<Arc<Self>, u32> {
        match &self.server {
            Some(server) => server.upgrade().ok_or(109),
            None => Ok(self.clone()),
        }
    }
    fn validate(self: &Arc<Self>, ch: &Channel) -> Result<(), u32> {
        if self.server.is_some()
            && !ch
                .client
                .as_ref()
                .is_some_and(|w| w.as_ptr() == Arc::as_ptr(self))
        {
            return Err(233);
        }
        Ok(())
    }

    /// One step without waiting; 232 when there is no data or no room. A write
    /// to a byte pipe may take only the first part.
    pub(super) fn transfer(self: &Arc<Self>, buffer: u64, len: u32, write: bool) -> Result<(u32, bool), u32> {
        let result = Output::run(buffer, |out| self.exchange(buffer, len, write, out));
        if result.is_ok() {
            if let Ok(server) = self.owner() {
                server.changed();
            }
        }
        result
    }

    fn exchange(
        self: &Arc<Self>,
        buffer: u64,
        len: u32,
        write: bool,
        out: &mut Output,
    ) -> Result<(u32, bool), u32> {
        if self.direction & if write { 2 } else { 1 } == 0 {
            return Err(5);
        }
        if write {
            return self.send(buffer, len as usize);
        }
        let mut rest = self.delivered.lock();
        if !rest.is_empty() {
            return self.take(&mut rest, out, len);
        }
        drop(rest);
        let server = self.owner()?;
        let side = usize::from(self.server.is_some());
        let mut ch = server.channel.lock();
        self.validate(&ch)?;
        let client = ch.client.as_ref().ok_or(233u32)?;
        if ch.queue[side].is_empty() && client.strong_count() == 0 {
            return Err(109);
        }
        self.take(&mut ch.queue[side], out, len)
    }

    fn send(self: &Arc<Self>, buffer: u64, len: usize) -> Result<(u32, bool), u32> {
        let side = usize::from(self.server.is_none());
        let whole = !self.byte_stream || len <= MAX_WHOLE && !self.nowait.load(Ordering::Acquire);
        let available = |ch: &Channel| {
            self.validate(ch)?;
            let client = ch.client.as_ref().ok_or(233u32)?;
            if client.strong_count() == 0 {
                return Err(109u32);
            }
            if len == 0 {
                return Ok(0);
            }
            if whole && len > MAX_MESSAGE {
                return Err(1450); // ERROR_NO_SYSTEM_RESOURCES
            }
            let queue = &ch.queue[side];
            let room = MAX.saturating_sub(waiting_bytes(queue));
            let fits = if self.byte_stream { room != 0 } else { len <= room || queue.is_empty() };
            if !fits || queue.len() >= 128 {
                return Err(232);
            }
            Ok(if whole { len } else { room.min(len) })
        };
        // A file-backed source can fault. Do not hold the channel lock or
        // keep the peer alive while copying the currently writable prefix.
        let (client, n) = {
            let server = self.owner()?;
            let ch = server.channel.lock();
            let n = available(&ch)?;
            if n == 0 {
                return Ok((0, false));
            }
            (ch.client.clone().ok_or(233u32)?, n)
        };
        let mut data = copy_user_bytes(buffer, n, MAX_MESSAGE).ok_or(998u32)?;
        let server = self.owner()?;
        let mut ch = server.channel.lock();
        // A server can disconnect and accept another client during the copy.
        if !ch.client.as_ref().is_some_and(|peer| Weak::ptr_eq(peer, &client)) {
            return Err(233);
        }
        let n = available(&ch)?.min(n);
        data.truncate(n);
        let queue = &mut ch.queue[side];
        if let Some(stream) = queue.back_mut().filter(|_| self.byte_stream) {
            stream.append(&data)?;
        } else {
            queue.push_back(Chunk { data, read: 0 });
        }
        Ok((n as u32, false))
    }

    /// PeekNamedPipe: copy without taking. Returns the bytes copied, all bytes
    /// that wait and those left of the first message.
    fn peek(self: &Arc<Self>, buffer: u64, room: u32) -> Result<[u32; 3], u32> {
        if self.direction & 1 == 0 {
            return Err(5);
        }
        Output::run(buffer, |out| self.peek_ready(out, room))
    }

    fn peek_ready(self: &Arc<Self>, out: &mut Output, room: u32) -> Result<[u32; 3], u32> {
        let mut look = |queue: &VecDeque<Chunk>| {
            let Some(first) = queue.front().map(Chunk::rest) else { return Ok([0; 3]) };
            let n = first.len().min(room as usize);
            out.copy(&first[..n], MAX_MESSAGE)?;
            let left = if self.byte_stream { 0 } else { first.len() - n };
            Ok([n as u32, waiting_bytes(queue) as u32, left as u32])
        };
        let rest = self.delivered.lock();
        if !rest.is_empty() {
            return look(&rest);
        }
        drop(rest);
        let server = self.owner()?;
        let ch = server.channel.lock();
        self.validate(&ch)?;
        let queue = &ch.queue[usize::from(self.server.is_some())];
        let client = ch.client.as_ref().ok_or(230u32)?;
        if queue.is_empty() && client.strong_count() == 0 {
            return Err(109);
        }
        look(queue)
    }

    // A read of no bytes waits for data like any other and takes none.
    fn take(&self, queue: &mut VecDeque<Chunk>, out: &mut Output, len: u32) -> Result<(u32, bool), u32> {
        let msg = queue.front_mut().ok_or(232u32)?;
        let rest = msg.rest();
        let n = rest.len().min(len as usize);
        out.copy(&rest[..n], MAX_MESSAGE)?;
        let more = n < rest.len();
        if more {
            msg.read += n;
        } else {
            queue.pop_front();
        }
        Ok((n as u32, more && self.read_messages.load(Ordering::Acquire)))
    }
}
