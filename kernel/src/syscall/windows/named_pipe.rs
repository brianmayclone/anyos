//! Local Win64 message and byte pipes. Only handles own endpoints. Registry and
//! peer references are weak, so closing the last handle retires that end.
use super::{
    handles::{self, Object},
    read_user_utf16_z, security, Spinlock,
};
use crate::syscall::handlers::{
    helpers::{copy_to_user_bytes, copy_user_bytes},
    sys_sleep, sys_uptime_ms,
};
use crate::task::scheduler::{current_thread_uid, user_retirement_requested};
use alloc::{
    collections::VecDeque,
    string::String,
    sync::{Arc, Weak},
    vec::Vec,
};
use core::sync::atomic::{AtomicU64, Ordering};

const MAX: usize = 256 * 1024;
static SERVERS: Spinlock<Vec<Weak<End>>> = Spinlock::new(Vec::new());
static REQUEST: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
struct Channel {
    client: Option<Weak<End>>,
    listening: bool,
    request: u64,
    queue: [VecDeque<Vec<u8>>; 2],
}

pub(super) struct End {
    policy: security::Policy,
    uid: u16,
    pid: u32,
    name: String,
    limit: u32,
    pub(super) overlapped: bool,
    ticket: u64,
    byte_stream: bool,
    sizes: [u32; 2],
    timeout: u32,
    server: Option<Weak<End>>,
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
        .is_some_and(|p| p.eq_ignore_ascii_case(r"\\.\pipe\"))
}

fn name(s: &str) -> Result<String, u32> {
    if !local(s) || s.len() <= 9 || s.encode_utf16().count() > 256 {
        return Err(123);
    }
    Ok(s[9..].to_uppercase())
}

fn create(ptr: u64, options: u64, attrs: u64) -> Result<u64, u32> {
    let path = name(&read_user_utf16_z(ptr, 257).ok_or(123u32)?)?;
    let (sd, inherit) = security::attributes(attrs)?;
    let policy = security::Policy::capture(sd, security::Kind::Pipe)?;
    let bytes = copy_user_bytes(options, 24, 24).ok_or(998u32)?;
    let arg = |i: usize| u32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
    let (flags, mode, limit) = (arg(0), arg(1), arg(2));
    if limit == 0 || limit > 255 {
        return Err(87);
    }
    // Duplex byte streams or duplex message pipes in message-read mode.
    // PIPE_REJECT_REMOTE_CLIENTS is implicit for all local endpoints.
    if flags & !0x4008_0000 != 3 || !matches!(mode & !8, 0 | 6) {
        return Err(50);
    }
    let uid = current_thread_uid();
    let pid = handles::current_identity().ok_or(6u32)?.0;
    let size = |v: u32| if v == 0 { 4096 } else { v.min(MAX as u32) };
    let gid = crate::task::scheduler::current_thread_gid();
    let logged_in = security::authenticated(uid);
    let end = Arc::new(End {
        policy,
        uid,
        pid,
        name: path,
        limit,
        overlapped: flags & 0x4000_0000 != 0,
        ticket: REQUEST.fetch_add(1, Ordering::Relaxed),
        byte_stream: mode & !8 == 0,
        sizes: [size(arg(3)), size(arg(4))],
        timeout: if arg(5) == 0 { 50 } else { arg(5) },
        server: None,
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
            if other.uid != uid || other.name != end.name {
                continue;
            }
            // New instances require FILE_CREATE_PIPE_INSTANCE. A descriptor
            // may narrow the same-user namespace, never widen it.
            if !other.policy.permits_sync(uid, gid, logged_in, 4)
                || flags & 0x80000 != 0 || other.limit != limit || other.timeout != end.timeout
                || other.byte_stream != end.byte_stream {
                return Err(5);
            }
            count += 1;
        }
        if count >= limit {
            return Err(231);
        }
        list.push(Arc::downgrade(&end));
    }
    publish(end, inherit)
}

pub(super) fn client(path: &str, access: u32, mode: u64, overlapped: bool) -> Result<u64, u32> {
    if !super::super::syscall_capability_allowed(super::super::SYS_PIPE2) {
        return Err(5);
    }
    if mode != 3 || access != 0xc0000000 {
        return Err(50);
    }
    let key = name(path)?;
    let uid = current_thread_uid();
    let pid = handles::current_identity().ok_or(6u32)?.0;
    let gid = crate::task::scheduler::current_thread_gid();
    let logged_in = security::authenticated(uid);
    let required = security::Kind::Pipe.access(access).ok_or(5u32)?;
    let mut error = 2u32;
    let endpoint = {
        let list = SERVERS.lock();
        let mut found = None;
        for server in list.iter().filter_map(Weak::upgrade) {
            if server.uid != uid || key != server.name {
                continue;
            }
            if !server.policy.permits_sync(uid, gid, logged_in, required) {
                error = 5;
                continue;
            }
            error = 231;
            let mut chan = server.channel.lock();
            if !chan.listening || chan.client.is_some() {
                continue;
            }
            let peer = Arc::new(End {
                policy: security::Policy::default(),
                uid,
                pid,
                name: String::new(),
                limit: server.limit,
                overlapped,
                ticket: REQUEST.fetch_add(1, Ordering::Relaxed),
                byte_stream: server.byte_stream,
                sizes: server.sizes,
                timeout: server.timeout,
                server: Some(Arc::downgrade(&server)),
                channel: Spinlock::new(Channel::default()),
            });
            chan.client = Some(Arc::downgrade(&peer));
            chan.listening = false;
            found = Some(peer);
            break;
        }
        found.ok_or(error)?
    };
    publish(endpoint, false)
}

fn ready(path: u64, ms: u32) -> Result<u64, u32> {
    let key = name(&read_user_utf16_z(path, 257).ok_or(123u32)?)?;
    let start = sys_uptime_ms();
    let uid = current_thread_uid();
    loop {
        let mut timeout = None;
        {
            let list = SERVERS.lock();
            for server in list.iter().filter_map(Weak::upgrade) {
                if server.uid != uid || key != server.name {
                    continue;
                }
                if server.channel.lock().listening {
                    return Ok(1);
                }
                timeout = Some(if ms == 0 { server.timeout } else { ms });
            }
        }
        let limit = timeout.ok_or(2u32)?;
        if limit != u32::MAX && sys_uptime_ms().wrapping_sub(start) >= limit {
            return Err(121);
        }
        if user_retirement_requested() {
            return Err(995);
        }
        sys_sleep(1);
    }
}

pub(super) fn command(op: u64, h: u64, arg: u64, attrs: u64) -> Result<u64, u32> {
    if op == 0 {
        return create(h, arg, attrs);
    }
    if op == 4 {
        return ready(h, arg as u32);
    }
    let end = lookup(h).ok_or(6u32)?;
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
        1 => {
            if ch.request != 0 {
                return Err(87);
            }
            if let Some(client) = &ch.client {
                return Err(if client.strong_count() == 0 { 232 } else { 535 });
            }
            ch.listening = true;
            ch.request = REQUEST.fetch_add(1, Ordering::Relaxed);
            Ok(ch.request)
        }
        2 if arg != 0 && ch.request == arg => {
            if ch.client.is_none() {
                return Err(997);
            }
            ch.request = 0;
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
            *ch = Channel::default();
            Ok(1)
        }
        _ => Err(87),
    }
}

impl End {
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

