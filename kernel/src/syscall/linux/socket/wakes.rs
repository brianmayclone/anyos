//! What wakes a thread that waits for a socket.
use super::*;
use crate::ipc::watch::{notify, Source};

pub(in crate::syscall::linux) enum Wakes {
    /// The channels of a connected Unix socket
    Pair { rx: u32, tx: u32 },
    Listener(u32),
    /// This source, if there is one yet, and [`changed`]. With `true` the
    /// source is another one after a change.
    Inet(Option<Source>, bool),
}

/// The socket became another kind of socket, or has an answer. Call it
/// without the lock of the table.
pub(super) fn changed(socket_id: u32) {
    notify(Source::Socket(socket_id));
}

/// Whether the packets of this address never reach an adapter.
fn here(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(ip) => ip.0[0] == 127,
        IpAddr::V6(ip) => ip.is_loopback(),
    }
}

/// None if the thread has to look by itself. `announced` gets whether adapters
/// tell of frames now, if the answer depends on it.
pub(in crate::syscall::linux) fn wakes(socket_id: u32, announced: &mut Option<bool>) -> Option<Wakes> {
    use LinuxSocketState::*;
    let entry = socket_entry(socket_id)?;
    let v4 = |ip| here(IpAddr::V4(Ipv4Addr(ip)));
    let v6 = |ip| here(IpAddr::V6(Ipv6Addr(ip)));
    let (source, local, becomes) = match entry.state {
        UnixPair { rx, tx, .. } => return Some(Wakes::Pair { rx, tx }),
        UnixDatagram(own) => return Some(Wakes::Pair { rx: own.rx, tx: own.tx }),
        UnixBound { token } => return Some(Wakes::Listener(token)),
        Route(_) => return Some(Wakes::Inet(Some(Source::Devices), false)),
        Echo { .. } => return None,
        TcpConnected { tcp_id, remote_ip, .. } => (Source::Tcp(tcp_id), v4(remote_ip), false),
        TcpConnectedV6 { tcp_id, remote_ip, .. } => (Source::Tcp(tcp_id), v6(remote_ip), false),
        TcpConnecting { tcp_id, remote_ip, .. } => (Source::Tcp(tcp_id), v4(remote_ip), true),
        TcpConnectingV6 { tcp_id, remote_ip, .. } => (Source::Tcp(tcp_id), v6(remote_ip), true),
        TcpListener { listener_id, address, .. } => (Source::Tcp(listener_id), here(address), false),
        Udp { local_port, .. } | UdpV6 { local_port, .. } if local_port != 0 => {
            (Source::Udp(local_port), false, false)
        }
        _ => return Some(Wakes::Inet(None, true)),
    };
    // Nobody but the programs repeats segments in a network of their own.
    let rings = netns::current_id() == 0
        && (local || *announced.get_or_insert_with(crate::net::worker::wakes));
    rings.then_some(Wakes::Inet(Some(source), becomes))
}
