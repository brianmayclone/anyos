//! ICMP (Internet Control Message Protocol) -- handles echo request/reply (ping).
//! Responds to incoming pings and provides a blocking `ping()` API with timeout.

use super::checksum;
use super::ipv4::Ipv4Packet;
use super::types::Ipv4Addr;
use alloc::vec::Vec;

const ICMP_ECHO_REPLY: u8 = 0;
const ICMP_ECHO_REQUEST: u8 = 8;

/// Store for received ping replies
pub(super) struct PingReply {
    src: Ipv4Addr,
    seq: u16,
    ttl: u8,
    data_len: usize,
    tick: u32,
}

/// Send an ICMP echo request (ping)
fn send_echo_request(
    stack: &super::namespace::NetworkNamespace,
    dst: Ipv4Addr,
    seq: u16,
    data: &[u8],
) -> bool {
    let mut icmp = Vec::with_capacity(8 + data.len());
    icmp.push(ICMP_ECHO_REQUEST); // Type
    icmp.push(0); // Code
    icmp.push(0);
    icmp.push(0); // Checksum (placeholder)
    icmp.push(0);
    icmp.push(1); // Identifier (1)
    icmp.push((seq >> 8) as u8); // Sequence (big-endian)
    icmp.push((seq & 0xFF) as u8);
    icmp.extend_from_slice(data);

    // Compute checksum
    let cksum = checksum::internet_checksum(&icmp);
    icmp[2] = (cksum >> 8) as u8;
    icmp[3] = (cksum & 0xFF) as u8;

    super::ipv4::send_ipv4_in(stack, dst, super::ipv4::PROTO_ICMP, &icmp)
}

/// Ping a target with a sequence number and wait for reply.
/// Returns Some(rtt_in_ticks) on success, None on timeout.
pub fn ping(target: Ipv4Addr, seq: u16, timeout_ticks: u32) -> Option<(u32, u8)> {
    let stack = &*super::namespace::current();
    // Clear old replies for this seq
    {
        let mut replies = stack.ping.lock();
        replies.retain(|r| r.seq != seq);
    }

    let payload = b"anyOS ping";
    let start = crate::arch::hal::timer_current_ticks();

    if !send_echo_request(stack, target, seq, payload) {
        return None;
    }

    loop {
        super::poll();

        {
            let mut replies = stack.ping.lock();
            if let Some(idx) = replies.iter().position(|r| r.src == target && r.seq == seq) {
                let reply = replies.remove(idx);
                let rtt = reply.tick.wrapping_sub(start);
                return Some((rtt, reply.ttl));
            }
        }

        let now = crate::arch::hal::timer_current_ticks();
        if now.wrapping_sub(start) >= timeout_ticks {
            return None;
        }

        super::wait_for_poll_progress();
    }
}

const ICMP_DEST_UNREACHABLE: u8 = 3;
const ICMP_TIME_EXCEEDED: u8 = 11;

/// Outcome of a single traceroute probe.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TraceKind {
    /// The destination itself answered with an echo reply.
    Reached = 0,
    /// A router on the path dropped the probe (TTL expired in transit).
    TimeExceeded = 1,
    /// A router or the destination reported the target unreachable.
    Unreachable = 2,
}

struct TraceHit {
    from: Ipv4Addr,
    id: u16,
    seq: u16,
    kind: TraceKind,
    tick: u32,
}

/// Transport of a traceroute probe.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TraceProto {
    /// ICMP echo request; the target answers with an echo reply.
    Icmp,
    /// UDP datagram to a high port; the target answers "port unreachable".
    Udp,
    /// TCP SYN to this port; the target answers SYN-ACK or RST. Both count
    /// as "reached", so the probe cannot tell open from closed ports.
    Tcp(u16),
}

/// A probe in flight. `id` is a kernel-chosen random echo identifier (ICMP)
/// or source port (UDP/TCP), so only the probe's owner can claim its answer;
/// another process cannot guess it, and answers that match no pending probe
/// are dropped on arrival. UDP/TCP probes also check the random destination
/// port (UDP) or initial sequence number (TCP) quoted back to us.
struct TracePending {
    id: u16,
    owner: u32,
    uid: u16,
    seq: u16,
    target: Ipv4Addr,
    proto: TraceProto,
    /// UDP: destination port. TCP: unused (port is in `proto`).
    dport: u16,
    /// TCP: initial sequence number.
    isn: u32,
}

