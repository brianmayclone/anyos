//! Messages between processes. A packet has a head, one slot for each right,
//! the message itself and the memory it points to. Descriptors travel beside it.
use super::super::{get, put};
use super::{link, Message, Outward, Port, Space, Thing, HEADER, MAKE_SEND, MAKE_SEND_ONCE, COPY_SEND, MOVE_RECEIVE, MOVE_SEND, MOVE_SEND_ONCE};
use std::ffi::{c_int, c_void};
use std::io::Write;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::Arc;

const MAGIC: u32 = 0x6d78_6531;
const HEAD: usize = 24;
const SLOT: usize = 24;
/// Larger packets go through a file in memory. The kernel of anyOS takes no
/// larger ones (`UNIX_PACKET_MAX`).
const DIRECT: usize = 16 << 10;
const MOST_DESCRIPTORS: usize = 250;
const MOST_BYTES: usize = 256 << 20;
pub const COMPLEX: u32 = 0x8000_0000;

const NOTHING: u32 = 0;
const SENDS: u32 = 1;
const SENDS_ONCE: u32 = 2;
const RECEIVES: u32 = 3;
const TASK: u32 = 4;
const MEMORY: u32 = 5;
const FILE: u32 = 6;
const SEMAPHORE: u32 = 7;
const THREAD: u32 = 8;

/// A packet that is ready to go.
pub struct Packet {
    bytes: Vec<u8>,
    fds: Vec<Arc<OwnedFd>>,
}
struct Slot {
    kind: u32,
    id: u64,
    value: u64,
    fds: Vec<Arc<OwnedFd>>,
}
impl Slot {
    fn plain(kind: u32, value: u64) -> Slot {
        Slot { kind, id: 0, value, fds: Vec::new() }
    }
}

/// Where the rights and the memory of a message are.
pub enum Part {
    /// Place of the name, place of the disposition.
    Right(usize, usize),
    /// Place of the address, its size in bytes.
    Memory(usize, usize),
    /// An array of names: place of the address, number, disposition.
    Rights(usize, usize, u32),
}
pub fn parts(message: &[u8]) -> Option<Vec<Part>> {
    let m = message.as_ptr();
    let mut list = Vec::new();
    unsafe {
        if message.len() < HEADER || get::<u32>(m, 0) & COMPLEX == 0 {
            return (message.len() >= HEADER).then_some(list);
        }
        if message.len() < HEADER + 4 {
            return None;
        }
        let count: u32 = get(m, HEADER);
        let mut at = HEADER + 4;
        for _ in 0..count {
            if at + 12 > message.len() {
                return None;
            }
            let kind: u8 = get(m, at + 11);
            if kind != 0 && at + 16 > message.len() {
                return None;
            }
            match kind {
                0 => list.push(Part::Right(at, at + 10)),
                1 | 3 => list.push(Part::Memory(at, get::<u32>(m, at + 12) as usize)),
                2 => list.push(Part::Rights(at, get::<u32>(m, at + 12) as usize, get::<u8>(m, at + 10) as u32)),
                _ => return None,
            }
            at += if kind == 0 { 12 } else { 16 };
        }
    }
    Some(list)
}
/// The right that arrives for the one that was sent.
pub fn arrived(disposition: u32) -> u32 {
    match disposition {
        COPY_SEND | MAKE_SEND => MOVE_SEND,
        MAKE_SEND_ONCE => MOVE_SEND_ONCE,
        other => other,
    }
}

