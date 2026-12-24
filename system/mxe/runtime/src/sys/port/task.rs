//! The task port of a process gives others access to its ports, as a program
//! needs it that starts helpers with fewer rights. With the right travels a
//! socket to the process, whose thread for ports does what is asked there.
use super::super::{get, mach::TASK_SELF, put};
use super::link::{self, Watched};
use super::{codes::*, space, wire, Space, Thing, HEADER, MOVE_SEND, MOVE_SEND_ONCE};
use std::ffi::c_int;
use std::os::fd::{AsRawFd, OwnedFd};
use std::sync::{Arc, Mutex};

/// The way to a process. Only the process itself makes one.
pub type Door = Arc<OwnedFd>;

#[derive(Clone, Copy, PartialEq)]
#[repr(u32)]
pub enum Act {
    Allocate = 1,
    Destroy,
    Refs,
    Limit,
    Extract,
    Type,
    Count,
}
/// How long a process may need to answer. If it ends, this shows at once.
const PATIENCE: c_int = 10_000;

/// Asks the process of this task port. None: it is this process. Otherwise the
/// result and a value, which for `Extract` is the name of the right here.
pub fn ask(task: u32, act: Act, words: [u32; 3]) -> Option<(c_int, u32)> {
    if task == unsafe { TASK_SELF } {
        return None;
    }
    let door = match space().ports.get(&task)?.thing.as_ref()? {
        Thing::Task(_, door) => door.clone(),
        _ => return None,
    };
    Some(door.and_then(|d| send(&d, act, words)).unwrap_or((SEND_INVALID_DEST, 0)))
}
fn send(door: &Door, act: Act, [a, b, c]: [u32; 3]) -> Option<(c_int, u32)> {
    let (own, theirs) = link::pair()?;
    let bytes = [act as u32, a, b, c].iter().flat_map(|w| w.to_ne_bytes()).collect();
    let packet = wire::Packet::new(bytes, vec![Arc::new(theirs)]);
    loop {
        match packet.send(door) {
            wire::Sent::Done => break,
            wire::Sent::Gone => return None,
            _ => std::thread::sleep(std::time::Duration::from_millis(1)),
        }
    }
    drop(packet); // so that the end of the process ends the wait
    let mut p = libc::pollfd { fd: own.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    unsafe { libc::poll(&mut p, 1, PATIENCE) };
    let wire::Read::Packet(bytes, fds) = wire::read(&own) else { return None };
    let m = space().decode(0, &bytes, fds)?.bytes;
    let word = |at| unsafe { get::<u32>(m.as_ptr(), at) };
    Some((word(20) as c_int, if act == Act::Extract { word(12) } else { word(16) }))
}

impl Space {
    /// The way to this process, for a right to its task port that leaves it.
    pub fn own_door(&mut self) -> Option<Door> {
        static DOOR: Mutex<Option<(c_int, Door)>> = Mutex::new(None);
        let mut door = DOOR.lock().unwrap_or_else(|e| e.into_inner());
        let pid = unsafe { libc::getpid() };
        // After `fork` the one of the parent does not lead here.
        if let Some((_, d)) = door.as_ref().filter(|d| d.0 == pid) {
            return Some(d.clone());
        }
        let (inside, outside) = link::pair()?;
        self.serve_task(inside);
        let outside = Arc::new(outside);
        *door = Some((pid, outside.clone()));
        Some(outside)
    }
    /// Another process asks at the door.
    pub fn asked(&mut self, door: &OwnedFd) {
        let wire::Read::Packet(bytes, mut fds) = wire::read(door) else { return };
        let Some(back) = fds.pop().filter(|_| bytes.len() == 16) else { return };
        let word = |i: usize| unsafe { get::<u32>(bytes.as_ptr(), i * 4) };
        let (act, name, b, c) = (word(0), word(1), word(2), word(3));
        const ALLOCATE: u32 = Act::Allocate as u32;
        const DESTROY: u32 = Act::Destroy as u32;
        const REFS: u32 = Act::Refs as u32;
        const LIMIT: u32 = Act::Limit as u32;
        const EXTRACT: u32 = Act::Extract as u32;
        const TYPE: u32 = Act::Type as u32;
        const COUNT: u32 = Act::Count as u32;
        let split = |r: Result<u32, c_int>| r.map_or_else(|e| (e, 0), |v| (SUCCESS, v));
        let (result, value) = match act {
            ALLOCATE => split(self.allocate(name)),
            DESTROY => (if self.remove(name) { SUCCESS } else { INVALID_NAME }, 0),
            REFS => (self.change_refs(name, b, c as c_int), 0),
            LIMIT => (self.set_limit(name, b), 0),
            EXTRACT => (self.can_extract(name, b), 0),
            TYPE => split(self.kinds(name)),
            COUNT => split(self.count(name, b)),
            _ => (INVALID_ARGUMENT, 0),
        };
        let mut message = [0u8; HEADER];
        let m = message.as_mut_ptr();
        unsafe {
            put(m, 4, HEADER as u32);
            put(m, 16, value);
            put(m, 20, result);
            if act == EXTRACT && result == SUCCESS {
                put(m, 0, b << 8);
                put(m, 12, name);
            }
        }
        match self.encode(&message, 0) {
            Some(p) if matches!(p.send(&back), wire::Sent::Done) => self.release(&message),
            _ => self.keep(&message),
        }
    }
    fn can_extract(&self, name: u32, kind: u32) -> c_int {
        match self.ports.get(&name) {
            None if name == unsafe { TASK_SELF } || self.semaphores.contains_key(&name) || super::is_own_thread(name) => SUCCESS,
            None => {
                crate::debug!("another process asks for the port {name:#x}, which is not known");
                INVALID_NAME
            }
            Some(p) if p.is_set || kind == MOVE_SEND && p.sends == 0 || kind == MOVE_SEND_ONCE && p.once == 0 => INVALID_RIGHT,
            Some(_) => SUCCESS,
        }
    }
    fn serve_task(&mut self, inside: OwnedFd) {
        let fd = inside.as_raw_fd();
        self.watch(fd, libc::EPOLLIN, Watched::Task(Arc::new(inside)));
    }
}
