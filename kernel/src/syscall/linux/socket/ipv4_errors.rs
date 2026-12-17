//! Linux IPv4 UDP extended errors. The anyOS IPv4 transmitter uses DF and
//! a 1500-byte MTU. Queue local MTU errors separately from incoming data.
//! The native network stack does not yet deliver remote ICMP errors here.
use super::*;
use handlers::helpers::{copy_to_user_bytes, copy_user_bytes};

pub(super) const IP_RECVERR: u64 = 11;
pub(super) const MSG_ERRQUEUE: u64 = 0x2000;
const MSG_CTRUNC: u32 = 8;
const EMSGSIZE: i32 = 90;
const MTU: usize = 1500;
pub(super) const MAX_PAYLOAD: usize = MTU - 20 - 8;

#[derive(Clone, Copy)]
pub(super) struct Queue {
    pub enabled: bool,
    count: u8,
    destinations: [([u8; 4], u16); 4],
}

impl Queue {
    pub const EMPTY: Self = Self {
        enabled: false,
        count: 0,
        destinations: [([0; 4], 0); 4],
    };

    pub fn pending(&self) -> bool {
        self.count != 0
    }
}

pub(super) fn configure(id: u32, ptr: u64, len: u64) -> Result<u64, i32> {
    if len == 0 {
        return Err(EINVAL);
    }
    let bytes = copy_user_bytes(ptr, if len >= 4 { 4 } else { 1 }, 4).ok_or(EFAULT)?;
    let index = socket_index(id).ok_or(EBADF)?;
    let mut table = LINUX_SOCKETS.lock();
    let socket = &mut table[index];
    if socket.kind != LinuxSocketKind::InetDatagram {
        return Err(92); // ENOPROTOOPT
    }
    socket.errors.enabled = bytes.iter().any(|b| *b != 0);
    if !socket.errors.enabled {
        socket.errors.count = 0;
    }
    Ok(0)
}

pub(super) fn too_large(id: u32, ip: Ipv4Addr, port: u16) -> u64 {
    if let Some(index) = socket_index(id) {
        let mut table = LINUX_SOCKETS.lock();
        let queue = &mut table[index].errors;
        if queue.enabled && (queue.count as usize) < queue.destinations.len() {
            queue.destinations[queue.count as usize] = (ip.0, port);
            queue.count += 1;
        }
    }
    linux_err(EMSGSIZE)
}

pub(super) fn receive(
    id: u32,
    name: u64,
    namelen_ptr: u64,
    msg: Option<&Message>,
) -> Result<u64, i32> {
    let index = socket_index(id).ok_or(EBADF)?;
    let (ip, port) = {
        let mut table = LINUX_SOCKETS.lock();
        let queue = &mut table[index].errors;
        if !queue.pending() {
            return Err(EAGAIN);
        }
        let first = queue.destinations[0];
        queue.destinations.rotate_left(1);
        queue.count -= 1;
        first
    };
    if name != 0 {
        let len = copy_user_bytes(namelen_ptr, 4, 4).ok_or(EFAULT)?;
        let len = u32::from_ne_bytes(len.try_into().map_err(|_| EFAULT)?) as usize;
        let mut addr = [0; 16];
        addr[..2].copy_from_slice(&(AF_INET as u16).to_ne_bytes());
        addr[2..4].copy_from_slice(&port.to_be_bytes());
        addr[4..8].copy_from_slice(&ip);
        if (len != 0 && !copy_to_user_bytes(name, &addr[..len.min(16)], 16))
            || !copy_to_user_bytes(namelen_ptr, &16u32.to_ne_bytes(), 4)
        {
            return Err(EFAULT);
        }
    }
    if let Some(msg) = msg {
        // sock_extended_err followed by a zero sockaddr_in (local error,
        // AF_UNSPEC offender). Only the cmsghdr depends on the ABI.
        let header = msg.header_len();
        let size = header + 32;
        let mut flags = MSG_ERRQUEUE as u32;
        let used = if msg.capacity < header {
            0
        } else {
            msg.capacity.min(size)
        };
        if used < size {
            flags |= MSG_CTRUNC;
        }
        if used != 0 {
            let mut out = [0; 48];
            msg.write_cmsg_level(&mut out, 0, IP_RECVERR as u32, used);
            let error = &mut out[header..];
            error[..4].copy_from_slice(&EMSGSIZE.to_ne_bytes());
            error[4] = 1; // SO_EE_ORIGIN_LOCAL
            error[8..12].copy_from_slice(&(MTU as u32).to_ne_bytes());
            if !copy_to_user_bytes(msg.control, &out[..used], out.len()) {
                return Err(EFAULT);
            }
        }
        msg.finish(used, flags)?;
    }
    Ok(0)
}