impl Space {
    /// The descriptor for sending to a port, which gets one when it has none.
    pub fn sender(&mut self, name: u32) -> Option<(u64, Arc<OwnedFd>)> {
        let p = self.ports.get(&name)?;
        if let Some(o) = &p.outward {
            return Some((p.id, o.fd.clone()));
        }
        if !p.receive {
            return None;
        }
        let (inside, outside) = link::pair()?;
        let outside = Arc::new(outside);
        self.identify(name);
        self.add_inward(name, inside);
        let p = self.ports.get_mut(&name)?;
        if p.sends > 0 {
            p.outward = Some(Outward { fd: outside.clone(), token: 0 });
        }
        Some((p.id, outside))
    }
    fn identify(&mut self, name: u32) {
        let Some(p) = self.ports.get_mut(&name).filter(|p| p.id == 0) else { return };
        let mut id = 0u64;
        while id == 0 {
            unsafe { libc::getrandom((&raw mut id).cast(), 8, 0) };
        }
        p.id = id;
        self.ids.insert(id, name);
    }
    /// The slot of a right. The right itself stays until the packet has gone.
    fn pack(&mut self, name: u32, disposition: u32) -> Option<Slot> {
        if name == 0 || name == u32::MAX {
            return Some(Slot::plain(NOTHING, name as u64));
        }
        if name == unsafe { super::super::mach::TASK_SELF } {
            let fds = self.own_door().into_iter().collect();
            return Some(Slot { kind: TASK, id: 0, value: unsafe { libc::getpid() } as u64, fds });
        }
        if let Some(s) = self.semaphores.get(&name) {
            return Some(Slot { kind: SEMAPHORE, id: 0, value: s.place() as u64, fds: vec![s.file()] });
        }
        let thread = |pid: c_int, thread: c_int| Some(Slot { kind: THREAD, id: pid as u64, value: thread as u64, fds: Vec::new() });
        if !self.ports.contains_key(&name) && super::is_own_thread(name) {
            return thread(unsafe { libc::getpid() }, name as c_int);
        }
        match self.ports.get(&name)?.thing.clone() {
            Some(Thing::Thread(pid, number)) => return thread(pid, number),
            Some(Thing::Task(pid, door)) => return Some(Slot { kind: TASK, id: 0, value: pid as u64, fds: door.into_iter().collect() }),
            Some(Thing::Memory(m)) => {
                super::memory_is_elsewhere(&m.file);
                return Some(Slot { kind: MEMORY, id: m.offset, value: m.size, fds: vec![m.file] });
            }
            Some(Thing::File(f)) => return Some(Slot { kind: FILE, id: 0, value: 0, fds: vec![f] }),
            None => {}
        }
        if disposition == MOVE_RECEIVE {
            return self.pack_receiver(name);
        }
        let (id, fd) = self.sender(name)?;
        let kind = if arrived(disposition) == MOVE_SEND_ONCE { SENDS_ONCE } else { SENDS };
        Some(Slot { kind, id, value: 0, fds: vec![fd] })
    }
    fn pack_receiver(&mut self, name: u32) -> Option<Slot> {
        if !self.ports.get(&name)?.receive {
            return None;
        }
        self.identify(name);
        if self.ports[&name].sends > 0 {
            self.sender(name)?; // what this process sends later has to arrive there
        }
        // Messages that wait here go along.
        let p = self.ports.get_mut(&name)?;
        p.moving = true;
        let waiting: Vec<Message> = p.messages.drain(..).collect();
        if !waiting.is_empty() {
            let (inside, outside) = link::pair()?;
            let id = self.ports[&name].id;
            for m in waiting {
                let packet = self.encode(&m.bytes, id)?;
                packet.send(&outside);
                self.release(&m.bytes);
            }
            self.add_inward(name, inside);
            // They are older than all that comes over the other ways.
            if let Some(p) = self.ports.get_mut(&name) {
                p.inward.rotate_right(1);
            }
        }
        let p = &self.ports[&name];
        Some(Slot { kind: RECEIVES, id: p.id, value: p.limit as u64, fds: p.inward.iter().map(|i| i.fd.clone()).collect() })
    }
    pub fn encode(&mut self, message: &[u8], to: u64) -> Option<Packet> {
        let m = message.as_ptr();
        let bits: u32 = unsafe { get(m, 0) };
        let mut slots = vec![self.pack(unsafe { get(m, 12) }, bits >> 8 & 0x1f)?];
        let mut memory = Vec::new();
        for part in parts(message)? {
            unsafe {
                match part {
                    Part::Right(name, kind) => slots.push(self.pack(get(m, name), get::<u8>(m, kind) as u32)?),
                    Part::Memory(at, size) => {
                        if memory.len() + size > MOST_BYTES {
                            return None;
                        }
                        if size > 0 {
                            memory.extend_from_slice(std::slice::from_raw_parts(get::<usize>(m, at) as *const u8, size));
                        }
                    }
                    Part::Rights(at, count, kind) => {
                        for i in 0..count {
                            slots.push(self.pack(get(get::<usize>(m, at) as *const u8, i * 4), kind)?);
                        }
                    }
                }
            }
        }
        let mut bytes = Vec::with_capacity(HEAD + slots.len() * SLOT + message.len() + memory.len());
        for word in [MAGIC, unsafe { libc::getpid() } as u32, slots.len() as u32, message.len() as u32] {
            bytes.extend_from_slice(&word.to_le_bytes());
        }
        bytes.extend_from_slice(&(memory.len() as u64).to_le_bytes());
        let mut fds = Vec::new();
        for mut s in slots {
            // Who receives there knows the port `to` and needs no way to it. The
            // kernel of anyOS refuses a socket that travels over itself.
            if to != 0 && s.id == to && matches!(s.kind, SENDS | SENDS_ONCE) {
                s.fds.clear();
            }
            bytes.extend_from_slice(&s.kind.to_le_bytes());
            bytes.extend_from_slice(&(s.fds.len() as u32).to_le_bytes());
            bytes.extend_from_slice(&s.id.to_le_bytes());
            bytes.extend_from_slice(&s.value.to_le_bytes());
            fds.extend(s.fds);
        }
        bytes.extend_from_slice(message);
        bytes.extend_from_slice(&memory);
        if fds.len() > MOST_DESCRIPTORS {
            return None;
        }
        if bytes.len() > DIRECT {
            let mut file = std::fs::File::from(memory_file(c"message")?);
            file.write_all(&bytes).ok()?;
            bytes = 0u32.to_le_bytes().to_vec();
            fds.push(Arc::new(file.into()));
        }
        Some(Packet { bytes, fds })
    }

