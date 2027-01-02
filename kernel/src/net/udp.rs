//! UDP (User Datagram Protocol) -- connectionless datagram transport.
//! Supports port binding, non-blocking and blocking receive, raw sends for DHCP,
//! per-port options (broadcast, receive timeout), and multicast/broadcast destinations.

use crate::ipc::watch::{notify, Source};
use crate::net::namespace::{self, NetworkNamespace};
use super::ipv4::Ipv4Packet;
use super::types::{IpAddr, Ipv4Addr, Ipv6Addr};
use super::udp_audience::{self, Audience};
use alloc::collections::BTreeMap;
use alloc::collections::VecDeque;
use alloc::vec::Vec;

const UDP_HEADER_LEN: usize = 8;
const MAX_QUEUE_LEN: usize = 128;

// Socket option constants (match stdlib)
pub const SO_BROADCAST: u32 = 1;
pub const SO_RCVTIMEO: u32 = 2;

/// A received UDP datagram with source address/port and payload.
#[derive(Clone)]
pub struct UdpDatagram {
    pub interface: u32,
    pub src_ip: IpAddr,
    pub src_port: u16,
    pub data: Vec<u8>,
}

/// Per-port configuration and receive queue.
pub(super) struct PortConfig {
    queue: VecDeque<UdpDatagram>,
    /// Datagrams queued so far, for edge-triggered pollers.
    arrivals: u64,
    broadcast: bool,
    timeout_ms: u32,
    owner_tid: u32,
    /// Only this user can use the port by its number.
    user: u16,
    /// Set if the program is only for its own user.
    audience: Option<Audience>,
}

impl PortConfig {
    fn new(tid: u32, (user, audience): (u16, Option<Audience>)) -> Self {
        PortConfig {
            queue: VecDeque::new(),
            arrivals: 0,
            broadcast: false,
            timeout_ms: 0,
            owner_tid: tid,
            user,
            audience,
        }
    }
}

/// UDP binding info returned by `list_bindings()`.
pub struct UdpBindInfo {
    pub port: u16,
    pub owner_tid: u32,
    pub recv_queue_len: u16,
}

/// Initialize the UDP subsystem. Must be called before binding ports.
pub fn init() {
    let mut ports = namespace::INITIAL.udp.lock();
    *ports = Some(BTreeMap::new());
}

/// Bind to a UDP port (creates a receive queue). Returns true if newly bound.
pub fn bind(port: u16) -> bool {
    let tid = crate::task::scheduler::current_tid();
    bind_with_tid(port, tid)
}

/// Reserve a descriptor-owned port under the port-table lock. Every stack
/// starts its own sequence even if another stack already uses this port.
pub fn bind_ephemeral() -> Option<u16> {
    use alloc::collections::btree_map::Entry;
    use core::sync::atomic::Ordering;
    const FIRST: u32 = 49152;
    const SPAN: u32 = 60999 - FIRST + 1;
    let stack = namespace::current();
    let binder = udp_audience::binder();
    let mut ports = stack.udp.lock();
    let map = ports.as_mut()?;
    let start = stack.next_udp.load(Ordering::Relaxed);
    for step in 0..SPAN {
        let offset = (start + step) % SPAN;
        let port = (FIRST + offset) as u16;
        if let Entry::Vacant(slot) = map.entry(port) {
            slot.insert(PortConfig::new(0, binder));
            stack.next_udp.store(offset + 1, Ordering::Relaxed);
            return Some(port);
        }
    }
    None
}

/// Bind to a UDP port with an explicit owner TID. Used by internal callers.
pub fn bind_with_tid(port: u16, tid: u32) -> bool {
    let stack = &*namespace::current();
    let binder = udp_audience::binder();
    let mut ports = stack.udp.lock();
    if let Some(map) = ports.as_mut() {
        if map.contains_key(&port) {
            return false; // already bound
        }
        map.insert(port, PortConfig::new(tid, binder));
        true
    } else {
        false
    }
}