/// Source ports of UDP/TCP probes: outside the ephemeral range (49152+) and
/// the OS-fingerprint probes (41000..42000).
const TRACE_PORT_BASE: u16 = 42000;
const TRACE_PORT_COUNT: u16 = 1000;
/// Destination ports of UDP probes, as classic traceroute uses them.
const TRACE_UDP_BASE: u16 = 33434;
const TRACE_UDP_SPAN: u16 = 100;

/// Probes allowed in flight at once per user / for root.
const TRACE_USER_INFLIGHT: usize = 4;
const TRACE_ROOT_INFLIGHT: usize = 16;
const TRACE_MAX_INFLIGHT: usize = 32;
/// Probes per second per user / root.
const TRACE_USER_RATE: u32 = 40;
const TRACE_ROOT_RATE: u32 = 200;
/// Echo identifiers of traceroute probes live in 0x8000..=0xFFFF.
const TRACE_ID_BIT: u16 = 0x8000;

/// Why a traceroute probe produced no answer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TraceError {
    /// Rate or in-flight limit reached.
    Throttled,
    /// The packet could not be sent.
    Failed,
    /// Nothing answered in time.
    Timeout,
}

/// Answers to pending probes, matched by (id, seq).
static TRACE_HITS: crate::sync::spinlock::Spinlock<Vec<TraceHit>> =
    crate::sync::spinlock::Spinlock::new(Vec::new());
static TRACE_PENDING: crate::sync::spinlock::Spinlock<Vec<TracePending>> =
    crate::sync::spinlock::Spinlock::new(Vec::new());

/// Send one echo request with the given TTL and wait for whichever answer
/// arrives first: an echo reply from the target, or an ICMP error quoting
/// the probe. Answers are only visible to the probe that sent the request
/// (`owner` = calling thread). Returns (responder, kind, rtt_ticks).
pub fn trace_probe(
    uid: u16,
    owner: u32,
    target: Ipv4Addr,
    ttl: u8,
    seq: u16,
    timeout_ticks: u32,
    proto: TraceProto,
) -> Result<(Ipv4Addr, TraceKind, u32), TraceError> {
    let stack = &*super::namespace::current();
    let hz = crate::arch::hal::timer_frequency_hz().max(1) as u32;
    if super::osfp::rate_take(uid, super::osfp::CLASS_TRACE, 1, TRACE_USER_RATE, TRACE_ROOT_RATE, hz) == 0 {
        return Err(TraceError::Throttled);
    }

    let _permit=TracePermit::acquire(uid).ok_or(TraceError::Throttled)?;
    if matches!(proto, TraceProto::Tcp(0)) {
        return Err(TraceError::Failed);
    }
    let mut rnd = [0u8; 8];
    crate::random::fill_random(&mut rnd);
    let isn = u32::from_le_bytes([rnd[4], rnd[5], rnd[6], rnd[7]]);
    let dport = TRACE_UDP_BASE + u16::from_le_bytes([rnd[2], rnd[3]]) % TRACE_UDP_SPAN;
    let id = {
        let mut pending = TRACE_PENDING.lock();
        let cap = if uid == 0 { TRACE_ROOT_INFLIGHT } else { TRACE_USER_INFLIGHT };
        if pending.len() >= TRACE_MAX_INFLIGHT || pending.iter().filter(|p| p.uid == uid).count() >= cap {
            return Err(TraceError::Throttled);
        }
        // Keep an existing probe's identifier reserved until its caller
        // consumes the answer or times out.
        if pending.iter().any(|p| p.owner == owner && p.seq == seq) {
            return Err(TraceError::Throttled);
        }
        let mut id;
        loop {
            let mut b = [0u8; 2];
            crate::random::fill_random(&mut b);
            let r = u16::from_le_bytes(b);
            id = match proto {
                TraceProto::Icmp => r | TRACE_ID_BIT,
                _ => TRACE_PORT_BASE + r % TRACE_PORT_COUNT,
            };
            if !pending.iter().any(|p| p.id == id) {
                break;
            }
        }
        pending.push(TracePending { id, owner, uid, seq, target, proto, dport, isn });
        id
    };

    let packet = trace_packet(super::ipv4::source(stack, target), target, proto, id, seq, dport, isn);
    let ip_proto = match proto {
        TraceProto::Icmp => super::ipv4::PROTO_ICMP,
        TraceProto::Udp => super::ipv4::PROTO_UDP,
        TraceProto::Tcp(_) => super::ipv4::PROTO_TCP,
    };

    let start = crate::arch::hal::timer_current_ticks();
    let result = if !super::ipv4::send_ipv4_with_ttl(stack, None, target, ip_proto, &packet, Some(ttl)) {
        Err(TraceError::Failed)
    } else {
        loop {
            super::poll();
            {
                let mut hits = TRACE_HITS.lock();
                if let Some(idx) = hits.iter().position(|h| h.id == id && h.seq == seq) {
                    let hit = hits.remove(idx);
                    break Ok((hit.from, hit.kind, hit.tick.wrapping_sub(start)));
                }
            }
            if crate::arch::hal::timer_current_ticks().wrapping_sub(start) >= timeout_ticks {
                break Err(TraceError::Timeout);
            }
            super::wait_for_poll_progress();
        }
    };
    remove_trace(id);
    result
}

