//! Mach ports within one process: run loops, `NSPort` and semaphores need
//! them. A port can only be reached from the process that made it.
mod bootstrap;
mod codes;
mod message;
mod semaphore;
mod timer;

pub use bootstrap::*;
pub use codes::mach_error_string;
pub use message::*;
pub use semaphore::*;
pub use timer::*;

use super::{sync, time::mach_absolute_time};
use codes::*;
use std::collections::{HashMap, VecDeque};
use std::ffi::c_int;
use std::sync::atomic::{AtomicU32, Ordering::*};
use std::sync::{Arc, Mutex, MutexGuard};

/// Counts up whenever something changes for the threads that sleep on it.
type Bell = Arc<AtomicU32>;
fn ring(bells: &[Bell]) {
    for b in bells {
        b.fetch_add(1, Release);
        unsafe { sync::futex_wake(b, c_int::MAX) };
    }
}

#[derive(Default)]
struct Port {
    /// A port set has members, a port has messages.
    is_set: bool,
    members: Vec<u32>,
    sets: Vec<u32>,
    messages: VecDeque<Vec<u8>>,
    limit: usize,
    context: u64,
    /// Time of a `mk_timer` port.
    timer: Option<u64>,
    sleepers: Vec<Bell>,
}
#[derive(Default)]
struct Space {
    ports: HashMap<u32, Port>,
    last: u32,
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
fn space() -> Lock {
    let mut g = SPACE.lock().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_with(Space::default);
    Lock(g)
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
        ring(&p.sleepers);
        for s in p.sets.iter().filter_map(|s| self.ports.get(s)) {
            ring(&s.sleepers);
        }
    }
    fn remove(&mut self, name: u32) -> bool {
        self.wake(name);
        let Some(p) = self.ports.remove(&name) else { return false };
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
    /// The port to receive from now, or the time of the next timer.
    fn ready(&self, name: u32) -> Result<u32, Option<u64>> {
        let own = [name];
        let p = &self.ports[&name];
        let names = if p.is_set { &p.members[..] } else { &own[..] };
        let mut next = None;
        for n in names {
            let Some(p) = self.ports.get(n) else { continue };
            if !p.messages.is_empty() {
                return Ok(*n);
            }
            if let Some(t) = p.timer {
                if t <= mach_absolute_time() {
                    return Ok(*n);
                }
                next = Some(next.map_or(t, |n: u64| n.min(t)));
            }
        }
        Err(next)
    }
}
fn new_port(limit: usize) -> Port {
    Port { limit, ..Default::default() }
}

const RIGHT_RECEIVE: u32 = 1;
const RIGHT_SET: u32 = 3;
const RIGHT_DEAD: u32 = 4;
pub unsafe extern "C" fn mach_port_allocate(_task: u32, right: u32, out: *mut u32) -> c_int {
    let port = match right {
        RIGHT_RECEIVE => new_port(5),
        RIGHT_SET => Port { is_set: true, ..Default::default() },
        RIGHT_DEAD => {
            *out = space().name();
            return SUCCESS;
        }
        _ => return INVALID_ARGUMENT,
    };
    *out = space().add(port);
    SUCCESS
}
/// `mach_port_options_t`: flags, message limit, two reserved words.
pub unsafe extern "C" fn mach_port_construct(_task: u32, options: *const u32, context: u64, out: *mut u32) -> c_int {
    const HAS_LIMIT: u32 = 2;
    let limit = if *options & HAS_LIMIT != 0 { (*options.add(1)).max(1) as usize } else { 5 };
    *out = space().add(Port { context, ..new_port(limit) });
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
pub extern "C" fn mach_port_destroy(_task: u32, name: u32) -> c_int {
    if space().remove(name) { SUCCESS } else { INVALID_NAME }
}
/// Send rights are not counted: the port lives as long as its receive right.
pub extern "C" fn mach_port_mod_refs(_task: u32, name: u32, right: u32, delta: c_int) -> c_int {
    let mut s = space();
    match right {
        RIGHT_RECEIVE | RIGHT_SET if delta < 0 => match s.ports.get(&name) {
            None => INVALID_NAME,
            Some(p) if p.is_set != (right == RIGHT_SET) => INVALID_RIGHT,
            _ => {
                s.remove(name);
                SUCCESS
            }
        },
        _ => SUCCESS,
    }
}
pub extern "C" fn mach_port_insert_right(_task: u32, name: u32, _port: u32, _kind: u32) -> c_int {
    if space().ports.contains_key(&name) { SUCCESS } else { INVALID_NAME }
}
pub unsafe extern "C" fn mach_port_extract_right(_task: u32, name: u32, _kind: u32, out: *mut u32, kind: *mut u32) -> c_int {
    if !space().ports.contains_key(&name) {
        return INVALID_NAME;
    }
    *out = name;
    *kind = 17;
    SUCCESS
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
pub unsafe extern "C" fn mach_port_type(_task: u32, name: u32, out: *mut u32) -> c_int {
    match space().ports.get(&name) {
        None => return INVALID_NAME,
        Some(p) => *out = if p.is_set { 1 << 19 } else { 1 << 17 | 1 << 16 },
    }
    SUCCESS
}
pub unsafe extern "C" fn mach_port_get_refs(_task: u32, name: u32, _right: u32, out: *mut u32) -> c_int {
    *out = space().ports.contains_key(&name) as u32;
    if *out == 1 { SUCCESS } else { INVALID_NAME }
}
pub unsafe extern "C" fn mach_port_set_attributes(_task: u32, name: u32, flavor: c_int, info: *const u32, count: u32) -> c_int {
    const LIMITS: c_int = 1;
    let mut s = space();
    let Some(p) = s.ports.get_mut(&name) else { return INVALID_NAME };
    if flavor == LIMITS && count >= 1 {
        p.limit = (*info).max(1) as usize;
        s.wake(name);
    }
    SUCCESS
}
/// Nobody outside holds rights, so these events never happen.
pub unsafe extern "C" fn mach_port_request_notification(_task: u32, _name: u32, _event: c_int, _sync: u32, _to: u32, _kind: u32, previous: *mut u32) -> c_int {
    *previous = 0;
    SUCCESS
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