/// Whether the running program may send from a port by its number. Nobody can
/// speak for the port of another user. Descriptors do not need this.
pub fn open_to_current(port: u16) -> bool {
    settings_for_current(port).is_some()
}

/// The user of a port and its timeout for receiving, None if it belongs to
/// somebody else. Threads and programs of one user can share a port.
pub fn settings_for_current(port: u16) -> Option<(u16, u32)> {
    let tid = crate::task::scheduler::current_tid();
    let stack = &*namespace::current();
    let find = || {
        let ports = stack.udp.lock();
        ports.as_ref().and_then(|map| map.get(&port)).map(|cfg| (cfg.owner_tid, cfg.user, cfg.timeout_ms))
    };
    match find() {
        // Whoever has bound it needs no look at the accounts.
        Some((owner, user, timeout)) if owner == tid => Some((user, timeout)),
        Some((_, user, timeout)) => (user == crate::task::scheduler::current_thread_uid()).then_some((user, timeout)),
        None => Some((crate::task::scheduler::current_thread_uid(), 0)),
    }
}

/// Remember whom the port of the running program has asked, None for a group.
fn asks(stack: &NetworkNamespace, from: u16, ip: Option<IpAddr>, port: u16) {
    if !udp_audience::used() {
        return;
    }
    let user = crate::task::scheduler::current_thread_uid();
    let mut ports = stack.udp.lock();
    if let Some(audience) = ports.as_mut().and_then(|map| map.get_mut(&from)).and_then(|cfg| cfg.audience.as_mut()) {
        audience.asks(user, ip, port);
    }
}

/// The user who sends a packet that has not left this computer. Such packets
/// are delivered by the sending thread itself.
fn sender(local: bool) -> Option<u16> {
    (local && udp_audience::used()).then(crate::task::scheduler::current_thread_uid)
}

/// Unbind a UDP port
pub fn unbind(port: u16) {
    let stack = &*namespace::current();
    let mut ports = stack.udp.lock();
    if let Some(map) = ports.as_mut() {
        map.remove(&port);
    }
}

/// Release all UDP ports owned by a specific thread/process.
pub fn cleanup_for_thread(tid: u32) {
    namespace::for_each(|stack| cleanup_in(stack, tid));
}

fn cleanup_in(stack: &NetworkNamespace, tid: u32) {
    let mut ports = stack.udp.lock();
    if let Some(map) = ports.as_mut() {
        map.retain(|_, cfg| cfg.owner_tid != tid);
    }
}

/// Set a per-port option. Returns true on success.
pub fn set_opt(port: u16, opt: u32, val: u32) -> bool {
    let stack = &*namespace::current();
    let mut ports = stack.udp.lock();
    if let Some(map) = ports.as_mut() {
        if let Some(cfg) = map.get_mut(&port) {
            match opt {
                SO_BROADCAST => {
                    cfg.broadcast = val != 0;
                    true
                }
                SO_RCVTIMEO => {
                    cfg.timeout_ms = val;
                    true
                }
                _ => false,
            }
        } else {
            false
        }
    } else {
        false
    }
}

/// Check if broadcast is enabled on a port.
pub fn is_broadcast_enabled(port: u16) -> bool {
    let stack = &*namespace::current();
    let ports = stack.udp.lock();
    if let Some(map) = ports.as_ref() {
        if let Some(cfg) = map.get(&port) {
            return cfg.broadcast;
        }
    }
    false
}

/// Send a UDP datagram. For broadcast destinations, the source port must have
/// SO_BROADCAST enabled (or `force_broadcast` must be true for internal callers).
pub fn send(dst_ip: Ipv4Addr, src_port: u16, dst_port: u16, data: &[u8]) -> bool {
    let stack = &*namespace::current();
    // Check broadcast permission
    if dst_ip == Ipv4Addr::BROADCAST || dst_ip.is_broadcast_for(stack.config().mask) {
        if !is_broadcast_enabled(src_port) {
            return false;
        }
    }
    send_unchecked(dst_ip, src_port, dst_port, data)
}

