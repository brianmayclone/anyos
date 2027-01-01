//! Unix sockets for single messages (SOCK_DGRAM). Every socket owns one packet
//! queue, `rx`. Whoever sends to it writes there, so boundaries, descriptors,
//! limits and waiting are those of the packet pipes. The socket keeps a writer
//! of its own queue: without any partner a read waits and does not end.
use super::*;
use crate::task::scheduler;
use alloc::sync::Arc;
use blocking::MSG_PEEK;

const EPIPE: i32 = 32;
const MSG_TRUNC: u64 = 0x20;

#[derive(Clone, Copy)]
pub(super) struct Datagram {
    pub(super) rx: u32,
    /// The queue of the partner after connect(), or 0. Holds a writer.
    pub(super) tx: u32,
    /// The binding, or 0 without a name.
    pub(super) token: u32,
    /// shutdown() has ended sending.
    silent: bool,
}

impl Datagram {
    pub(super) fn new() -> Option<Self> {
        match anon_pipe::create_socket(true) {
            0 => None,
            rx => Some(Self { rx, tx: 0, token: 0, silent: false }),
        }
    }

    /// Two sockets that are connected to each other.
    pub(super) fn pair() -> Option<[Self; 2]> {
        let mut a = Self::new()?;
        let Some(mut b) = Self::new() else {
            a.release();
            return None;
        };
        a.tx = b.rx;
        b.tx = a.rx;
        anon_pipe::incref_write(a.rx);
        anon_pipe::incref_write(b.rx);
        anon_pipe::set_only_sender(a.rx, b.rx);
        anon_pipe::set_only_sender(b.rx, a.rx);
        Some([a, b])
    }

    pub(super) fn release(self) {
        if self.token != 0 {
            unix::release(self.token);
        }
        anon_pipe::decref_read(self.rx);
        anon_pipe::decref_write(self.rx);
        if self.tx != 0 {
            anon_pipe::decref_write(self.tx);
        }
    }

    /// Events, and the generations of arrivals and of room.
    pub(super) fn readiness(self, events: i16) -> (i16, u64, u32) {
        let (available, ended, writes) = anon_pipe::read_status(self.rx);
        let mut ready = 0;
        if available || ended { ready |= 0x1; } // POLLIN
        if ended { ready |= 0x2000; } // POLLRDHUP
        let mut reads = 0;
        // Sending to a partner that has ended reports its error at once.
        let (room, broken) = if self.tx == 0 { (true, false) } else {
            let (room, broken, count) = anon_pipe::write_status(self.tx);
            reads = count;
            (room, broken)
        };
        if room || broken { ready |= 0x4; } // POLLOUT
        (events & ready, writes as u64, reads)
    }

    /// The writer to use for one message. The caller gives it back.
    fn target(self, ptr: u64, len: u64) -> Result<u32, i32> {
        if self.silent {
            return Err(EPIPE);
        }
        let queue = match (ptr, self.tx) {
            (0, 0) => return Err(ENOTCONN),
            (0, tx) => tx,
            _ => unix::datagram_queue(ptr, len)?,
        };
        if !anon_pipe::try_retain(queue, false, true) {
            return Err(ECONNREFUSED);
        }
        let partner = anon_pipe::only_sender(queue);
        if partner != 0 && partner != self.rx {
            anon_pipe::decref_write(queue);
            return Err(EPERM);
        }
        Ok(queue)
    }

    fn deliver(
        self, id: u32, entry: &LinuxSocketEntry, name: (u64, u64), nonblock: bool,
        write: impl FnOnce(u32, Option<Arc<[u8]>>) -> Result<u64, i32>,
    ) -> Result<u64, i32> {
        let tx = self.target(name.0, name.1)?;
        let sent = blocking::limit_pair(id, entry, Side::Send, nonblock, tx)
            .and_then(|()| write(tx, unix::queue_name(self.rx)));
        anon_pipe::decref_write(tx);
        sent.map_err(|errno| if errno == EPIPE { ECONNREFUSED } else { errno })
    }

    pub(super) fn send(
        self, id: u32, entry: &LinuxSocketEntry, data: Payload, len: u64, name: (u64, u64), nonblock: bool,
    ) -> Result<u64, i32> {
        if len > anon_pipe::UNIX_PACKET_MAX as u64 {
            return Err(90); // EMSGSIZE
        }
        let bytes = if len == 0 { Default::default() } else { data.part(0, len as usize).ok_or(EFAULT)? };
        let (pid, uid, gid) = scheduler::linux_socket_credentials(None).ok_or(ESRCH)?;
        self.deliver(id, entry, name, nonblock, |tx, from| {
            let info = anon_pipe::PacketInfo { pid, uid, gid, len: 0, rights: None, from };
            match anon_pipe::write_with_info(tx, &bytes, nonblock, true, info, true) {
                anon_pipe::INTERRUPTED => Err(ERESTARTSYS),
                anon_pipe::FULL => Err(EAGAIN),
                0 if len != 0 => Err(EAGAIN),
                u32::MAX => Err(EPIPE),
                n => Ok(n as u64),
            }
        })
    }

    pub(super) fn send_message(
        self, fd: u32, id: u32, entry: &LinuxSocketEntry, msg: &Message, flags: u64,
    ) -> Result<u64, i32> {
        let nonblock = fd_nonblock(fd) || flags & MSG_DONTWAIT != 0;
        self.deliver(id, entry, (msg.name, msg.namelen), nonblock, |tx, from| {
            rights::send(fd, tx, msg, flags, true, from)
        })
    }