/// Build the probe: ICMP echo, UDP datagram or bare TCP SYN (MSS option).
fn trace_packet(src: Ipv4Addr, dst: Ipv4Addr, proto: TraceProto, id: u16, seq: u16, dport: u16, isn: u32) -> Vec<u8> {
    const BODY: &[u8] = b"anyOS traceroute probe!!";
    let (mut pkt, ip_proto, sum_at) = match proto {
        TraceProto::Icmp => {
            let mut icmp = Vec::with_capacity(8 + BODY.len());
            icmp.extend_from_slice(&[ICMP_ECHO_REQUEST, 0, 0, 0]);
            icmp.extend_from_slice(&id.to_be_bytes());
            icmp.extend_from_slice(&seq.to_be_bytes());
            icmp.extend_from_slice(BODY);
            let cksum = checksum::internet_checksum(&icmp);
            icmp[2..4].copy_from_slice(&cksum.to_be_bytes());
            return icmp;
        }
        TraceProto::Udp => {
            let mut udp = Vec::with_capacity(8 + BODY.len());
            udp.extend_from_slice(&id.to_be_bytes());
            udp.extend_from_slice(&dport.to_be_bytes());
            udp.extend_from_slice(&((8 + BODY.len()) as u16).to_be_bytes());
            udp.extend_from_slice(&[0, 0]);
            udp.extend_from_slice(BODY);
            (udp, super::ipv4::PROTO_UDP, 6)
        }
        TraceProto::Tcp(port) => {
            let mut tcp = Vec::with_capacity(24);
            tcp.extend_from_slice(&id.to_be_bytes());
            tcp.extend_from_slice(&port.to_be_bytes());
            tcp.extend_from_slice(&isn.to_be_bytes());
            tcp.extend_from_slice(&[0, 0, 0, 0, 6 << 4, 0x02]); // ack 0, data offset 24, SYN
            tcp.extend_from_slice(&1024u16.to_be_bytes()); // window
            tcp.extend_from_slice(&[0, 0, 0, 0]); // checksum, urgent pointer
            tcp.extend_from_slice(&[2, 4, 5, 180]); // MSS 1460
            (tcp, super::ipv4::PROTO_TCP, 16)
        }
    };
    let mut sum = checksum::pseudo_header_checksum(&src.0, &dst.0, ip_proto, pkt.len() as u16);
    for ch in pkt.chunks(2) {
        sum += ((ch[0] as u32) << 8) | *ch.get(1).unwrap_or(&0) as u32;
    }
    while sum >> 16 != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    let mut cksum = !(sum as u16);
    if cksum == 0 && ip_proto == super::ipv4::PROTO_UDP {
        cksum = 0xFFFF;
    }
    pkt[sum_at..sum_at + 2].copy_from_slice(&cksum.to_be_bytes());
    pkt
}