/// Internal send without broadcast permission check (for kernel-internal callers like DHCP).
pub fn send_unchecked(dst_ip: Ipv4Addr, src_port: u16, dst_port: u16, data: &[u8]) -> bool {
    let stack = &*namespace::current();
    let total_len = UDP_HEADER_LEN + data.len();
    let mut udp = Vec::with_capacity(total_len);

    udp.push((src_port >> 8) as u8);
    udp.push((src_port & 0xFF) as u8);
    udp.push((dst_port >> 8) as u8);
    udp.push((dst_port & 0xFF) as u8);
    udp.push((total_len >> 8) as u8);
    udp.push((total_len & 0xFF) as u8);
    udp.push(0);
    udp.push(0); // Checksum (0 = disabled for now)
    udp.extend_from_slice(data);

    let group = dst_ip == Ipv4Addr::BROADCAST || dst_ip.is_multicast() || dst_ip.is_broadcast_for(stack.config().mask);
    asks(stack, src_port, (!group).then_some(IpAddr::V4(dst_ip)), dst_port);
    super::ipv4::send_ipv4_in(stack, dst_ip, super::ipv4::PROTO_UDP, &udp)
}

/// Send a UDP datagram with raw IP (for DHCP before config)
pub(super) fn send_raw(
    src_ip: Ipv4Addr,
    dst_ip: Ipv4Addr,
    dst_mac: super::types::MacAddr,
    src_port: u16,
    dst_port: u16,
    data: &[u8],
    generation: u64,
) -> bool {
    let total_len = UDP_HEADER_LEN + data.len();
    let mut udp = Vec::with_capacity(total_len);

    udp.push((src_port >> 8) as u8);
    udp.push((src_port & 0xFF) as u8);
    udp.push((dst_port >> 8) as u8);
    udp.push((dst_port & 0xFF) as u8);
    udp.push((total_len >> 8) as u8);
    udp.push((total_len & 0xFF) as u8);
    udp.push(0);
    udp.push(0);
    udp.extend_from_slice(data);

    super::ipv4::send_ipv4_raw_generation(src_ip, dst_ip, dst_mac, super::ipv4::PROTO_UDP, &udp, generation)
}

/// Receive a UDP datagram on a bound port (non-blocking)
pub fn recv(port: u16) -> Option<UdpDatagram> {
    recv_as(port, None)
}

/// The same, with a user only while the port belongs to them. It can change
/// hands while a program waits.
pub fn recv_as(port: u16, user: Option<u16>) -> Option<UdpDatagram> {
    let stack = &*namespace::current();
    let mut ports = stack.udp.lock();
    if let Some(map) = ports.as_mut() {
        if let Some(cfg) = map.get_mut(&port).filter(|cfg| user.is_none_or(|user| user == cfg.user)) {
            return cfg.queue.pop_front();
        }
    }
    None
}

/// The first queued datagram, which stays queued.
pub fn peek(port: u16) -> Option<UdpDatagram> {
    let stack = &*namespace::current();
    let ports = stack.udp.lock();
    ports.as_ref()?.get(&port)?.queue.front().cloned()
}

/// Whether a datagram is queued, even an empty one, and how many ever were.
pub fn readiness(port: u16) -> (bool, u64) {
    let stack = &*namespace::current();
    let ports = stack.udp.lock();
    ports
        .as_ref()
        .and_then(|map| map.get(&port))
        .map_or((false, 0), |cfg| (!cfg.queue.is_empty(), cfg.arrivals))
}

/// Return the number of bytes in the first queued datagram for a bound port.
pub fn recv_available(port: u16) -> u32 {
    let stack = &*namespace::current();
    let ports = stack.udp.lock();
    if let Some(map) = ports.as_ref() {
        if let Some(cfg) = map.get(&port) {
            return cfg
                .queue
                .front()
                .map(|dgram| dgram.data.len().min(u32::MAX as usize) as u32)
                .unwrap_or(0);
        }
    }
    0
}