    pub(super) fn receive(
        self, id: u32, entry: &LinuxSocketEntry, ptr: u64, len: u64, flags: u64, nonblock: bool, name: (u64, u64),
    ) -> Result<u64, i32> {
        let (copied, total, from) = if flags & MSG_PEEK != 0 {
            let (bytes, total, from) = self.peek(id, entry, len as usize, nonblock)?;
            if !bytes.is_empty() && !handlers::helpers::copy_to_user_bytes(ptr, &bytes, bytes.len()) {
                return Err(EFAULT);
            }
            (bytes.len() as u64, total, from)
        } else {
            blocking::limit_pair(id, entry, Side::Receive, nonblock, self.rx)?;
            let mut info = None;
            let n = pair_read_info(self.rx, ptr, len, nonblock, &mut info);
            if linux_is_err(n) {
                return Err(-(n as i64) as i32);
            }
            let (total, from) = info.map_or((n as usize, None), |info| (info.len as usize, info.from));
            (n, total, from)
        };
        if name.0 != 0 {
            copy_sender(name.0, name.1, from.as_deref())?;
        }
        Ok(if flags & MSG_TRUNC != 0 { total as u64 } else { copied })
    }

    /// The next message without taking it, for a program that asks for its size.
    pub(super) fn peek_message(
        self, id: u32, entry: &LinuxSocketEntry, msg: &Message, flags: u64, nonblock: bool,
    ) -> Result<u64, i32> {
        let parts = rights::vectors(msg, false, true, anon_pipe::UNIX_PACKET_MAX)?;
        let room = parts.iter().map(|(_, n)| n).sum();
        let (bytes, total, from) = self.peek(id, entry, room, nonblock)?;
        let mut rest = &bytes[..];
        for (ptr, n) in parts {
            let (part, after) = rest.split_at(n.min(rest.len()));
            if !part.is_empty() && !handlers::helpers::copy_to_user_bytes(ptr, part, part.len()) {
                return Err(EFAULT);
            }
            rest = after;
        }
        if msg.name != 0 {
            copy_sender(msg.name, msg.namelen_ptr(), from.as_deref())?;
        }
        msg.finish(0, if total > bytes.len() { MSG_TRUNC as u32 } else { 0 })?;
        Ok(if flags & MSG_TRUNC != 0 { total } else { bytes.len() } as u64)
    }

    #[allow(clippy::type_complexity)]
    fn peek(
        self, id: u32, entry: &LinuxSocketEntry, room: usize, nonblock: bool,
    ) -> Result<(Vec<u8>, usize, Option<Arc<[u8]>>), i32> {
        loop {
            let mut ended = false;
            blocking::wait(id, entry, Side::Receive, nonblock, || {
                let (ready, closed, _) = anon_pipe::read_status(self.rx);
                ended = closed && !ready;
                ready || closed
            })?;
            if ended {
                return Ok((Vec::new(), 0, None));
            }
            // Another thread may have taken it in the meantime.
            if let Some(found) = anon_pipe::peek_packet(self.rx, room) {
                return Ok(found);
            }
        }
    }
}

/// Senders without a name have an address of length zero.
pub(super) fn copy_sender(ptr: u64, lenp: u64, from: Option<&[u8]>) -> Result<(), i32> {
    copy_sockaddr(ptr, lenp, from.unwrap_or(&[]))
}

/// Change the state under the lock of the table. None: it is closed.
fn update<T>(id: u32, change: impl FnOnce(&mut Datagram) -> T) -> Option<T> {
    let index = socket_index(id)?;
    match &mut LINUX_SOCKETS.lock()[index].state {
        LinuxSocketState::UnixDatagram(own) => Some(change(own)),
        _ => None,
    }
}

/// The binding of a socket that has none yet.
pub(super) fn set_name(id: u32, token: u32) -> bool {
    update(id, |own| own.token == 0 && { own.token = token; true }).unwrap_or(false)
}

pub(super) fn connect(id: u32, ptr: u64, len: u64) -> u64 {
    let Some(LinuxSocketState::UnixDatagram(own)) = socket_entry(id).map(|entry| entry.state) else {
        return linux_err(EBADF);
    };
    if len < 2 {
        return linux_err(EINVAL);
    }
    let Some(family) = handlers::helpers::copy_user_bytes(ptr, 2, 2) else { return linux_err(EFAULT) };
    let tx = if family == [0, 0] {
        0 // AF_UNSPEC ends the connection.
    } else {
        match (Datagram { silent: false, ..own }).target(ptr, len) {
            Ok(tx) => tx,
            Err(errno) => return linux_err(errno),
        }
    };
    let old = update(id, |own| core::mem::replace(&mut own.tx, tx));
    if old.is_some() {
        anon_pipe::set_only_sender(own.rx, tx);
    }
    // The previous partner, or the new one if the socket was closed.
    let unused = old.unwrap_or(tx);
    if unused != 0 {
        anon_pipe::decref_write(unused);
    }
    if old.is_some() { 0 } else { linux_err(EBADF) }
}

pub(super) fn shutdown(id: u32, own: Datagram, how: u64) -> u64 {
    if own.tx == 0 {
        return linux_err(ENOTCONN);
    }
    if how != 1 {
        anon_pipe::shutdown_channel(own.rx);
    }
    if how != 0 {
        update(id, |own| own.silent = true);
    }
    0
}
