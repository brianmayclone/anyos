//! Messages from the kernel about a port.
use super::super::put;
use super::{Message, Space, HEADER, MAKE_SEND_ONCE, MOVE_SEND_ONCE};
use std::ffi::c_int;
use std::os::fd::{AsRawFd, OwnedFd};

const NO_SENDERS: c_int = 70;
const DEAD_NAME: c_int = 72;
const SEND_POSSIBLE: c_int = 75;

/// Whether nobody can receive any more what is sent with `fd`.
pub fn is_gone(fd: &OwnedFd) -> bool {
    let mut p = libc::pollfd { fd: fd.as_raw_fd(), events: 0, revents: 0 };
    unsafe { libc::poll(&mut p, 1, 0) > 0 && p.revents & (libc::POLLHUP | libc::POLLERR) != 0 }
}

impl Space {
    /// Remembers who wants to know, and returns who did before.
    pub fn request(&mut self, name: u32, event: c_int, to: u32, kind: u32) -> Option<u32> {
        if to != 0 && kind == MAKE_SEND_ONCE {
            self.acquire(to, kind);
        }
        let p = self.ports.get_mut(&name)?;
        let old = p.notify.iter().position(|n| n.0 == event).map_or(0, |i| p.notify.remove(i).1);
        if to == 0 {
            return Some(old);
        }
        p.notify.push((event, to, kind));
        match event {
            NO_SENDERS => self.senders_changed(name),
            DEAD_NAME | SEND_POSSIBLE => self.observe(name, event == SEND_POSSIBLE),
            _ => {}
        }
        Some(old)
    }
    fn tell(&mut self, name: u32, event: c_int, value: u32) {
        let Some(p) = self.ports.get_mut(&name) else { return };
        let Some(i) = p.notify.iter().position(|n| n.0 == event) else { return };
        let to = p.notify.remove(i).1;
        // Head, the form of numbers, then the name or the number of senders.
        let mut bytes = vec![0u8; HEADER + 12];
        let m = bytes.as_mut_ptr();
        unsafe {
            put(m, 0, MOVE_SEND_ONCE);
            put(m, 4, HEADER as u32 + 12);
            put(m, 8, to);
            put(m, 20, event);
            put(m, HEADER + 4, 1u8); // little endian
            put(m, HEADER + 8, value);
        }
        if let Some(p) = self.ports.get_mut(&to).filter(|p| p.receive) {
            p.messages.push_back(Message { bytes, from: 0 });
            self.wake(to);
        }
    }
    /// Without a sender here or elsewhere the owner may want to know.
    pub fn senders_changed(&mut self, name: u32) {
        let Some(p) = self.ports.get_mut(&name).filter(|p| p.receive) else { return };
        if p.sends > 0 {
            return;
        }
        if let Some(o) = p.outward.take() {
            self.forget(&o.fd, o.token);
        }
        // A closed end shows itself when it is read.
        if self.ports.get(&name).is_some_and(|p| p.once == 0 && p.inward.is_empty()) {
            self.tell(name, NO_SENDERS, 0);
        }
    }
    pub fn receiver_gone(&mut self, name: u32) {
        if let Some(p) = self.ports.get_mut(&name) {
            if let Some(o) = p.outward.as_mut() {
                let (fd, token) = (o.fd.clone(), std::mem::take(&mut o.token));
                self.forget(&fd, token);
            }
        }
        self.tell(name, DEAD_NAME, name);
        self.tell(name, SEND_POSSIBLE, name);
        self.wake(name);
    }
    pub fn has_room(&mut self, name: u32) {
        self.tell(name, SEND_POSSIBLE, name);
        self.wake(name);
    }
}
