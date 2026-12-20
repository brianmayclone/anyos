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

/// A probe in flight. `id` is a kernel-chosen random echo identifier, so
/// only the probe's owner can claim its answer; another process cannot guess
/// it, and answers that match no pending probe are dropped on arrival.
struct TracePending {
    id: u16,
    owner: u32,
    uid: u16,
    seq: u16,
    target: Ipv4Addr,
}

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
) -> Result<(Ipv4Addr, TraceKind, u32), TraceError> {
    let stack = &*super::namespace::current();
    let hz = crate::arch::hal::timer_frequency_hz().max(1) as u32;
    if super::osfp::rate_take(uid, super::osfp::CLASS_TRACE, 1, TRACE_USER_RATE, TRACE_ROOT_RATE, hz) == 0 {
        return Err(TraceError::Throttled);
    }

    let id = {
        let mut pending = TRACE_PENDING.lock();
        let cap = if uid == 0 { TRACE_ROOT_INFLIGHT } else { TRACE_USER_INFLIGHT };
        if pending.len() >= TRACE_MAX_INFLIGHT || pending.iter().filter(|p| p.uid == uid).count() >= cap {
            return Err(TraceError::Throttled);
        }
        // Same owner and sequence: the older probe is superseded.
        pending.retain(|p| !(p.owner == owner && p.seq == seq));
        let mut id;
        loop {
            let mut b = [0u8; 2];
            crate::random::fill_random(&mut b);
            id = u16::from_le_bytes(b) | TRACE_ID_BIT;
            if !pending.iter().any(|p| p.id == id) {
                break;
            }
        }
        pending.push(TracePending { id, owner, uid, seq, target });
        id
    };

    let mut icmp = Vec::with_capacity(8 + 24);
    icmp.extend_from_slice(&[ICMP_ECHO_REQUEST, 0, 0, 0]);
    icmp.extend_from_slice(&id.to_be_bytes());
    icmp.extend_from_slice(&seq.to_be_bytes());
    icmp.extend_from_slice(b"anyOS traceroute probe!!");
    let cksum = checksum::internet_checksum(&icmp);
    icmp[2..4].copy_from_slice(&cksum.to_be_bytes());

    let start = crate::arch::hal::timer_current_ticks();
    let result = if !super::ipv4::send_ipv4_with_ttl(stack, target, super::ipv4::PROTO_ICMP, &icmp, Some(ttl)) {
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
    TRACE_PENDING.lock().retain(|p| p.id != id);
    TRACE_HITS.lock().retain(|h| h.id != id);
    result
}

/// Store an answer if it belongs to a pending probe: same identifier,
/// sequence and (for echo replies) the probed address. Anything else is
/// dropped, so unsolicited packets cannot fill the table.
fn record_trace_answer(from: Ipv4Addr, id: u16, seq: u16, kind: TraceKind, reply_src: Option<Ipv4Addr>) {
    {
        let pending = TRACE_PENDING.lock();
        let Some(p) = pending.iter().find(|p| p.id == id && p.seq == seq) else {
            return;
        };
        if let Some(src) = reply_src {
            if src != p.target {
                return;
            }
        }
    }
    let tick = crate::arch::hal::timer_current_ticks();
    let mut hits = TRACE_HITS.lock();
    if hits.iter().any(|h| h.id == id) {
        return;
    }
    hits.push(TraceHit { from, id, seq, kind, tick });
    if hits.len() > TRACE_MAX_INFLIGHT {
        hits.remove(0);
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
    if inner[0] >> 4 != 4 || ihl < 20 || inner.len() < ihl + 8 || inner[9] != super::ipv4::PROTO_ICMP {
        return;
    }
    let quoted = &inner[ihl..];
    let id = u16::from_be_bytes([quoted[4], quoted[5]]);
    if quoted[0] != ICMP_ECHO_REQUEST || id & TRACE_ID_BIT == 0 {
        return;
    }
    let seq = u16::from_be_bytes([quoted[6], quoted[7]]);
    record_trace_answer(pkt.src, id, seq, kind, None);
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

            super::ipv4::send_ipv4_in(stack, pkt.src, super::ipv4::PROTO_ICMP, &reply);
        }
        ICMP_ECHO_REPLY => {
            let id = u16::from_be_bytes([data[4], data[5]]);
            if id & TRACE_ID_BIT != 0 && stack.id() == 0 {
                let seq = u16::from_be_bytes([data[6], data[7]]);
                record_trace_answer(pkt.src, id, seq, TraceKind::Reached, Some(pkt.src));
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
        ICMP_DEST_UNREACHABLE if stack.id() == 0 => record_trace_hit(pkt, TraceKind::Unreachable),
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
        TRACE_PENDING.lock().push(TracePending { id, owner, uid, seq, target });
    }

    pub fn remove(id: u16) {
        TRACE_PENDING.lock().retain(|p| p.id != id);
        TRACE_HITS.lock().retain(|h| h.id != id);
    }

    pub fn pending_for(uid: u16) -> usize {
        TRACE_PENDING.lock().iter().filter(|p| p.uid == uid).count()
    }

    pub fn answer(from: Ipv4Addr, id: u16, seq: u16, reply_src: Option<Ipv4Addr>) {
        record_trace_answer(from, id, seq, TraceKind::TimeExceeded, reply_src);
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