/// Release the identifier and its answer together, under the same lock
/// order used by the receive path.
fn remove_trace(id: u16) {
    let mut pending = TRACE_PENDING.lock();
    TRACE_HITS.lock().retain(|h| h.id != id);
    pending.retain(|p| p.id != id);
}

/// Store an answer only if all transport-specific fields match a pending
/// probe. Hold the pending lock until the answer is stored, so a concurrent
/// timeout cannot release and reuse the identifier between match and store.
fn record_trace_answer(
    from: Ipv4Addr,
    kind: TraceKind,
    matches: impl Fn(&TracePending) -> bool,
) {
    let pending = TRACE_PENDING.lock();
    let Some(p) = pending.iter().find(|p| matches(p)) else {
        return;
    };
    let tick = crate::arch::hal::timer_current_ticks();
    let mut hits = TRACE_HITS.lock();
    if hits.iter().any(|h| h.id == p.id) {
        return;
    }
    hits.push(TraceHit { from, id: p.id, seq: p.seq, kind, tick });
    if hits.len() > TRACE_MAX_INFLIGHT {
        hits.remove(0);
    }
}

/// Match ICMP identifiers only against ICMP probes. L4 source ports can
/// have the same numeric value, so checking the transport is essential.
fn record_trace_echo(
    from: Ipv4Addr,
    id: u16,
    seq: u16,
    kind: TraceKind,
    target: Ipv4Addr,
) {
    record_trace_answer(from, kind, |p| {
        p.id == id && p.seq == seq && p.proto == TraceProto::Icmp && p.target == target
    });
}

/// "Destination unreachable": the quoted packet is one of ours. Code 4 names
/// the size that fits, every other code ends an attempt to connect.
fn unreachable(stack: &super::namespace::NetworkNamespace, data: &[u8]) {
    use super::types::IpAddr;
    let Some(inner) = data.get(8..).filter(|inner| inner.len() >= 28) else { return };
    let header = ((inner[0] & 0x0F) as usize) * 4;
    if inner[0] >> 4 != 4 || header < 20 || inner[9] != super::ipv4::PROTO_TCP {
        return;
    }
    let address = |at: usize| IpAddr::V4(Ipv4Addr([inner[at], inner[at + 1], inner[at + 2], inner[at + 3]]));
    let quoted = inner.get(header..).unwrap_or(&[]);
    if data[1] == 4 {
        let mtu = u16::from_be_bytes([data[6], data[7]]) as usize;
        super::tcp::stream::too_big(stack, address(12), address(16), quoted, mtu);
    } else {
        use super::tcp::ConnectFailure::*;
        // Codes of RFC 1122 and RFC 1812, meanings as in Linux.
        let failure = match data[1] {
            3 => Refused,
            0 | 6 | 9 | 11 => NetUnreachable,
            _ => HostUnreachable,
        };
        super::tcp::stream::unreachable(stack, address(12), address(16), quoted, failure);
    }
}

/// Record an ICMP error that quotes one of our traceroute probes.
fn record_trace_hit(pkt: &Ipv4Packet<'_>, kind: TraceKind) {
    let data = pkt.payload;
    // ICMP error: 8-byte header, then the original IP header + 8 bytes.
    if data.len() < 8 + 20 + 8 {
        return;
    }
    let inner = &data[8..];
    let ihl = ((inner[0] & 0x0F) as usize) * 4;
    if inner[0] >> 4 != 4 || ihl < 20 || inner.len() < ihl + 8 {
        return;
    }
    let quoted = &inner[ihl..];
    let quoted_dst = Ipv4Addr([inner[16], inner[17], inner[18], inner[19]]);
    if inner[9] == super::ipv4::PROTO_UDP || inner[9] == super::ipv4::PROTO_TCP {
        let sport = u16::from_be_bytes([quoted[0], quoted[1]]);
        let dport = u16::from_be_bytes([quoted[2], quoted[3]]);
        let tcp_seq = u32::from_be_bytes([quoted[4], quoted[5], quoted[6], quoted[7]]);
        // Only a UDP port-unreachable from the destination proves arrival.
        let code = data[1];
        let kind = if inner[9] == super::ipv4::PROTO_UDP
            && kind == TraceKind::Unreachable && code == 3 && pkt.src == quoted_dst
        {
            TraceKind::Reached
        } else {
            kind
        };
        record_trace_answer(pkt.src, kind, |p| {
            p.id == sport && p.target == quoted_dst && match p.proto {
                TraceProto::Udp => inner[9] == super::ipv4::PROTO_UDP && dport == p.dport,
                TraceProto::Tcp(port) => inner[9] == super::ipv4::PROTO_TCP && dport == port && tcp_seq == p.isn,
                TraceProto::Icmp => false,
            }
        });
        return;
    }
    if inner[9] != super::ipv4::PROTO_ICMP {
        return;
    }
    let id = u16::from_be_bytes([quoted[4], quoted[5]]);
    if quoted[0] != ICMP_ECHO_REQUEST || id & TRACE_ID_BIT == 0 {
        return;
    }
    let seq = u16::from_be_bytes([quoted[6], quoted[7]]);
    record_trace_echo(pkt.src, id, seq, kind, quoted_dst);
}

