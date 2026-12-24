//! Options of UDP sockets. They belong to the socket, so they can be set
//! before it has a port and end together with it.
use super::*;

pub(super) const SO_BROADCAST: u64 = 6;
const DEFAULT_BUFFER: u32 = 64 * 1024;

#[derive(Clone, Copy)]
pub(super) struct Options {
    /// Kept for the program. A port still has a single owner.
    reuse_address: bool,
    broadcast: bool,
    /// Requested sizes. The receive queue is limited by datagrams, not bytes.
    send_buffer: u32,
    receive_buffer: u32,
}

impl Options {
    pub(super) const DEFAULT: Self = Self {
        reuse_address: false,
        broadcast: false,
        send_buffer: DEFAULT_BUFFER,
        receive_buffer: DEFAULT_BUFFER,
    };

    fn get(&self, option: u64) -> Option<u32> {
        Some(match option {
            SO_REUSEADDR => self.reuse_address as u32,
            SO_BROADCAST => self.broadcast as u32,
            SO_SNDBUF => self.send_buffer,
            SO_RCVBUF => self.receive_buffer,
            _ => return None,
        })
    }

    fn set(&mut self, option: u64, value: i32) -> Result<(), i32> {
        match option {
            SO_REUSEADDR => self.reuse_address = value != 0,
            SO_BROADCAST => self.broadcast = value != 0,
            SO_SNDBUF if value >= 0 => self.send_buffer = value as u32,
            SO_RCVBUF if value >= 0 => self.receive_buffer = value as u32,
            SO_SNDBUF | SO_RCVBUF => return Err(EINVAL),
            _ => return Err(ENOPROTOOPT),
        }
        Ok(())
    }
}

/// Whether this module answers for the option of this socket.
pub(super) fn handles(kind: LinuxSocketKind, level: u64, option: u64) -> bool {
    level == SOL_SOCKET
        && matches!(kind, LinuxSocketKind::InetDatagram | LinuxSocketKind::Inet6Datagram)
        && Options::DEFAULT.get(option).is_some()
}

pub(super) fn get(entry: &LinuxSocketEntry, option: u64) -> Option<u32> {
    entry.datagram_options.get(option)
}

pub(super) fn configure(id: u32, option: u64, ptr: u64, len: u64) -> Result<u64, i32> {
    if (len as i32) < 4 {
        return Err(EINVAL);
    }
    let bytes = handlers::helpers::copy_user_bytes(ptr, 4, 4).ok_or(EFAULT)?;
    let value = i32::from_ne_bytes(bytes.try_into().unwrap());
    let mut table = LINUX_SOCKETS.lock();
    let socket = &mut table[socket_index(id).ok_or(EBADF)?];
    if !socket.in_use {
        return Err(EBADF);
    }
    socket.datagram_options.set(option, value)?;
    Ok(0)
}

/// Sends to an IPv4 address. A broadcast needs the consent of the program.
pub(super) fn send(entry: &LinuxSocketEntry, ip: Ipv4Addr, from: u16, to: u16, data: &[u8]) -> Result<(), i32> {
    let mask = crate::net::namespace::current().config().mask;
    let broadcast = ip == Ipv4Addr::BROADCAST || ip.is_broadcast_for(mask);
    if broadcast && !entry.datagram_options.broadcast {
        return Err(EACCES);
    }
    if crate::net::udp::send_unchecked(ip, from, to, data) { Ok(()) } else { Err(EAGAIN) }
}
