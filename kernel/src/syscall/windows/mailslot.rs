//! Local mailslots. Only server handles own the queue. Writers retain a weak
//! reference to that particular instance, never a path that could be reused.
use super::{
    handles::{self, Object},
    read_user_u32, read_user_utf16_z, security,
    waits::{self, Sleeper},
    Spinlock,
};
use crate::syscall::handlers::{
    helpers::{copy_to_user_bytes, copy_user_bytes},
    sys_uptime_ms,
};
use crate::task::scheduler::{current_thread_credentials, current_thread_uid, user_retirement_requested};
use alloc::{
    collections::VecDeque,
    string::String,
    sync::{Arc, Weak},
    vec::Vec,
};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

const PREFIX: &str = r"\\.\mailslot\";
const MAX_SLOTS: usize = 128;
const PER_OWNER: usize = MAX_SLOTS / 2;
const MAX_MESSAGES: usize = 256;
const CAPACITY: usize = 256 * 1024;
static SERVERS: Spinlock<Vec<Weak<Slot>>> = Spinlock::new(Vec::new());

pub(super) struct Slot {
    alive: AtomicBool,
    owner: u16,
    name: String,
    policy: security::Policy,
    maximum: u32,
    timeout: AtomicU32,
    queue: Spinlock<VecDeque<Vec<u8>>>,
}

pub(super) enum End {
    Reader(Arc<Slot>),
    Writer(Weak<Slot>, u32),
}

impl End {
    #[cfg(target_arch = "x86_64")]
    pub(super) fn access(&self) -> u32 {
        match self {
            Self::Reader(_) => 0x12_0089, // FILE_GENERIC_READ
            Self::Writer(_, granted) => *granted,
        }
    }
}

// In-flight writes may hold a temporary strong reference to Slot. They
// must not keep the name available to subsequent opens and writes.
impl Drop for End {
    fn drop(&mut self) {
        if let Self::Reader(slot) = self {
            slot.alive.store(false, Ordering::Release);
        }
    }
}

pub(super) fn local(path: &str) -> bool {
    path.get(..PREFIX.len()).is_some_and(|s| s.eq_ignore_ascii_case(PREFIX))
}

fn name(path: &str) -> Result<String, u32> {
    if !local(path) || path.encode_utf16().count() > 259 {
        return Err(123);
    }
    let rest = &path[PREFIX.len()..];
    if rest.contains('/') || rest.split('\\').any(|s| matches!(s, "" | "." | "..")) {
        return Err(123);
    }
    Ok(rest.to_uppercase())
}

fn publish(end: End, inherit: bool) -> Result<u64, u32> {
    match handles::open_slot(Object::Mailslot(Arc::new(end)), Some(inherit)) {
        0 => Err(4),
        h => Ok(h),
    }
}

pub(super) fn lookup(handle: u64) -> Option<Arc<End>> {
    if !handles::is_object_handle(handle) {
        return None;
    }
    match handles::lookup(handle)? {
        Object::Mailslot(end) => Some(end),
        _ => None,
    }
}

fn create(ptr: u64, options: u64, attrs: u64) -> Result<u64, u32> {
    let path = name(&read_user_utf16_z(ptr, 260).ok_or(123u32)?)?;
    let maximum = read_user_u32(options).ok_or(998u32)?;
    let timeout = options.checked_add(4).and_then(read_user_u32).ok_or(998u32)?;
    if maximum as usize > CAPACITY {
        return Err(8);
    }
    let (sd, inherit) = security::attributes(attrs)?;
    let slot = Arc::new(Slot {
        alive: AtomicBool::new(true),
        owner: current_thread_uid(),
        name: path,
        policy: security::Policy::capture(sd, security::Kind::Pipe)?,
        maximum,
        timeout: AtomicU32::new(timeout),
        queue: Spinlock::new(VecDeque::new()),
    });
    {
        let mut list = SERVERS.lock();
        list.retain(|w| w.upgrade().is_some_and(|s| s.alive.load(Ordering::Acquire)));
        let mut owned = 0;
        for server in list.iter().filter_map(Weak::upgrade).filter(|s| s.owner == slot.owner) {
            if server.name == slot.name {
                return Err(183);
            }
            owned += 1;
        }
        if owned >= PER_OWNER || list.len() >= MAX_SLOTS {
            return Err(8);
        }
        list.push(Arc::downgrade(&slot));
    }
    publish(End::Reader(slot), inherit)
}