    /// The name of the right in a slot, which this process owns from now on.
    fn unpack(&mut self, kind: u32, id: u64, value: u64, mut fds: Vec<OwnedFd>) -> u32 {
        let first = if fds.is_empty() { None } else { Some(fds.remove(0)) };
        match kind {
            NOTHING => value as u32,
            TASK if value == unsafe { libc::getpid() } as u64 => unsafe { super::super::mach::TASK_SELF },
            TASK => self.add_thing(Thing::Task(value as c_int, first.map(Arc::new))),
            THREAD if id == unsafe { libc::getpid() } as u64 => value as u32,
            THREAD => self.add_thing(Thing::Thread(id as c_int, value as c_int)),
            MEMORY => first.map_or(0, |f| {
                super::memory_is_elsewhere(&f);
                self.add_thing(Thing::Memory(super::Memory { file: Arc::new(above(f)), offset: id, size: value }))
            }),
            FILE => first.map_or(0, |f| self.add_thing(Thing::File(Arc::new(f)))),
            SEMAPHORE => first.map_or(0, |f| self.add_semaphore(f, value as usize)),
            SENDS | SENDS_ONCE | RECEIVES => {
                // A right to send once has a name of its own.
                let known = self.ids.get(&id).copied();
                if kind == SENDS_ONCE && !known.and_then(|n| self.ports.get(&n)).is_some_and(|p| p.receive) {
                    let outward = first.map(|f| Outward { fd: Arc::new(f), token: 0 });
                    return self.add(Port { id, once: 1, outward, ..Default::default() });
                }
                let name = match known {
                    Some(n) => n,
                    None => {
                        let n = self.add(Port { id, ..Default::default() });
                        self.ids.insert(id, n);
                        n
                    }
                };
                if kind == RECEIVES {
                    if let Some(p) = self.ports.get_mut(&name) {
                        p.receive = true;
                        p.limit = (value as usize).max(1);
                    }
                    for f in first.into_iter().chain(fds) {
                        self.add_inward(name, f);
                    }
                } else if let Some(p) = self.ports.get_mut(&name) {
                    if kind == SENDS { p.sends += 1 } else { p.once += 1 }
                    // With the receive right the way from here is short, and
                    // this one would only hide that no other sender is left.
                    if !p.receive && p.outward.is_none() {
                        p.outward = first.map(|f| Outward { fd: Arc::new(f), token: 0 });
                    }
                }
                name
            }
            _ => 0,
        }
    }
    pub fn decode(&mut self, to: u32, bytes: &[u8], fds: Vec<OwnedFd>) -> Option<Message> {
        let b = bytes.as_ptr();
        if bytes.len() < HEAD || unsafe { get::<u32>(b, 0) } != MAGIC {
            return None;
        }
        let (from, slots, size, memory) = unsafe { (get::<c_int>(b, 4), get::<u32>(b, 8) as usize, get::<u32>(b, 12) as usize, get::<u64>(b, 16) as usize) };
        let start = HEAD + slots.checked_mul(SLOT)?;
        if start.checked_add(size)?.checked_add(memory)? > bytes.len() {
            return None;
        }
        let mut fds = fds.into_iter();
        let mut names = Vec::with_capacity(slots);
        for i in 0..slots {
            let at = HEAD + i * SLOT;
            let (kind, count, id, value) = unsafe { (get(b, at), get::<u32>(b, at + 4), get(b, at + 8), get(b, at + 16)) };
            let own = fds.by_ref().take(count as usize).collect();
            names.push(self.unpack(kind, id, value, own));
        }
        let mut names = names.into_iter();
        let mut message = bytes[start..start + size].to_vec();
        let mut memory = &bytes[start + size..start + size + memory];
        let list = parts(&message)?;
        let m = message.as_mut_ptr();
        unsafe {
            put(m, 8, to);
            put(m, 12, names.next()?);
            for part in list {
                match part {
                    Part::Right(name, kind) => {
                        put(m, name, names.next()?);
                        put(m, kind, arrived(get::<u8>(m, kind) as u32) as u8);
                    }
                    Part::Memory(at, size) => {
                        let piece = memory.get(..size)?;
                        memory = &memory[size..];
                        put(m, at, new_memory(piece)?);
                        put(m, at + 8, OWN);
                    }
                    Part::Rights(at, count, kind) => {
                        let list: Vec<u8> = names.by_ref().take(count).flat_map(|n| n.to_ne_bytes()).collect();
                        put(m, at, new_memory(&list)?);
                        put(m, at + 8, OWN);
                        put(m, at + 10, arrived(kind) as u8);
                    }
                }
            }
        }
        Some(Message { bytes: message, from })
    }