    pub(super) fn transfer(
        self: &Arc<Self>,
        buffer: u64,
        len: u32,
        write: bool,
    ) -> Result<(u32, bool), u32> {
        let server = self.owner()?;
        let side = usize::from(self.server.is_some());
        if len as usize > MAX {
            return Err(87);
        }
        let mut ch = server.channel.lock();
        self.validate(&ch)?;
        let client = ch.client.as_ref().ok_or(233u32)?;
        if write || ch.queue[side].is_empty() {
            if client.strong_count() == 0 {
                return Err(109);
            }
        }
        if len == 0 {
            return Ok((0, false));
        }
        if write {
            let queue = &mut ch.queue[1 - side];
            if queue.len() >= 128 || queue.iter().map(Vec::len).sum::<usize>() + len as usize > MAX
            {
                return Err(232);
            }
            let data = copy_user_bytes(buffer, len as usize, MAX).ok_or(998u32)?;
            // A byte stream has one bounded, contiguous pending buffer. A
            // rejected user copy must not consume or publish a partial write.
            if let Some(stream) = queue.back_mut().filter(|_| server.byte_stream) {
                stream.try_reserve(data.len()).map_err(|_| 8u32)?;
                stream.extend_from_slice(&data);
            } else {
                queue.push_back(data);
            }
            return Ok((len, false));
        }
        let queue = &mut ch.queue[side];
        let msg = queue.front_mut().ok_or(232u32)?;
        let n = msg.len().min(len as usize);
        if !copy_to_user_bytes(buffer, &msg[..n], MAX) {
            return Err(998);
        }
        let more = n < msg.len();
        if more {
            msg.drain(..n);
        } else {
            queue.pop_front();
        }
        Ok((n as u32, more && !server.byte_stream))
    }
}
