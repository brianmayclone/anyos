//! Linux procfs TCP rows for sockets visible in the caller's LXE context.
use super::*;
use crate::net::tcp::tcb::TcpState;
use crate::task::scheduler;
use core::fmt::{self, Write};

struct Address(IpAddr, u16);

impl fmt::Display for Address {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        // proc/net renders each network-order word as a native-endian u32.
        match self.0 {
            IpAddr::V4(ip) => write!(out, "{:08X}", u32::from_ne_bytes(ip.0))?,
            IpAddr::V6(ip) => {
                for word in ip.0.chunks_exact(4) {
                    write!(out, "{:08X}", u32::from_ne_bytes(word.try_into().unwrap()))?;
                }
            }
        }
        write!(out, ":{:04X}", self.1)
    }
}

struct Row {
    local: Address,
    remote: Address,
    state: u8,
    tx: usize,
    rx: usize,
    retries: u32,
}

fn row(socket: LinuxSocketEntry) -> Option<Row> {
    let tcp_id = match socket.state {
        LinuxSocketState::TcpListener {
            address,
            local_port,
            ..
        } => {
            let remote = match address {
                IpAddr::V4(_) => IpAddr::V4(Ipv4Addr::ZERO),
                IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
            };
            return Some(Row {
                local: Address(address, local_port),
                remote: Address(remote, 0),
                state: 0x0A,
                tx: 0,
                rx: 0,
                retries: 0,
            });
        }
        LinuxSocketState::TcpConnected { tcp_id, .. }
        | LinuxSocketState::TcpConnectedV6 { tcp_id, .. }
        | LinuxSocketState::TcpConnecting { tcp_id, .. }
        | LinuxSocketState::TcpConnectingV6 { tcp_id, .. } => tcp_id,
        _ => return None,
    };
    let stack = crate::net::namespace::current();
    let table = stack.tcp.lock();
    let t = table.as_ref()?.get(tcp_id as usize)?.as_ref()?;
    if t.stream.key != socket.stream_key {
        return None;
    }
    let state = match t.state {
        TcpState::Established => 1,
        TcpState::SynSent => 2,
        TcpState::SynReceived => 3,
        TcpState::FinWait1 => 4,
        TcpState::FinWait2 => 5,
        TcpState::TimeWait => 6,
        TcpState::CloseWait => 8,
        TcpState::LastAck => 9,
        TcpState::Closed | TcpState::Listen => return None,
    };
    let (local, remote) = if t.is_ipv6 {
        (IpAddr::V6(t.local_ip6), IpAddr::V6(t.remote_ip6))
    } else {
        (IpAddr::V4(t.local_ip), IpAddr::V4(t.remote_ip))
    };
    let shown = |ip| match ip {
        IpAddr::V4(ip) if socket.kind == LinuxSocketKind::Inet6Stream => IpAddr::V6(ipv4_mapped_v6(ip)),
        ip => ip,
    };
    let (local, remote) = (shown(local), shown(remote));
    Some(Row {
        local: Address(local, t.local_port),
        remote: Address(remote, t.remote_port),
        state,
        tx: t.send_buf.len(),
        rx: t.recv_buf.len(),
        retries: t.retransmit_count,
    })
}

pub(in crate::syscall::linux) fn tcp_table(ipv6: bool) -> Vec<u8> {
    let kind = if ipv6 {
        LinuxSocketKind::Inet6Stream
    } else {
        LinuxSocketKind::InetStream
    };
    // Take generation numbers before the access check and verify them again
    // afterwards. Do not nest the scheduler, Linux socket and TCP locks.
    let network = netns::current_id();
    // Sockets opened after this are not part of the snapshot.
    let slots = SOCKET_SLOTS.load(Ordering::Acquire);
    let mut candidates = Vec::with_capacity(slots);
    {
        let sockets = LINUX_SOCKETS.lock();
        for (index, socket) in sockets.iter().take(slots).enumerate() {
            if socket.in_use && socket.network == network && socket.kind == kind {
                candidates.push((index, socket.stream_key));
            }
        }
    }
    let visible = scheduler::linux_visible_socket_ids(slots);
    let mut text = String::from(if ipv6 {
        "  sl  local_address                         remote_address                        st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n"
    } else {
        "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n"
    });
    let mut slot = 0;
    for (index, inode) in candidates {
        if !visible[index] {
            continue;
        }
        let Some(socket) = socket_entry(index as u32 + 1) else {
            continue;
        };
        if socket.stream_key != inode {
            continue;
        }
        let Some(row) = row(socket) else { continue };
        // No Linux-specific timer or kernel pointer is exported.
        let _ = writeln!(
            text,
            "{slot:4}: {} {} {:02X} {:08X}:{:08X} 00:00000000 {:08X} {:5} 0 {inode}",
            row.local, row.remote, row.state, row.tx, row.rx, row.retries, socket.owner_uid
        );
        slot += 1;
    }
    text.into_bytes()
}