    /// Takes the next message of other processes to those that wait here.
    pub fn pull(&mut self, name: u32) {
        loop {
            let Some(p) = self.ports.get_mut(&name) else { return };
            if !p.messages.is_empty() || p.moving {
                return;
            }
            let Some(i) = p.inward.iter_mut().find(|i| i.ready) else { return };
            let (fd, token) = (i.fd.clone(), i.token);
            match read(&fd) {
                Read::Packet(bytes, fds) => {
                    if let Some(m) = self.decode(name, &bytes, fds) {
                        if let Some(p) = self.ports.get_mut(&name) {
                            p.messages.push_back(m);
                        }
                    }
                }
                Read::Nothing => i.ready = false,
                Read::End => {
                    p.inward.retain(|i| i.token != token);
                    self.forget(&fd, token);
                    self.senders_changed(name);
                }
            }
        }
    }
}

/// The mark of memory that goes away with its message, as all does that arrives.
pub const OWN: u8 = 1;
/// New memory of the program with these bytes.
pub unsafe fn new_memory(bytes: &[u8]) -> Option<usize> {
    if bytes.is_empty() {
        return Some(0);
    }
    let p = crate::sys::pages::fresh(bytes.len());
    if p == libc::MAP_FAILED {
        return None;
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), p as *mut u8, bytes.len());
    Some(p as usize)
}
pub fn memory_file(name: &std::ffi::CStr) -> Option<OwnedFd> {
    let fd = unsafe { libc::memfd_create(name.as_ptr(), libc::MFD_CLOEXEC) };
    (fd >= 0).then(|| above(unsafe { OwnedFd::from_raw_fd(fd) }))
}
/// On macOS shared memory takes no descriptor. Here it gets one beyond those
/// that programs expect for their own files, as `select` knows only 1024.
pub fn above(file: OwnedFd) -> OwnedFd {
    let fd = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 1024) };
    if fd >= 0 { unsafe { OwnedFd::from_raw_fd(fd) } } else { file }
}