/// TCP answer (SYN-ACK or RST) of the target to one of our SYN probes.
/// Called for every valid inbound TCP segment of the initial stack.
pub fn trace_tcp_reply(stack: &super::namespace::NetworkNamespace, pkt: &Ipv4Packet<'_>) {
    let tcp = pkt.payload;
    if stack.id() != 0 || tcp.len() < 20 {
        return;
    }
    let dport = u16::from_be_bytes([tcp[2], tcp[3]]);
    if !(TRACE_PORT_BASE..TRACE_PORT_BASE + TRACE_PORT_COUNT).contains(&dport) {
        return;
    }
    let sport = u16::from_be_bytes([tcp[0], tcp[1]]);
    let ack = u32::from_be_bytes([tcp[8], tcp[9], tcp[10], tcp[11]]);
    let flags = tcp[13];
    // SYN-ACK or RST-ACK, acknowledging our random initial sequence number.
    if flags & 0x10 == 0 || flags & 0x06 == 0 {
        return;
    }
    record_trace_answer(pkt.src, TraceKind::Reached, |p| {
        p.id == dport && p.target == pkt.src && p.proto == TraceProto::Tcp(sport)
            && ack == p.isn.wrapping_add(1)
    });
}

/// Handle an incoming ICMP packet
pub fn handle_icmp(stack: &super::namespace::NetworkNamespace, pkt: &Ipv4Packet<'_>) {
    let data = pkt.payload;
    if data.len() < 8 {
        return;
    }

    let icmp_type = data[0];
    let _code = data[1];

    match icmp_type {
        ICMP_ECHO_REQUEST => {
            // Build echo reply
            let mut reply = Vec::from(data);
            reply[0] = ICMP_ECHO_REPLY;
            reply[2] = 0;
            reply[3] = 0; // Clear checksum
            let cksum = checksum::internet_checksum(&reply);
            reply[2] = (cksum >> 8) as u8;
            reply[3] = (cksum & 0xFF) as u8;

            let own = super::ipv4::answer_from(stack, pkt.src, pkt.dst);
            super::ipv4::send_ipv4_from(stack, own, pkt.src, super::ipv4::PROTO_ICMP, &reply);
        }
        ICMP_ECHO_REPLY => {
            let id = u16::from_be_bytes([data[4], data[5]]);
            if id & TRACE_ID_BIT != 0 && stack.id() == 0 {
                let seq = u16::from_be_bytes([data[6], data[7]]);
                record_trace_echo(pkt.src, id, seq, TraceKind::Reached, pkt.src);
                return;
            }
            // Identifier 1 is reserved for the native synchronous API.
            if id != 1 {
                if stack.id() != 0 && data[1] == 0 && data.len() <= 1480
                    && checksum::internet_checksum(data) == 0 {
                    let mut endpoints = stack.echoes.lock();
                    if let Some(ep) = endpoints.iter_mut().find(|ep| ep.id == id) {
                        if ep.replies.len() < 8 {
                            ep.replies.push_back((pkt.src, data.to_vec()));
                        }
                    }
                }
                return;
            }
            let seq = ((data[6] as u16) << 8) | data[7] as u16;
            let tick = crate::arch::hal::timer_current_ticks();

            let mut replies = stack.ping.lock();
            replies.push(PingReply {
                src: pkt.src,
                seq,
                ttl: pkt.ttl,
                data_len: data.len() - 8,
                tick,
            });
            // Keep list bounded
            if replies.len() > 64 {
                replies.remove(0);
            }
        }
        ICMP_TIME_EXCEEDED if stack.id() == 0 => record_trace_hit(pkt, TraceKind::TimeExceeded),
        ICMP_DEST_UNREACHABLE => {
            unreachable(stack, data);
            if data[1] != 4 && stack.id() == 0 {
                record_trace_hit(pkt, TraceKind::Unreachable);
            }
        }
        _ => {}
    }
}

