//! A port that another process can use is a pair of connected sockets that keep
//! the borders of messages. Who holds the end for sending has a send right, who
//! holds the end for receiving has the receive right, and both can be passed on.
//! The kernel tells when the last holder of the other end is gone.
//!
//! One thread waits for all of them and wakes the sleepers of the port.
use super::{bootstrap, space, Space};
use std::ffi::c_int;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::{Arc, OnceLock};

/// The end of a port for receiving.
pub struct Inward {
    pub fd: Arc<OwnedFd>,
    pub token: u64,
    /// There may be something to read.
    pub ready: bool,
}
/// The end of a port of another process for sending.
pub struct Outward {
    pub fd: Arc<OwnedFd>,
    /// Not 0 while the thread watches it.
    pub token: u64,
}
/// What the thread watches.
pub enum Watched {
    Inward(u32),
    Outward(u32),
    Service(Vec<u8>, OwnedFd),
    /// Others ask here for the ports of this process.
    Task(Arc<OwnedFd>),
}

pub fn pair() -> Option<(OwnedFd, OwnedFd)> {
    let mut fds = [0; 2];
    let kind = libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK;
    unsafe {
        if libc::socketpair(libc::AF_UNIX, kind, 0, fds.as_mut_ptr()) != 0 {
            return None;
        }
        let room: c_int = 1 << 20;
        libc::setsockopt(fds[1], libc::SOL_SOCKET, libc::SO_SNDBUF, (&raw const room).cast(), 4);
        Some((OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])))
    }
}

/// The descriptor of the thread, which starts with the first use.
fn events() -> c_int {
    static EVENTS: OnceLock<c_int> = OnceLock::new();
    *EVENTS.get_or_init(|| {
        let fd = unsafe { libc::epoll_create1(libc::EPOLL_CLOEXEC) };
        let _ = std::thread::Builder::new().name("ports".into()).spawn(move || watch(fd));
        fd
    })
}
fn watch(events: c_int) {
    // Signals of the program are for its own threads.
    unsafe {
        let mut all: libc::sigset_t = std::mem::zeroed();
        libc::sigfillset(&mut all);
        libc::pthread_sigmask(libc::SIG_BLOCK, &all, std::ptr::null_mut());
    }
    let mut list = [libc::epoll_event { events: 0, u64: 0 }; 64];
    loop {
        let n = unsafe { libc::epoll_wait(events, list.as_mut_ptr(), list.len() as c_int, -1) };
        for e in &list[..n.max(0) as usize] {
            space().happened(e.u64, e.events as c_int);
        }
    }
}
fn control(what: c_int, fd: c_int, token: u64, bits: c_int) {
    let mut e = libc::epoll_event { events: bits as u32, u64: token };
    unsafe { libc::epoll_ctl(events(), what, fd, &mut e) };
}

impl Space {
    pub fn watch(&mut self, fd: c_int, bits: c_int, what: Watched) -> u64 {
        self.last_token += 1;
        self.watched.insert(self.last_token, what);
        control(libc::EPOLL_CTL_ADD, fd, self.last_token, bits);
        self.last_token
    }
    pub fn add_inward(&mut self, name: u32, fd: OwnedFd) {
        let token = self.watch(fd.as_raw_fd(), libc::EPOLLIN | libc::EPOLLET, Watched::Inward(name));
        if let Some(p) = self.ports.get_mut(&name) {
            p.inward.push(Inward { fd: Arc::new(fd), token, ready: true });
        }
    }
    /// The descriptor may live on in other processes, and with it the entry of
    /// the thread, so it has to go by itself.
    pub fn forget(&mut self, fd: &OwnedFd, token: u64) {
        if token != 0 && self.watched.remove(&token).is_some() {
            control(libc::EPOLL_CTL_DEL, fd.as_raw_fd(), 0, 0);
        }
    }
    /// Asks the thread to tell when the receiver is gone and, if somebody wants
    /// to know, once when there is room.
    pub fn observe(&mut self, name: u32) {
        let room = self.wants_room(name);
        let Some(o) = self.ports.get(&name).and_then(|p| p.outward.as_ref()) else { return };
        let (fd, token) = (o.fd.clone(), o.token);
        let bits = if room { libc::EPOLLOUT | libc::EPOLLONESHOT } else { 0 };
        if token != 0 {
            return control(libc::EPOLL_CTL_MOD, fd.as_raw_fd(), token, bits);
        }
        let token = self.watch(fd.as_raw_fd(), bits, Watched::Outward(name));
        if let Some(o) = self.ports.get_mut(&name).and_then(|p| p.outward.as_mut()) {
            o.token = token;
        }
    }
    pub fn publish(&mut self, name: Vec<u8>, listener: OwnedFd) {
        let fd = listener.as_raw_fd();
        self.watch(fd, libc::EPOLLIN, Watched::Service(name, listener));
    }
    fn happened(&mut self, token: u64, bits: c_int) {
        match self.watched.get(&token) {
            Some(Watched::Inward(name)) => {
                let name = *name;
                let Some(p) = self.ports.get_mut(&name) else { return };
                for i in p.inward.iter_mut().filter(|i| i.token == token) {
                    i.ready = true;
                }
                if p.messages.is_empty() {
                    // Without a message it can be the end of the last sender.
                    self.pull(name);
                }
                if self.ports.get(&name).is_some_and(|p| !p.messages.is_empty()) {
                    self.wake(name);
                }
            }
            Some(Watched::Outward(name)) => {
                let name = *name;
                if bits & (libc::EPOLLHUP | libc::EPOLLERR) != 0 {
                    self.receiver_gone(name);
                } else if bits & libc::EPOLLOUT != 0 {
                    self.has_room(name);
                }
            }
            Some(Watched::Service(name, listener)) => {
                let (name, fd) = (name.clone(), listener.as_raw_fd());
                bootstrap::answer(self, &name, fd);
            }
            Some(Watched::Task(door)) => {
                let door = door.clone();
                self.asked(&door);
            }
            None => {}
        }
    }
}