/// Receive a UDP datagram with timeout (blocking with polling), see `recv_as`.
pub fn recv_timeout(port: u16, user: Option<u16>, timeout_ticks: u32) -> Option<UdpDatagram> {
    let start = crate::arch::hal::timer_current_ticks();
    loop {
        super::poll();

        if let Some(dgram) = recv_as(port, user) {
            return Some(dgram);
        }

        let now = crate::arch::hal::timer_current_ticks();
        if now.wrapping_sub(start) >= timeout_ticks {
            return None;
        }

        super::wait_for_poll_progress();
    }
}

/// Handle an incoming UDP packet. `local`: a program here has just sent it.
pub fn handle_udp(stack: &NetworkNamespace, pkt: &Ipv4Packet<'_>, local: bool) {
    let data = pkt.payload;
    if data.len() < UDP_HEADER_LEN {
        return;
    }

    let src_port = ((data[0] as u16) << 8) | data[1] as u16;
    let dst_port = ((data[2] as u16) << 8) | data[3] as u16;
    let length = ((data[4] as u16) << 8) | data[5] as u16;

    // An outer network spinlock can still mask interrupts here. Skip the
    // optional trace in that case, without changing delivery or wakeups.
    if crate::drivers::serial::is_verbose() && crate::arch::hal::interrupts_enabled() {
        crate::serial_println!("  UDP: {}:{} -> port {} len={}", pkt.src, src_port, dst_port, length);
    }

    if (length as usize) < UDP_HEADER_LEN || (length as usize) > data.len() {
        return;
    }

    let payload = &data[UDP_HEADER_LEN..(length as usize)];

    let sender = sender(local);
    let mut arrived = false;
    let mut ports = stack.udp.lock();
    if let Some(map) = ports.as_mut() {
        if let Some(cfg) = map.get_mut(&dst_port) {
            let admitted = cfg.audience.as_ref().is_none_or(|a| a.admits(sender, IpAddr::V4(pkt.src), src_port));
            if admitted && cfg.queue.len() < MAX_QUEUE_LEN {
                cfg.arrivals += 1;
                arrived = true;
                cfg.queue.push_back(UdpDatagram {
                    interface: 0,
                    src_ip: IpAddr::V4(pkt.src),
                    src_port,
                    data: Vec::from(payload),
                });
            }
        }
    }
    drop(ports);
    if arrived {
        notify(Source::Udp(dst_port));
    }
}

// ── IPv6 support ────────────────────────────────────────────────────

/// Send a UDP datagram over IPv6.
pub fn send_v6(dst_ip: Ipv6Addr, src_port: u16, dst_port: u16, data: &[u8]) -> bool {
    send_v6_hop(dst_ip,src_port,dst_port,data,64)
}
pub fn send_v6_hop(dst_ip:Ipv6Addr,src_port:u16,dst_port:u16,data:&[u8],hop:u8)->bool {
    let stack = &*namespace::current();
    let total_len = UDP_HEADER_LEN + data.len();
    let mut udp = Vec::with_capacity(total_len);

    udp.push((src_port >> 8) as u8);
    udp.push((src_port & 0xFF) as u8);
    udp.push((dst_port >> 8) as u8);
    udp.push((dst_port & 0xFF) as u8);
    udp.push((total_len >> 8) as u8);
    udp.push((total_len & 0xFF) as u8);
    // Checksum placeholder — mandatory for IPv6
    udp.push(0);
    udp.push(0);
    udp.extend_from_slice(data);

    // Compute UDP checksum with IPv6 pseudo-header (mandatory per RFC 8200)
    let cfg = stack.config();
    let src_ip = if dst_ip.is_loopback() {
        Ipv6Addr::LOOPBACK
    } else if dst_ip.is_link_local() || dst_ip.is_multicast() {
        cfg.ipv6_link_local
    } else if !cfg.ipv6_addr.is_unspecified() {
        cfg.ipv6_addr
    } else {
        cfg.ipv6_link_local
    };

    let pseudo_sum = super::checksum::pseudo_header_checksum_v6(
        src_ip.as_bytes(),
        dst_ip.as_bytes(),
        super::ipv6::PROTO_UDP,
        total_len as u32,
    );
    let mut sum = pseudo_sum;
    let mut i = 0;
    while i + 1 < udp.len() {
        sum += ((udp[i] as u32) << 8) | (udp[i + 1] as u32);
        i += 2;
    }
    if i < udp.len() {
        sum += (udp[i] as u32) << 8;
    }
    while sum >> 16 != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    let cksum = !(sum as u16);
    // Per RFC 8200: if computed checksum is 0, set to 0xFFFF
    let cksum = if cksum == 0 { 0xFFFF } else { cksum };
    udp[6] = (cksum >> 8) as u8;
    udp[7] = (cksum & 0xFF) as u8;

    asks(stack, src_port, (!dst_ip.is_multicast()).then_some(IpAddr::V6(dst_ip)), dst_port);
    super::ipv6::send_ipv6_hop(stack, dst_ip, super::ipv6::PROTO_UDP, &udp,hop)
}