/// Open an existing local slot for writing. Do not share names across
/// accounts, even when both accounts manage the machine.
pub(super) fn client(path: &str, access: u32, mode: u64, flags: u32) -> Result<u64, u32> {
    if !super::super::syscall_capability_allowed(super::super::SYS_PIPE2) {
        return Err(5);
    }
    if mode != 3 || flags & !0x80 != 0 {
        return Err(50);
    }
    let key = name(path)?;
    let required = security::Kind::Pipe.access(access).ok_or(5u32)?;
    if required & 2 == 0 || required & !0x12_0116 != 0 {
        return Err(5);
    }
    let uid = current_thread_uid();
    let slot = SERVERS.lock().iter().filter_map(Weak::upgrade)
        .find(|s| s.owner == uid && s.name == key && s.alive.load(Ordering::Acquire)).ok_or(2u32)?;
    let (_, gid, limits) = current_thread_credentials();
    if !slot.policy.permits_sync(slot.owner, uid, gid, limits, security::authenticated(uid), required) {
        return Err(5);
    }
    publish(End::Writer(Arc::downgrade(&slot), required), false)
}

/// WxeNamedPipe operations, behind the same SYS_PIPE2 capability check.
pub(super) fn command(op: u64, handle: u64, arg: u64, attrs: u64) -> Result<u64, u32> {
    if op == 21 {
        return create(handle, arg, attrs);
    }
    let end = lookup(handle).ok_or(6u32)?;
    let End::Reader(slot) = &*end else { return Err(6) };
    if slot.owner != current_thread_uid() {
        return Err(5);
    }
    if op == 23 {
        slot.timeout.store(arg as u32, Ordering::Release);
        return Ok(1);
    }
    let mut bytes = [0; 16];
    {
        let queue = slot.queue.lock();
        let next = queue.front().map_or(u32::MAX, |v| v.len() as u32);
        let info = [slot.maximum, next, queue.len() as u32, slot.timeout.load(Ordering::Acquire)];
        for (out, value) in bytes.chunks_exact_mut(4).zip(info) {
            out.copy_from_slice(&value.to_le_bytes());
        }
    }
    if !copy_to_user_bytes(arg, &bytes, 16) {
        return Err(998);
    }
    Ok(1)
}

pub(super) fn transfer(end: Arc<End>, handle: u64, buffer: u64, len: u32, write: bool) -> Result<u32, u32> {
    if !super::super::syscall_capability_allowed(super::super::SYS_PIPE2) {
        return Err(5);
    }
    let uid = current_thread_uid();
    match (&*end, write) {
        (End::Writer(weak, _), true) => {
            let slot = weak.upgrade().filter(|s| s.alive.load(Ordering::Acquire)).ok_or(38u32)?;
            if slot.owner != uid {
                return Err(5);
            }
            if slot.maximum != 0 && len > slot.maximum {
                return Err(87);
            }
            if len == 0 {
                return Ok(0);
            }
            if len as usize > CAPACITY {
                return Err(8);
            }
            let bytes = copy_user_bytes(buffer, len as usize, CAPACITY).ok_or(998u32)?;
            {
                let mut queue = slot.queue.lock();
                if queue.len() >= MAX_MESSAGES || queue.iter().map(Vec::len).sum::<usize>() + bytes.len() > CAPACITY {
                    return Err(8);
                }
                queue.try_reserve(1).map_err(|_| 8u32)?;
                queue.push_back(bytes);
            }
            waits::wake(Arc::as_ptr(&slot) as usize);
            Ok(len)
        }
        (End::Reader(slot), false) if slot.owner == uid => {
            let start = sys_uptime_ms();
            let timeout = slot.timeout.load(Ordering::Acquire);
            let places = [Arc::as_ptr(slot) as usize];
            // A sleeping syscall must not keep the last reader alive.
            // Compare allocation identity too, since the handle number
            // can be reused by an entirely different server while asleep.
            let expected = Arc::downgrade(&end);
            drop(end);
            let sleeper = Sleeper::new(&places);
            loop {
                sleeper.look();
                if user_retirement_requested() {
                    return Err(995);
                }
                let read = super::queue_output::Output::run(buffer, |out| {
                    let reader = lookup(handle).filter(|h| Arc::as_ptr(h) == expected.as_ptr()).ok_or(995u32)?;
                    let End::Reader(slot) = &*reader else { return Err(995) };
                    let mut queue = slot.queue.lock();
                    if let Some(message) = queue.front() {
                        if message.len() > len as usize {
                            return Err(122);
                        }
                        out.copy(message, CAPACITY)?;
                        let n = message.len();
                        queue.pop_front();
                        return Ok(Some(n as u32));
                    }
                    Ok(None)
                })?;
                if let Some(n) = read {
                    return Ok(n);
                }
                let left = waits::pause(start, timeout).ok_or(121u32)?;
                sleeper.rest(left);
            }
        }
        _ => Err(5),
    }
}