pub enum Sent {
    Done,
    Full,
    /// The descriptors would form a circle with some that nobody has read yet.
    Circle,
    Gone,
}
impl Packet {
    pub fn new(bytes: Vec<u8>, fds: Vec<Arc<OwnedFd>>) -> Packet {
        Packet { bytes, fds }
    }
    pub fn send(&self, to: &OwnedFd) -> Sent {
        let raw: Vec<c_int> = self.fds.iter().map(|f| f.as_raw_fd()).collect();
        let size = std::mem::size_of_val(&raw[..]);
        let mut control = vec![0u64; unsafe { libc::CMSG_SPACE(size as u32) } as usize / 8 + 1];
        let mut io = libc::iovec { iov_base: self.bytes.as_ptr() as *mut c_void, iov_len: self.bytes.len() };
        unsafe {
            let mut m: libc::msghdr = std::mem::zeroed();
            m.msg_iov = &mut io;
            m.msg_iovlen = 1;
            if !raw.is_empty() {
                m.msg_control = control.as_mut_ptr().cast();
                m.msg_controllen = libc::CMSG_SPACE(size as u32) as _;
                let c = libc::CMSG_FIRSTHDR(&m);
                (*c).cmsg_level = libc::SOL_SOCKET;
                (*c).cmsg_type = libc::SCM_RIGHTS;
                (*c).cmsg_len = libc::CMSG_LEN(size as u32) as _;
                std::ptr::copy_nonoverlapping(raw.as_ptr().cast::<u8>(), libc::CMSG_DATA(c), size);
            }
            loop {
                if libc::sendmsg(to.as_raw_fd(), &m, libc::MSG_DONTWAIT | libc::MSG_NOSIGNAL) >= 0 {
                    return Sent::Done;
                }
                match *libc::__errno_location() {
                    libc::EINTR => {}
                    libc::EAGAIN | libc::ENOBUFS => return Sent::Full,
                    libc::ETOOMANYREFS => return Sent::Circle,
                    _ => return Sent::Gone,
                }
            }
        }
    }
}
pub enum Read {
    Packet(Vec<u8>, Vec<OwnedFd>),
    Nothing,
    End,
}
pub fn read(from: &OwnedFd) -> Read {
    let mut bytes = vec![0u8; DIRECT];
    let mut control = [0u64; 160];
    let mut io = libc::iovec { iov_base: bytes.as_mut_ptr().cast(), iov_len: bytes.len() };
    let mut fds = Vec::new();
    unsafe {
        let mut m: libc::msghdr = std::mem::zeroed();
        m.msg_iov = &mut io;
        m.msg_iovlen = 1;
        m.msg_control = control.as_mut_ptr().cast();
        m.msg_controllen = std::mem::size_of_val(&control) as _;
        let n = loop {
            let n = libc::recvmsg(from.as_raw_fd(), &mut m, libc::MSG_DONTWAIT | libc::MSG_CMSG_CLOEXEC);
            if n >= 0 || *libc::__errno_location() != libc::EINTR {
                break n;
            }
        };
        if n < 0 {
            return if *libc::__errno_location() == libc::EAGAIN { Read::Nothing } else { Read::End };
        }
        let mut c = libc::CMSG_FIRSTHDR(&m);
        while !c.is_null() {
            if (*c).cmsg_level == libc::SOL_SOCKET && (*c).cmsg_type == libc::SCM_RIGHTS {
                let count = ((*c).cmsg_len as usize - libc::CMSG_LEN(0) as usize) / 4;
                for i in 0..count {
                    fds.push(OwnedFd::from_raw_fd(get(libc::CMSG_DATA(c), i * 4)));
                }
            }
            c = libc::CMSG_NXTHDR(&m, c);
        }
        if n == 0 {
            return Read::End;
        }
        bytes.truncate(n as usize);
    }
    if bytes.len() == 4 {
        // The packet is in the last file, whose position is its end.
        let Some(file) = fds.pop() else { return Read::Packet(Vec::new(), fds) };
        let size = unsafe { libc::lseek(file.as_raw_fd(), 0, libc::SEEK_END) }.max(0) as usize;
        let mut all = vec![0u8; size.min(MOST_BYTES * 2)];
        let _ = std::os::unix::fs::FileExt::read_exact_at(&std::fs::File::from(file), &mut all, 0);
        bytes = all;
    }
    Read::Packet(bytes, fds)
}