/// Datagram echo sockets are local to the network namespace. The native
/// ping client has its own reply queue and cannot consume these datagrams.
pub(super) struct EchoEndpoint {
    id: u16,
    replies: alloc::collections::VecDeque<(Ipv4Addr, Vec<u8>)>,
}

impl super::namespace::NetworkNamespace {
    pub(crate) fn ping_groups(&self) -> (u32, u32) {
        let pair = self.echo_range.load(core::sync::atomic::Ordering::Acquire);
        ((pair >> 32) as u32, pair as u32)
    }

    pub(crate) fn set_ping_groups(&self, first: u32, last: u32) {
        if self.id() == 0 { return; }
        let pair = if first <= last { ((first as u64) << 32) | last as u64 } else { 1 << 32 };
        self.echo_range.store(pair, core::sync::atomic::Ordering::Release);
    }

    pub(crate) fn open_echo(&self, gid: u32) -> Option<u16> {
        let (first, last) = self.ping_groups();
        if self.id() == 0 || !(first..=last).contains(&gid) { return None; }
        let mut endpoints = self.echoes.lock();
        let id = (2..=u16::MAX).find(|n| !endpoints.iter().any(|e| e.id == *n))?;
        endpoints.push(EchoEndpoint {id, replies: alloc::collections::VecDeque::new()});
        Some(id)
    }

    pub(crate) fn close_echo(&self, id: u16) {
        self.echoes.lock().retain(|ep| ep.id != id);
    }

    pub(crate) fn send_echo(&self, id: u16, dst: Ipv4Addr, packet: &mut [u8]) -> bool {
        if self.id() == 0 || dst.0[0] != 127 || !(8..=1480).contains(&packet.len())
            || packet[..2] != [ICMP_ECHO_REQUEST, 0]
            || !self.echoes.lock().iter().any(|ep| ep.id == id) { return false; }
        packet[2..4].fill(0);
        packet[4..6].copy_from_slice(&id.to_be_bytes());
        let sum = checksum::internet_checksum(packet);
        packet[2..4].copy_from_slice(&sum.to_be_bytes());
        super::ipv4::send_ipv4_in(self, dst, super::ipv4::PROTO_ICMP, packet)
    }

    pub(crate) fn echo_available(&self, id: u16) -> usize {
        self.echoes.lock().iter().find(|e| e.id == id)
            .and_then(|e| e.replies.front()).map_or(0, |(_, packet)| packet.len())
    }

    pub(crate) fn receive_echo(&self, id: u16, peek: bool) -> Option<(Ipv4Addr, Vec<u8>)> {
        let mut endpoints = self.echoes.lock();
        let ep = endpoints.iter_mut().find(|ep| ep.id == id)?;
        if peek { ep.replies.front().cloned() } else { ep.replies.pop_front() }
    }
}

/// Test hooks (KUnit only): drive the traceroute answer matching without a NIC.
#[cfg(feature = "kunit")]
pub(crate) mod kunit_hooks {
    use super::*;

    pub fn add_pending(id: u16, owner: u32, uid: u16, seq: u16, target: Ipv4Addr) {
        TRACE_PENDING.lock().push(TracePending { id, owner, uid, seq, target, proto: TraceProto::Icmp, dport: 0, isn: 0 });
    }

    /// Pending UDP (`tcp_port` = None) or TCP probe with source port `id`.
    pub fn add_pending_l4(id: u16, owner: u32, seq: u16, target: Ipv4Addr, tcp_port: Option<u16>, dport: u16, isn: u32) {
        let proto = match tcp_port { Some(p) => TraceProto::Tcp(p), None => TraceProto::Udp };
        TRACE_PENDING.lock().push(TracePending { id, owner, uid: 1000, seq, target, proto, dport, isn });
    }

