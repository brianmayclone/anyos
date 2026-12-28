//! Mach ports: run loops, `NSPort`, semaphores and the processes of a program
//! need them. A port lives in the process that has its receive right. When
//! another process gets a right, `link.rs` connects the two.
pub mod bootstrap;
mod codes;
mod link;
mod memory;
mod message;
mod notify;
mod semaphore;
mod task;
mod timer;
mod wire;

pub use bootstrap::*;
pub use codes::mach_error_string;
pub use memory::*;
pub use message::*;
pub use semaphore::*;
pub use timer::*;

use super::{sync, time::mach_absolute_time};
use codes::*;
use link::{Inward, Outward, Watched};
use task::{ask, Act};
use std::collections::{HashMap, VecDeque};
use std::ffi::c_int;
use std::os::fd::{AsRawFd, OwnedFd};
use std::sync::atomic::{AtomicU32, Ordering::*};
use std::sync::{Arc, Mutex, MutexGuard};

/// Bytes of the head of a message.
const HEADER: usize = 24;
// What happens to a right that is sent.
const MOVE_RECEIVE: u32 = 16;
const MOVE_SEND: u32 = 17;
const MOVE_SEND_ONCE: u32 = 18;
const COPY_SEND: u32 = 19;
const MAKE_SEND: u32 = 20;
const MAKE_SEND_ONCE: u32 = 21;

/// Counts up whenever something changes for the threads that sleep on it.
type Bell = Arc<AtomicU32>;
fn ring(bells: &[Bell]) {
    for b in bells {
        b.fetch_add(1, Release);
        unsafe { sync::futex_wake(b, c_int::MAX) };
    }
}

struct Message {
    /// As the sender sees it, with the names of this process.
    bytes: Vec<u8>,
    /// The process that sent it.
    from: c_int,
}
/// What the kernel of macOS has behind a name instead of messages.
#[derive(Clone)]
enum Thing {
    Task(c_int, Option<task::Door>),
    /// A thread of another process: only a name that can be passed on.
    Thread(c_int, c_int),
    Memory(Memory),
    File(Arc<OwnedFd>),
}
/// Part of a file in memory.
#[derive(Clone)]
struct Memory {
    file: Arc<OwnedFd>,
    offset: u64,
    size: u64,
}

#[derive(Default)]
struct Port {
    /// A port set has members, a port has messages.
    is_set: bool,
    members: Vec<u32>,
    sets: Vec<u32>,
    messages: VecDeque<Message>,
    limit: usize,
    context: u64,
    /// Time of a `mk_timer` port.
    timer: Option<u64>,
    sleepers: Vec<Bell>,
    /// Event descriptors of queues that wait for messages.
    watchers: Vec<c_int>,
    /// The rights of this process.
    receive: bool,
    /// The receive right is on its way to another process, so nobody reads here.
    moving: bool,
    sends: u32,
    once: u32,
    /// The same in all processes, 0 while only this one knows the port.
    id: u64,
    inward: Vec<Inward>,
    outward: Option<Outward>,
    /// Who wants to know what: event, port and disposition.
    notify: Vec<(c_int, u32, u32)>,
    /// The last message did not go because the queue was full.
    refused: bool,
    /// Room in the queue is to be told as soon as there is some.
    armed: bool,
    thing: Option<Thing>,
}
#[derive(Default)]
struct Space {
    ports: HashMap<u32, Port>,
    last: u32,
    ids: HashMap<u64, u32>,
    watched: HashMap<u64, Watched>,
    last_token: u64,
    services: HashMap<Vec<u8>, u32>,
    semaphores: HashMap<u32, Arc<Semaphore>>,
}
static SPACE: Mutex<Option<Space>> = Mutex::new(None);