/// Handle an incoming UDP packet from IPv6.
pub fn handle_udp_v6(stack: &NetworkNamespace, pkt: &super::ipv6::Ipv6Packet<'_>) {
    let data = pkt.payload;
    if data.len() < UDP_HEADER_LEN {
        return;
    }

    let src_port = ((data[0] as u16) << 8) | data[1] as u16;
    let dst_port = ((data[2] as u16) << 8) | data[3] as u16;
    let length = ((data[4] as u16) << 8) | data[5] as u16;

    if (length as usize) < UDP_HEADER_LEN || (length as usize) > data.len() {
        return;
    }

    if length as usize != data.len() || data[6..8] == [0, 0]
        || !super::checksum::valid_v6(&pkt.src.0, &pkt.dst.0, super::ipv6::PROTO_UDP, data)
    { return; }

    let payload = &data[UDP_HEADER_LEN..(length as usize)];

    let sender = sender(pkt.interface == 2);
    let mut arrived = false;
    let mut ports = stack.udp.lock();
    if let Some(map) = ports.as_mut() {
        if let Some(cfg) = map.get_mut(&dst_port) {
            let admitted = cfg.audience.as_ref().is_none_or(|a| a.admits(sender, IpAddr::V6(pkt.src), src_port));
            if admitted && cfg.queue.len() < MAX_QUEUE_LEN {
                cfg.arrivals += 1;
                arrived = true;
                cfg.queue.push_back(UdpDatagram {
                    interface: pkt.interface,
                    src_ip: IpAddr::V6(pkt.src),
                    src_port,
                    data: Vec::from(payload),
                });
            }
        }
    }
    drop(ports);
    if arrived {
        notify(Source::Udp(dst_port));
    }
}

/// List all bound UDP ports with owner and queue info.
pub fn list_bindings() -> Vec<UdpBindInfo> {
    let stack = &*namespace::current();
    let mut result = Vec::new();
    let ports = stack.udp.lock();
    if let Some(map) = ports.as_ref() {
        for (&port, cfg) in map.iter() {
            result.push(UdpBindInfo {
                port,
                owner_tid: cfg.owner_tid,
                recv_queue_len: cfg.queue.len().min(u16::MAX as usize) as u16,
            });
        }
    }
    result
}

#[cfg(feature = "kunit")]
pub mod kunit_hooks {
    use super::*;

    /// As if a thread of another user had bound the port.
    pub fn give(port: u16, tid: u32, user: u16) {
        if let Some(cfg) = namespace::current().udp.lock().as_mut().and_then(|map| map.get_mut(&port)) {
            (cfg.owner_tid, cfg.user) = (tid, user);
        }
    }
}