    /// Feed a received ICMP error or TCP segment from `src` to the matcher.
    pub fn feed(src: Ipv4Addr, protocol: u8, payload: &[u8]) {
        let pkt = Ipv4Packet { src, dst: Ipv4Addr([10, 0, 0, 2]), protocol, ttl: 60, payload,
            total_len: (20 + payload.len()) as u16, header_len: 20, df: false, id: 0 };
        match pkt.protocol {
            crate::net::ipv4::PROTO_TCP => trace_tcp_reply(&crate::net::namespace::current(), &pkt),
            _ if pkt.payload.first() == Some(&ICMP_TIME_EXCEEDED) => record_trace_hit(&pkt, TraceKind::TimeExceeded),
            _ if pkt.payload.first() == Some(&ICMP_DEST_UNREACHABLE) => record_trace_hit(&pkt, TraceKind::Unreachable),
            _ if pkt.payload.first() == Some(&ICMP_ECHO_REPLY) && payload.len() >= 8 => {
                let id = u16::from_be_bytes([payload[4], payload[5]]);
                let seq = u16::from_be_bytes([payload[6], payload[7]]);
                record_trace_echo(src, id, seq, TraceKind::Reached, src);
            }
            _ => {}
        }
    }

    /// Take the stored answer for (id, seq) with its kind (0 reached, 1 time exceeded, 2 unreachable).
    pub fn take_kind(id: u16, seq: u16) -> Option<(Ipv4Addr, u8)> {
        let mut hits = TRACE_HITS.lock();
        let idx = hits.iter().position(|h| h.id == id && h.seq == seq)?;
        let h = hits.remove(idx);
        Some((h.from, h.kind as u8))
    }

    pub fn packet(src: Ipv4Addr, dst: Ipv4Addr, tcp_port: Option<u16>, id: u16, dport: u16, isn: u32) -> Vec<u8> {
        let proto = match tcp_port { Some(p) => TraceProto::Tcp(p), None => TraceProto::Udp };
        trace_packet(src, dst, proto, id, 0, dport, isn)
    }

    pub const PORT_BASE: u16 = TRACE_PORT_BASE;

    pub fn remove(id: u16) {
        remove_trace(id);
    }

    pub fn pending_for(uid: u16) -> usize {
        TRACE_PENDING.lock().iter().filter(|p| p.uid == uid).count()
    }

    pub fn answer(from: Ipv4Addr, id: u16, seq: u16, reply_src: Option<Ipv4Addr>) {
        record_trace_answer(from, TraceKind::TimeExceeded, |p| {
            p.id == id && p.seq == seq && p.proto == TraceProto::Icmp
                && reply_src.map_or(true, |src| p.target == src)
        });
    }

    /// Take the stored answer for (id, seq), as the owning probe would.
    pub fn take(id: u16, seq: u16) -> Option<Ipv4Addr> {
        let mut hits = TRACE_HITS.lock();
        let idx = hits.iter().position(|h| h.id == id && h.seq == seq)?;
        Some(hits.remove(idx).from)
    }

    pub fn hit_count() -> usize {
        TRACE_HITS.lock().len()
    }

    pub const ID_BIT: u16 = TRACE_ID_BIT;
    pub const USER_INFLIGHT: usize = TRACE_USER_INFLIGHT;
}


static TRACE_BUDGET:crate::sync::spinlock::Spinlock<super::probe_budget::Budget>=crate::sync::spinlock::Spinlock::new(super::probe_budget::Budget::new());
pub(super) struct TracePermit(u32);
impl TracePermit {
    pub(super) fn acquire(uid:u16)->Option<Self>{
        let now=crate::arch::hal::timer_current_ticks();let hz=crate::arch::hal::timer_frequency_hz().max(1)as u32;
        TRACE_BUDGET.lock().take(uid,now,hz).map(Self)
    }
}
impl Drop for TracePermit {fn drop(&mut self){TRACE_BUDGET.lock().release(self.0);}}