struct Lock(MutexGuard<'static, Option<Space>>);
impl std::ops::Deref for Lock {
    type Target = Space;
    fn deref(&self) -> &Space {
        self.0.as_ref().unwrap()
    }
}
impl std::ops::DerefMut for Lock {
    fn deref_mut(&mut self) -> &mut Space {
        self.0.as_mut().unwrap()
    }
}
/// The locks that a fork holds, see `fork`.
pub fn try_hold(held: &mut Vec<super::fork::Held>) -> Option<()> {
    held.push(memory::try_hold_metal()?);
    held.push(super::fork::try_hold(&SPACE)?);
    memory::try_hold(held)
}
fn space() -> Lock {
    let mut g = SPACE.lock().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_with(Space::default);
    Lock(g)
}
/// The ports that have something to do, for a program that stands still.
pub fn overview() -> String {
    let bits = |fd: &OwnedFd| {
        let mut p = libc::pollfd { fd: fd.as_raw_fd(), events: libc::POLLIN | libc::POLLOUT, revents: 0 };
        unsafe { libc::poll(&mut p, 1, 0) };
        p.revents
    };
    let s = space();
    let mut text = String::new();
    for (name, p) in &s.ports {
        let unread: Vec<_> = p.inward.iter().map(|i| (i.ready, bits(&i.fd))).filter(|i| i.0 || i.1 & libc::POLLIN != 0).collect();
        let full = p.outward.as_ref().map(|o| bits(&o.fd)).filter(|b| b & libc::POLLOUT == 0 || b & libc::POLLHUP != 0);
        if !p.messages.is_empty() || !unread.is_empty() || full.is_some() || p.moving || !p.sleepers.is_empty() || !p.watchers.is_empty() {
            text += &format!("mxe: port {name:x} of process {}: {} messages, unread {unread:x?}, other side {full:x?}, moving {}, {} sleepers, {} queues, sets {:x?}, members {:x?}, notes {:?}, refused {}, armed {}, rights {}/{}/{}, id {:x}\n",
                std::process::id(), p.messages.len(), p.moving, p.sleepers.len(), p.watchers.len(), p.sets, p.members, p.notify, p.refused, p.armed, p.receive, p.sends, p.once, p.id);
        }
    }
    text
}
impl Space {
    /// Names are far above thread ids, which stand for threads elsewhere.
    fn name(&mut self) -> u32 {
        self.last += 1;
        0x4000_0003 + (self.last << 8)
    }
    fn add(&mut self, port: Port) -> u32 {
        let name = self.name();
        self.ports.insert(name, port);
        name
    }
    /// Wakes those who wait for this port or for a set that it is in.
    fn wake(&self, name: u32) {
        let Some(p) = self.ports.get(&name) else { return };
        let sets = p.sets.iter().filter_map(|s| self.ports.get(s));
        for p in std::iter::once(p).chain(sets) {
            ring(&p.sleepers);
            for w in &p.watchers {
                unsafe { libc::eventfd_write(*w, 1) };
            }
        }
    }
    fn remove(&mut self, name: u32) -> bool {
        self.wake(name);
        let Some(p) = self.ports.remove(&name) else { return false };
        if self.ids.get(&p.id) == Some(&name) {
            self.ids.remove(&p.id);
        }
        for i in &p.inward {
            self.forget(&i.fd, i.token);
        }
        if let Some(o) = &p.outward {
            self.forget(&o.fd, o.token);
        }
        for s in p.sets {
            if let Some(s) = self.ports.get_mut(&s) {
                s.members.retain(|m| *m != name);
            }
        }
        for m in p.members {
            if let Some(m) = self.ports.get_mut(&m) {
                m.sets.retain(|s| *s != name);
            }
        }
        true
    }
    fn add_thing(&mut self, thing: Thing) -> u32 {
        if let Thing::Task(pid, _) = thing {
            let same = self.ports.iter_mut().find(|(_, p)| matches!(p.thing, Some(Thing::Task(other, _)) if other == pid));
            if let Some((name, p)) = same {
                p.sends += 1;
                // The process with this number may be a new one.
                if matches!(thing, Thing::Task(_, Some(_))) {
                    p.thing = Some(thing);
                }
                return *name;
            }
        }
        self.add(Port { thing: Some(thing), sends: 1, ..Default::default() })
    }
    /// Takes away one right to send. A name without any right goes.
    fn spend(&mut self, name: u32, disposition: u32) {
        let Some(p) = self.ports.get_mut(&name).filter(|p| !p.is_set) else { return };
        match disposition {
            MOVE_SEND => p.sends = p.sends.saturating_sub(1),
            MOVE_SEND_ONCE => p.once = p.once.saturating_sub(1),
            MOVE_RECEIVE => return self.lose_receiver(name),
            _ => return,
        }
        if p.receive {
            self.senders_changed(name);
        } else if p.sends == 0 && p.once == 0 {
            self.remove(name);
        }
    }
    /// The receive right went to another process.
    fn lose_receiver(&mut self, name: u32) {
        let Some(p) = self.ports.get_mut(&name) else { return };
        p.receive = false;
        p.moving = false;
        for i in std::mem::take(&mut p.inward) {
            self.forget(&i.fd, i.token);
        }
        self.wake(name);
        if self.ports.get(&name).is_some_and(|p| p.sends == 0 && p.once == 0) {
            self.remove(name);
        } else if self.ports.get(&name).is_some_and(|p| !p.notify.is_empty()) {
            // Who asked while the receiver was here still wants to know.
            self.observe(name);
        }
    }
    /// Counts the rights that a message brings to this process.
    fn acquire(&mut self, name: u32, disposition: u32) {
        let Some(p) = self.ports.get_mut(&name) else { return };
        match disposition {
            COPY_SEND | MAKE_SEND => p.sends += 1,
            MAKE_SEND_ONCE => p.once += 1,
            _ => {}
        }
    }
    /// Calls `f` for the rights in a message, except the one it is sent with.
    fn rights(message: &[u8], mut f: impl FnMut(u32, u32)) {
        let m = message.as_ptr();
        unsafe {
            f(super::get(m, 12), super::get::<u32>(m, 0) >> 8 & 0x1f);
            for part in wire::parts(message).unwrap_or_default() {
                match part {
                    wire::Part::Right(name, kind) => f(super::get(m, name), super::get::<u8>(m, kind) as u32),
                    wire::Part::Rights(at, count, kind) => {
                        let list: usize = super::get(m, at);
                        (0..count).for_each(|i| f(super::get(list as *const u8, i * 4), kind));
                    }
                    wire::Part::Memory(..) => {}
                }
            }
        }
    }
    /// The message could not go, so its receive rights stay.
    fn keep(&mut self, message: &[u8]) {
        Self::rights(message, |name, kind| {
            if let Some(p) = self.ports.get_mut(&name).filter(|p| kind == MOVE_RECEIVE && p.moving) {
                p.moving = false;
                self.wake(name);
            }
        });
    }
    /// The rights in a message have left this process.
    fn release(&mut self, message: &[u8]) {
        Self::rights(message, |name, kind| self.spend(name, kind));
    }

    fn allocate(&mut self, right: u32) -> Result<u32, c_int> {
        match right {
            RIGHT_RECEIVE => Ok(self.add(new_port(5))),
            RIGHT_SET => Ok(self.add(Port { is_set: true, ..Default::default() })),
            RIGHT_DEAD => Ok(self.name()),
            _ => Err(INVALID_ARGUMENT),
        }
    }
    fn change_refs(&mut self, name: u32, right: u32, delta: c_int) -> c_int {
        match right {
            RIGHT_RECEIVE | RIGHT_SET if delta < 0 => match self.ports.get(&name) {
                None => INVALID_NAME,
                Some(p) if p.is_set != (right == RIGHT_SET) => INVALID_RIGHT,
                _ => {
                    self.remove(name);
                    SUCCESS
                }
            },
            RIGHT_SEND | RIGHT_ONCE if delta < 0 => {
                for _ in 0..delta.unsigned_abs().min(1 << 16) {
                    self.spend(name, if right == RIGHT_SEND { MOVE_SEND } else { MOVE_SEND_ONCE });
                }
                SUCCESS
            }
            RIGHT_SEND => {
                let Some(p) = self.ports.get_mut(&name) else { return INVALID_NAME };
                p.sends += delta as u32;
                SUCCESS
            }
            _ => SUCCESS,
        }
    }
    fn set_limit(&mut self, name: u32, limit: u32) -> c_int {
        let Some(p) = self.ports.get_mut(&name) else { return INVALID_NAME };
        p.limit = limit.max(1) as usize;
        self.wake(name);
        self.may_have_room(name);
        SUCCESS
    }
    /// One bit for each kind of right.
    fn kinds(&self, name: u32) -> Result<u32, c_int> {
        Ok(match self.ports.get(&name).ok_or(INVALID_NAME)? {
            p if p.is_set => 1 << 19,
            p if !p.receive && p.outward.as_ref().is_some_and(|o| notify::is_gone(&o.fd)) => 1 << 20,
            p => (p.receive as u32) << 17 | ((p.sends > 0) as u32) << 16 | ((p.once > 0) as u32) << 18,
        })
    }
    fn count(&self, name: u32, right: u32) -> Result<u32, c_int> {
        let p = self.ports.get(&name).ok_or(INVALID_NAME)?;
        Ok(match right {
            RIGHT_SEND => p.sends,
            RIGHT_ONCE => p.once,
            RIGHT_RECEIVE => p.receive as u32,
            RIGHT_SET => p.is_set as u32,
            _ => 0,
        })
    }
    /// Reads once more what other processes have sent.
    fn look_again(&mut self, name: u32) {
        let Some(p) = self.ports.get(&name) else { return };
        for n in if p.is_set { p.members.clone() } else { vec![name] } {
            if let Some(p) = self.ports.get_mut(&n) {
                p.inward.iter_mut().for_each(|i| i.ready = true);
            }
        }
    }

    /// The port to receive from now, or the time of the next timer.
    fn ready(&mut self, name: u32) -> Result<u32, Option<u64>> {
        let p = &self.ports[&name];
        let names = if p.is_set { p.members.clone() } else { vec![name] };
        let mut next = None;
        for n in names {
            self.pull(n);
            let Some(p) = self.ports.get(&n) else { continue };
            if !p.messages.is_empty() {
                return Ok(n);
            }
            if let Some(t) = p.timer {
                if t <= mach_absolute_time() {
                    return Ok(n);
                }
                next = Some(next.map_or(t, |n: u64| n.min(t)));
            }
        }
        Err(next)
    }
}
/// Threads are named by their number, which is far below the names of ports. A
/// right to a thread stays valid after its end.
fn is_own_thread(name: u32) -> bool {
    (1..0x4000_0003).contains(&name)
}
/// Queues wait for messages with an event descriptor.
pub fn watch_port(name: u32, event: c_int) -> bool {
    let mut s = space();
    let Some(p) = s.ports.get_mut(&name) else { return false };
    p.watchers.push(event);
    if has_message(&mut s, name) {
        unsafe { libc::eventfd_write(event, 1) };
    }
    true
}
pub fn unwatch_port(name: u32, event: c_int) {
    if let Some(p) = space().ports.get_mut(&name) {
        p.watchers.retain(|w| *w != event);
    }
}
/// The port with a message: this one, or a member of this set. Without one, the
/// event is quiet until the next message.
pub fn ready_port(name: u32, event: c_int) -> Option<u32> {
    let mut s = space();
    if s.ports.contains_key(&name) {
        if let Ok(ready) = s.ready(name) {
            return Some(ready);
        }
    }
    let mut count = 0u64;
    unsafe { libc::read(event, (&raw mut count).cast(), 8) };
    None
}
fn has_message(s: &mut Space, name: u32) -> bool {
    s.ports.contains_key(&name) && s.ready(name).is_ok()
}

fn new_port(limit: usize) -> Port {
    Port { limit, receive: true, ..Default::default() }
}

const RIGHT_SEND: u32 = 0;
const RIGHT_RECEIVE: u32 = 1;
const RIGHT_ONCE: u32 = 2;
const RIGHT_SET: u32 = 3;
const RIGHT_DEAD: u32 = 4;
/// A result with a value for the program.
unsafe fn give(result: Result<u32, c_int>, out: *mut u32) -> c_int {
    match result {
        Ok(value) => {
            *out = value;
            SUCCESS
        }
        Err(e) => e,
    }
}
fn split((result, value): (c_int, u32)) -> Result<u32, c_int> {
    if result == SUCCESS { Ok(value) } else { Err(result) }
}
pub unsafe extern "C" fn mach_port_allocate(task: u32, right: u32, out: *mut u32) -> c_int {
    let there = ask(task, Act::Allocate, [right, 0, 0]);
    give(there.map_or_else(|| space().allocate(right), split), out)
}
/// `mach_port_options_t`: flags, message limit, two reserved words.
pub unsafe extern "C" fn mach_port_construct(_task: u32, options: *const u32, context: u64, out: *mut u32) -> c_int {
    const HAS_LIMIT: u32 = 2;
    const WITH_SEND_RIGHT: u32 = 0x10;
    let limit = if *options & HAS_LIMIT != 0 { (*options.add(1)).max(1) as usize } else { 5 };
    *out = space().add(Port { context, sends: (*options & WITH_SEND_RIGHT != 0) as u32, ..new_port(limit) });
    SUCCESS
}
pub extern "C" fn mach_port_destruct(_task: u32, name: u32, _send: c_int, context: u64) -> c_int {
    let mut s = space();
    match s.ports.get(&name) {
        None => return INVALID_NAME,
        Some(p) if p.context != context => return INVALID_ARGUMENT,
        _ => {}
    }
    s.remove(name);
    SUCCESS
}
pub extern "C" fn mach_port_destroy(task: u32, name: u32) -> c_int {
    match ask(task, Act::Destroy, [name, 0, 0]) {
        Some((result, _)) => result,
        None if space().remove(name) => SUCCESS,
        None => INVALID_NAME,
    }
}
/// Unknown names succeed: threads and the host have no entry here.
pub extern "C" fn mach_port_deallocate(task: u32, name: u32) -> c_int {
    if let Some((result, _)) = ask(task, Act::Refs, [name, RIGHT_SEND, -1i32 as u32]) {
        return result;
    }
    let mut s = space();
    let once = s.ports.get(&name).is_some_and(|p| p.sends == 0 && p.once > 0);
    s.spend(name, if once { MOVE_SEND_ONCE } else { MOVE_SEND });
    SUCCESS
}
pub extern "C" fn mach_port_mod_refs(task: u32, name: u32, right: u32, delta: c_int) -> c_int {
    let there = ask(task, Act::Refs, [name, right, delta as u32]);
    there.map_or_else(|| space().change_refs(name, right, delta), |r| r.0)
}
pub extern "C" fn mach_port_insert_right(task: u32, name: u32, _port: u32, kind: u32) -> c_int {
    const NOT_SUPPORTED: c_int = 46;
    if process(task).is_some_and(|pid| pid != unsafe { libc::getpid() }) {
        return NOT_SUPPORTED;
    }
    let mut s = space();
    if !s.ports.contains_key(&name) {
        return INVALID_NAME;
    }
    s.acquire(name, kind);
    SUCCESS
}
pub unsafe extern "C" fn mach_port_extract_right(task: u32, name: u32, kind: u32, out: *mut u32, got: *mut u32) -> c_int {
    let result = ask(task, Act::Extract, [name, kind, 0]).map_or_else(
        || {
            let mut s = space();
            if !s.ports.contains_key(&name) {
                return Err(INVALID_NAME);
            }
            s.acquire(name, kind);
            Ok(name)
        },
        split,
    );
    if result.is_ok() {
        *got = wire::arrived(kind);
    }
    give(result, out)
}
pub extern "C" fn mach_port_insert_member(_task: u32, name: u32, set: u32) -> c_int {
    let mut s = space();
    if !s.ports.get(&set).is_some_and(|p| p.is_set) || !s.ports.get(&name).is_some_and(|p| !p.is_set) {
        return INVALID_RIGHT;
    }
    let port = s.ports.get_mut(&name).unwrap();
    if !port.sets.contains(&set) {
        port.sets.push(set);
        s.ports.get_mut(&set).unwrap().members.push(name);
    }
    s.wake(name);
    SUCCESS
}
pub extern "C" fn mach_port_extract_member(_task: u32, name: u32, set: u32) -> c_int {
    const NOT_IN_SET: c_int = 12;
    let mut s = space();
    let Some(port) = s.ports.get_mut(&name) else { return INVALID_NAME };
    if !port.sets.contains(&set) {
        return NOT_IN_SET;
    }
    port.sets.retain(|n| *n != set);
    if let Some(p) = s.ports.get_mut(&set) {
        p.members.retain(|n| *n != name);
    }
    SUCCESS
}
pub extern "C" fn mach_port_move_member(task: u32, name: u32, set: u32) -> c_int {
    let old = space().ports.get(&name).map(|p| p.sets.clone());
    let Some(old) = old else { return INVALID_NAME };
    for o in old {
        mach_port_extract_member(task, name, o);
    }
    if set == 0 { SUCCESS } else { mach_port_insert_member(task, name, set) }
}
pub unsafe extern "C" fn mach_port_type(task: u32, name: u32, out: *mut u32) -> c_int {
    let there = ask(task, Act::Type, [name, 0, 0]);
    give(there.map_or_else(|| space().kinds(name), split), out)
}
/// Whether a message waits. Its size and number are not told.
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn mach_port_peek(_task: u32, name: u32, _kind: u32, _number: *mut u32, _size: *mut u32, _id: *mut c_int, _trailer: *mut u8, _room: *mut u32) -> c_int {
    let mut space = space();
    if !space.ports.get(&name).is_some_and(|p| p.receive || p.is_set) {
        return INVALID_NAME;
    }
    const NONE: c_int = 5;
    if space.ready(name).is_ok() { SUCCESS } else { NONE }
}
pub unsafe extern "C" fn mach_port_get_refs(task: u32, name: u32, right: u32, out: *mut u32) -> c_int {
    let there = ask(task, Act::Count, [name, right, 0]);
    give(there.map_or_else(|| space().count(name, right), split), out)
}
pub unsafe extern "C" fn mach_port_set_attributes(task: u32, name: u32, flavor: c_int, info: *const u32, count: u32) -> c_int {
    const LIMITS: c_int = 1;
    if flavor == LIMITS && count >= 1 {
        let there = ask(task, Act::Limit, [name, *info, 0]);
        return there.map_or_else(|| space().set_limit(name, *info), |r| r.0);
    }
    if space().ports.contains_key(&name) { SUCCESS } else { INVALID_NAME }
}
pub unsafe extern "C" fn mach_port_request_notification(_task: u32, name: u32, event: c_int, sync: u32, to: u32, kind: u32, previous: *mut u32) -> c_int {
    match space().request(name, event, sync != 0, to, kind) {
        None => INVALID_NAME,
        Some(old) => {
            if !previous.is_null() {
                *previous = old;
            }
            SUCCESS
        }
    }
}
pub unsafe extern "C" fn mach_port_set_context(_task: u32, name: u32, context: u64) -> c_int {
    space().ports.get_mut(&name).map_or(INVALID_NAME, |p| {
        p.context = context;
        SUCCESS
    })
}
pub unsafe extern "C" fn mach_port_get_context(_task: u32, name: u32, out: *mut u64) -> c_int {
    space().ports.get(&name).map_or(INVALID_NAME, |p| {
        *out = p.context;
        SUCCESS
    })
}
